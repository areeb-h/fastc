//! Heap-frame chain bounds for the C1 research probe and C2 request tasks. The final C layouts, not
//! estimates of HIR types, supply the weights. This is not the structured
//! scope/permit proof of ADR 0107 C3, and does not bound application memory.
//! Only servers with resumable handlers need production cost tables.
use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};
use std::collections::VecDeque;

/// Leaf-first order of the finite portion of a graph. Nodes with unknown
/// local behavior, invalid targets, or any dependency on a cycle/unknown
/// node never enter the queue. No recursive DFS, including on hostile
/// long call chains. Duplicate edges are legal and balanced individually.
pub fn finite_order(edges: &[Vec<usize>], unknown: &[bool]) -> Vec<usize> {
    assert_eq!(edges.len(), unknown.len());
    let n = edges.len();
    let mut callers = vec![Vec::new(); n];
    let mut pending = vec![0; n];
    let mut blocked = unknown.to_vec();
    for (i, targets) in edges.iter().enumerate() {
        pending[i] = targets.len();
        for &j in targets {
            if j < n {
                callers[j].push(i);
            } else {
                blocked[i] = true;
            }
        }
    }
    let mut queue: VecDeque<_> = (0..n)
        .filter(|&i| !blocked[i] && pending[i] == 0).collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = queue.pop_front() {
        order.push(i);
        for &caller in &callers[i] {
            pending[caller] -= 1;
            if !blocked[caller] && pending[caller] == 0 {
                queue.push_back(caller);
            }
        }
    }
    order
}

/// For real HTTP admission, use precisely the child allocations emitted by
/// suspending_call. Direct C calls have no task frame. The research oracle
/// below has a different contract and also rejects opaque foreign work.
/// A cycle has no proven finite bound. Refuse it before calling the handler.
pub(super) fn http(prog: &HProgram, roots: &std::collections::BTreeSet<usize>,
    starts: &[(usize, usize)], protos: &mut String, out: &mut String) {
    let n = prog.fns.len();
    let mut edges = vec![Vec::new(); n];
    for &(parent, child) in starts {
        edges[parent].push(child);
    }
    let order = finite_order(&edges, &vec![false; n]);
    let mut known = vec![false; n];
    for &i in &order { known[i] = true; }
    let mut needed = vec![false; n];
    for &root in roots {
        needed[root] = known[root];
        let _ = writeln!(protos, "static size_t fc_http_cost_{root};");
    }
    for &i in order.iter().rev() {
        if needed[i] {
            for &j in &edges[i] { needed[j] = true; }
        }
    }
    // Startup runs once on the main thread before any worker is started.
    // Only root costs survive. No call-graph traversal on the request path.
    out.push_str("\nstatic void fc_http_init_costs(void) {\n");
    for i in order {
        if !needed[i] { continue; }
        let _ = writeln!(out, "    size_t cost_{i} = 0;");
        for &j in &edges[i] {
            let _ = writeln!(out, "    if (cost_{j} > cost_{i}) cost_{i} = cost_{j};");
        }
        let name = fn_name(&prog.fns[i]);
        let _ = writeln!(out, "    cost_{i} = fc_http_chain_add(sizeof({name}__frame), cost_{i});");
    }
    for &i in roots {
        let cost = if known[i] { format!("cost_{i}") } else { "SIZE_MAX".to_string() };
        let _ = writeln!(out, "    fc_http_cost_{i} = {cost};");
    }
    out.push_str("}\n");
}

/// The C1 frame lowering holds at most one child call at a time. Thus
/// a root's live heap-frame bound is its rounded frame plus the maximum
/// child chain, not the sum of sibling chains. Direct functions have
/// weight zero; traversing them is conservative. Unknown foreign calls
/// and residual callbacks, regions and function-value operations are
/// refused, including in direct descendants. Recursive functions are
/// deliberately unknown even when a human can see a termination bound.
fn graph(prog: &HProgram) -> (Vec<Vec<usize>>, Vec<bool>) {
    let n = prog.fns.len();
    let sleep = prog.externs.iter().position(|e|
        e.name == fastc_check::suspension::SLEEP_SHIM && !e.konst);
    let mut edges = vec![Vec::new(); n];
    let mut unknown = vec![false; n];
    for (i, f) in prog.fns.iter().enumerate() {
        if f.is_generic() {
            unknown[i] = true;
            continue;
        }
        walk_block(&f.body, &mut |node| match node {
            Node::Expr(e) => match &e.kind {
                HExprKind::Call(j, _) => edges[i].push(*j),
                HExprKind::ExternCall(j, _) if Some(*j) == sleep => {}
                HExprKind::ExternCall(..) | HExprKind::Lambda(..) |
                HExprKind::CallParam(..) | HExprKind::MakeFn(..) |
                HExprKind::CallFn(..) | HExprKind::Each { .. } => unknown[i] = true,
                _ => {}
            },
            Node::Stmt(s) if matches!(&s.kind, HStmtKind::Region { .. }) => {
                unknown[i] = true;
            }
            _ => {}
        });
        edges[i].sort_unstable();
        edges[i].dedup();
    }
    (edges, unknown)
}

/// Append opt-in metadata only after all generated frame definitions.
/// One table computation at worker startup; no recursive evaluation of
/// shared DAGs and no per-admission graph walk. SIZE_MAX means unknown
/// or overflow, never a valid 16-byte-rounded reservation.
pub(super) fn emit(prog: &HProgram, resumable: &[bool]) -> String {
    if !resumable.iter().any(|&r| r) {
        return String::new();
    }
    let (edges, unknown) = graph(prog);
    let order = finite_order(&edges, &unknown);
    let n = prog.fns.len();
    let mut out = format!("\n/* Research C1 heap-frame chain bounds; SIZE_MAX = unknown. */\n#define FC_CHAIN_COUNT {n}\n");
    for (i, f) in prog.fns.iter().enumerate().filter(|(i, _)| resumable[*i]) {
        let _ = writeln!(out, "#define {}__chain_index {i}", fn_name(f));
    }
    out.push_str("static __attribute__((unused)) bool fc_chain_bounds(size_t *out, size_t count) {\n");
    out.push_str("    if (!out || count != FC_CHAIN_COUNT) return false;\n");
    out.push_str("    for (size_t i = 0; i < count; ++i) out[i] = SIZE_MAX;\n");
    for i in order {
        // A separate lexical block avoids N simultaneous C locals.
        out.push_str("    { size_t largest = 0;\n");
        for &j in &edges[i] {
            let _ = writeln!(out, "      if (out[{j}] > largest) largest = out[{j}];");
        }
        if resumable[i] {
            let name = fn_name(&prog.fns[i]);
            let _ = writeln!(out, "      size_t own = sizeof({name}__frame);");
            out.push_str("      if (own <= SIZE_MAX - 15) {\n");
            out.push_str("          own = (own + 15) & ~(size_t)15;\n");
            let _ = writeln!(out, "          if (largest != SIZE_MAX && own <= SIZE_MAX - largest) out[{i}] = own + largest;");
            out.push_str("      }\n");
        } else {
            let _ = writeln!(out, "      out[{i}] = largest;");
        }
        out.push_str("    }\n");
    }
    out.push_str("    return true;\n}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_graph_rejects_cycles_unknowns_and_their_callers() {
        // 0 -> 1 -> 2 -> 1; 3 -> unknown 4; 5 -> leaf 6 twice;
        // 7 -> invalid; 8 -> 7; 9 -> itself; 10 -> 6 and 5.
        let edges = vec![vec![1], vec![2], vec![1], vec![4], vec![],
            vec![6,6], vec![], vec![99], vec![7], vec![9], vec![6,5]];
        let mut unknown = vec![false; edges.len()];
        unknown[4] = true;
        assert_eq!(finite_order(&edges, &unknown), vec![6,5,10]);
    }

    #[test]
    fn long_graph_is_iterative() {
        let n = 50_000;
        let mut edges: Vec<_> = (1..n).map(|i| vec![i]).collect();
        edges.push(vec![]);
        let order = finite_order(&edges, &vec![false; n]);
        assert_eq!(order, (0..n).rev().collect::<Vec<_>>());
    }

    #[test]
    fn finite_order_matches_independent_small_graph_fixed_point() {
        // Exhaust all directed graphs of three nodes, including self
        // edges, with every possible unknown-node mask.
        for bits in 0u16..512 {
            let edges: Vec<Vec<_>> = (0..3).map(|i|
                (0..3).filter(|&j| bits & (1 << (i*3+j)) != 0).collect()).collect();
            for mask in 0u8..8 {
                let unknown: Vec<_> = (0..3).map(|i| mask & (1<<i) != 0).collect();
                let mut expected = [false; 3];
                for _ in 0..3 {
                    for i in 0..3 {
                        if !unknown[i] && edges[i].iter().all(|&j| expected[j]) {
                            expected[i] = true;
                        }
                    }
                }
                let order = finite_order(&edges, &unknown);
                let mut seen = [false;3];
                for i in order {
                    assert!(!seen[i] && edges[i].iter().all(|&j| seen[j]));
                    seen[i] = true;
                }
                assert_eq!(seen, expected, "graph {bits}, mask {mask}");
            }
        }
    }
}
