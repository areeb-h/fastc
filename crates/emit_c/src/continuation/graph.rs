//! Acyclic branch lowering with edge-local cleanup and resume-live frame storage.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
enum Op {
    Eval(usize),
    Select { evaluation: usize, local: usize, yes: usize, no: usize },
    Jump(usize),
    Done,
}
struct Graph { flat: HFn, nodes: Vec<Op> }
impl Graph {
    fn block(&mut self, block: &HBlock, depth: usize) -> Option<()> {
        if depth >= 64 { return None; }
        for statement in &block.stmts {
            if self.nodes.len() >= 8192 || self.flat.body.stmts.len() >= 4096 { return None; }
            if let HStmtKind::If { cond, then, els } = &statement.kind {
                if cond.ty != Ty::Bool || self.flat.locals.len() >= 4096 { return None; }
                let local = self.flat.locals.len();
                self.flat.locals.push(Local { name: "branch_condition".into(), ty: Ty::Bool, kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None });
                let evaluation = self.flat.body.stmts.len();
                self.flat.body.stmts.push(HStmt { line: statement.line, kind: HStmtKind::Let { local, value: cond.clone() } });
                let branch = self.nodes.len();
                self.nodes.push(Op::Done); // patched after both arms are built
                let yes = self.nodes.len();
                self.block(then, depth + 1)?;
                let jump = self.nodes.len();
                self.nodes.push(Op::Done);
                let no = self.nodes.len();
                if let Some(block) = els { self.block(block, depth + 1)?; }
                let join = self.nodes.len();
                self.nodes[branch] = Op::Select { evaluation, local, yes, no };
                self.nodes[jump] = Op::Jump(join);
            } else if let HStmtKind::While { cond, body } = &statement.kind {
                if cond.ty != Ty::Bool || self.flat.locals.len() >= 4096 { return None; }
                let local = self.flat.locals.len();
                self.flat.locals.push(Local { name: "loop_condition".into(), ty: Ty::Bool, kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None });
                let evaluation = self.flat.body.stmts.len();
                self.flat.body.stmts.push(HStmt { line: statement.line, kind: HStmtKind::Let { local, value: cond.clone() } });
                let header = self.nodes.len();
                self.nodes.push(Op::Done);
                let yes = self.nodes.len();
                self.block(body, depth + 1)?;
                self.nodes.push(Op::Jump(header));
                let no = self.nodes.len();
                self.nodes[header] = Op::Select { evaluation, local, yes, no };
            } else {
                if !matches!(statement.kind, HStmtKind::Let { .. } | HStmtKind::Assign { .. } | HStmtKind::Expr(_)) { return None; }
                let evaluation = self.flat.body.stmts.len();
                self.flat.body.stmts.push(statement.clone());
                self.nodes.push(Op::Eval(evaluation));
            }
        }
        Some(())
    }
    fn successors(&self, pc: usize) -> Vec<usize> {
        match self.nodes[pc] {
            Op::Eval(_) => vec![pc + 1],
            Op::Select { yes, no, .. } => vec![yes, no],
            Op::Jump(next) => vec![next],
            Op::Done => vec![],
        }
    }
    fn evaluation(&self, pc: usize) -> Option<usize> {
        match self.nodes[pc] { Op::Eval(i) | Op::Select { evaluation: i, .. } => Some(i), _ => None }
    }
    /// Backward worklist liveness, including loop backedges. Emission still
    /// requires the separate acyclic initialization verifier.
    fn live_in(&self) -> Option<Vec<BTreeSet<usize>>> {
        self.verify()?;
        self.solve_liveness()
    }
    fn solve_liveness(&self) -> Option<Vec<BTreeSet<usize>>> {
        let n = self.nodes.len();
        if n == 0 || n > 8192 || self.flat.locals.len() > 4096 { return None; }
        let mut predecessors = vec![Vec::new(); n];
        let mut uses = Vec::with_capacity(n);
        let mut defs = Vec::with_capacity(n);
        for pc in 0..n {
            for next in self.successors(pc) {
                predecessors.get_mut(next)?.push(pc);
            }
            let mut used = BTreeSet::new();
            let mut defined = None;
            if let Some(i) = self.evaluation(pc) {
                let stmt = self.flat.body.stmts.get(i)?;
                used = reads(stmt);
                if let HStmtKind::Let { local, .. } = &stmt.kind {
                    self.flat.locals.get(*local)?;
                    defined = Some(*local);
                }
                if used.iter().any(|id| *id >= self.flat.locals.len()) { return None; }
            }
            uses.push(used);
            defs.push(defined);
        }
        let mut live = vec![BTreeSet::new(); n];
        let mut pending: Vec<usize> = (0..n).collect();
        let mut queued = vec![true; n];
        // Each changed set grows monotonically; cap work to fail closed on
        // pathological graphs rather than allowing unbounded compile time.
        let mut budget = 1_000_000usize;
        while let Some(pc) = pending.pop() {
            budget = budget.checked_sub(1)?;
            queued[pc] = false;
            let mut needed = BTreeSet::new();
            for next in self.successors(pc) {
                needed.extend(live[next].iter().copied());
            }
            if let Some(id) = defs[pc] { needed.remove(&id); }
            needed.extend(uses[pc].iter().copied());
            if needed != live[pc] {
                live[pc] = needed;
                for &pred in &predecessors[pc] {
                    if !queued[pred] {
                        pending.push(pred);
                        queued[pred] = true;
                    }
                }
            }
        }
        Some(live)
    }
    /// Verify cyclic initialization with separate must/may facts. Dead slots
    /// are cleared on edges, including scalars, before a binding is reused.
    /// This is an analysis-only contract until cyclic emission implements it.
    fn verify_cyclic(&self) -> Option<()> {
        let live = self.solve_liveness()?;
        let n = self.nodes.len();
        let entry: BTreeSet<usize> = self.flat.params.iter().copied().collect();
        let mut incoming = vec![None; n];
        incoming[0] = Some((entry.clone(), entry));
        let mut pending = vec![0usize];
        let mut queued = vec![false; n];
        queued[0] = true;
        let mut budget = 1_000_000usize;
        while let Some(pc) = pending.pop() {
            budget = budget.checked_sub(1)?;
            queued[pc] = false;
            let (mut must, mut may) = incoming[pc].clone()?;
            if let Some(i) = self.evaluation(pc) {
                let stmt = self.flat.body.stmts.get(i)?;
                if !reads(stmt).is_subset(&must) { return None; }
                if let HStmtKind::Let { local, value } = &stmt.kind {
                    if self.flat.locals.get(*local)?.ty != value.ty || may.contains(local) {
                        return None;
                    }
                    must.insert(*local);
                    may.insert(*local);
                }
                if let Op::Select { local, .. } = self.nodes[pc] {
                    if !matches!(&stmt.kind, HStmtKind::Let { local: bound, value }
                        if *bound == local && value.ty == Ty::Bool) { return None; }
                }
            }
            for next in self.successors(pc) {
                let edge_must: BTreeSet<_> = must.intersection(&live[next]).copied().collect();
                let edge_may: BTreeSet<_> = may.intersection(&live[next]).copied().collect();
                let merged = match &incoming[next] {
                    Some((old_must, old_may)) => (
                        old_must.intersection(&edge_must).copied().collect(),
                        old_may.union(&edge_may).copied().collect(),
                    ),
                    None => (edge_must, edge_may),
                };
                if incoming[next].as_ref() != Some(&merged) {
                    incoming[next] = Some(merged);
                    if !queued[next] {
                        pending.push(next);
                        queued[next] = true;
                    }
                }
            }
        }
        if incoming.iter().any(Option::is_none) { return None; }
        Some(())
    }
    /// Every read must be initialized on every incoming edge. Nodes are forward
    /// only, so intersect predecessor facts in source/topological order.
    fn verify(&self) -> Option<()> {
        let mut incoming: Vec<Option<BTreeSet<usize>>> = vec![None; self.nodes.len()];
        *incoming.first_mut()? = Some(self.flat.params.iter().copied().collect());
        for pc in 0..self.nodes.len() {
            let mut initialized = incoming[pc].take()?;
            if let Some(i) = self.evaluation(pc) {
                let stmt = self.flat.body.stmts.get(i)?;
                if reads(stmt).iter().any(|id| !initialized.contains(id)) { return None; }
                if let HStmtKind::Let { local, value } = &stmt.kind {
                    if self.flat.locals.get(*local)?.ty != value.ty || !initialized.insert(*local) { return None; }
                }
                if let Op::Select { local, .. } = self.nodes[pc] {
                    if !matches!(&stmt.kind, HStmtKind::Let { local: bound, value }
                        if *bound == local && value.ty == Ty::Bool) { return None; }
                }
            }
            for next in self.successors(pc) {
                if next <= pc || next >= self.nodes.len() { return None; }
                if let Some(previous) = &mut incoming[next] { previous.retain(|id| initialized.contains(id)); }
                else { incoming[next] = Some(initialized.clone()); }
            }
        }
        Some(())
    }
}
fn reads(stmt: &HStmt) -> BTreeSet<usize> {
    let mut ids = BTreeSet::new();
    fastc_check::visit::by_ref::walk_stmt(stmt, &mut |node| {
        if let fastc_check::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node { ids.insert(*id); }
    });
    if let HStmtKind::Assign { local, .. } = &stmt.kind { ids.insert(*local); }
    ids
}

pub(super) fn emit(program: &HProgram, function: usize, timer: usize) -> Option<String> {
    let f = program.fns.get(function)?;
    let marker = program.fns.get(timer)?;
    if f.ret != Ty::Unit || !f.params.is_empty() || f.errs.is_some()
        || marker.ret != Ty::Unit || marker.errs.is_some() || marker.params.len() != 1
        || marker.locals.get(marker.params[0])?.ty != Ty::Int || function == timer { return None; }
    let mut graph = Graph { flat: HFn { site: None, body: HBlock::default(), ..f.clone() }, nodes: vec![] };
    graph.block(&f.body, 0)?;
    graph.nodes.push(Op::Done);
    if graph.nodes.len() > 8192 { return None; }
    // Evaluate assignments using the same canonical owned-value helpers as bindings.
    // The original graph retains assignment semantics and initialization checks.
    let mut evaluations = graph.flat.clone();
    for stmt in &mut evaluations.body.stmts {
        if let HStmtKind::Assign { local, value } = &stmt.kind {
            let target = graph.flat.locals.get(*local)?;
            if !target.mutable || target.ty != value.ty { return None; }
            let fresh = evaluations.locals.len();
            evaluations.locals.push(target.clone());
            stmt.kind = HStmtKind::Let { local: fresh, value: value.clone() };
        }
    }
    let support = values::Support::new(program, &evaluations, timer)?;
    let cyclic = graph.nodes.iter().enumerate().any(|(pc, _)| graph.successors(pc).iter().any(|next| *next <= pc));
    let live = if cyclic {
        graph.verify_cyclic()?;
        graph.solve_liveness()?
    } else { graph.live_in()? };
    // Only values live on a resume edge need persistent storage.
    let mut persistent = BTreeSet::new();
    for pc in 0..graph.nodes.len() {
        if let Some(i) = graph.evaluation(pc) {
            if matches!(&graph.flat.body.stmts[i].kind,
                HStmtKind::Expr(HExpr { kind: HExprKind::Call(id, _), .. }) if *id == timer) {
                persistent.extend(live.get(pc + 1)?.iter().copied());
            }
        }
    }
    let slot = |id: usize| if persistent.contains(&id) { format!("f->v{id}") } else { format!("v{id}") };
    let flag = |id: usize| if persistent.contains(&id) { format!("f->init_{id}") } else { format!("init_{id}") };
    let mut c = format!("#include \"scheduler.h\"\n#include <stdlib.h>\n{}\ntypedef struct {{\n    uint32_t resume_pc;\n", support.preamble);
    for (id, layout) in support.layouts.iter().take(graph.flat.locals.len()).enumerate() {
        if persistent.contains(&id) {
            writeln!(c, "    {} v{id}; bool init_{id};", layout.ctype).ok()?;
        }
    }
    c.push_str("} generated_frame;\nvoid generated_drop(void *ptr) {\n    if (!ptr) return;\n    generated_frame *f = ptr;\n    (void)f;\n");
    for (id, local) in graph.flat.locals.iter().enumerate().rev() {
        if !persistent.contains(&id) { continue; }
        if local.ty.needs_drop() {
            let release = support.layouts[id].release.replace("@value@", &format!("f->v{id}"));
            writeln!(c, "    if (f->init_{id}) {{ {release} f->v{id} = {}; }}", support.layouts[id].zero).ok()?;
        }
        writeln!(c, "    f->init_{id} = false;").ok()?;
    }
    c.push_str("}\nvoid generated_step(fc_task *t, uint64_t now) {\n    if (!t || !t->frame || t->state != FC_RUNNING) abort();\n    generated_frame *f = t->frame;\n    if (t->pc != f->resume_pc) abort();\n    uint32_t pc = t->pc;\n    for (;;) { switch (pc) {\n");
    // Native locals are recreated on each dispatch; no live value may
    // cross suspension in one of these slots.
    let insertion = c.rfind("    for (;;) { switch (pc) {")?;
    let mut declarations = String::new();
    for (id, layout) in support.layouts.iter().take(graph.flat.locals.len()).enumerate() {
        if !persistent.contains(&id) {
            writeln!(declarations, "    {} v{id} = {}; bool init_{id} = false;", layout.ctype, layout.zero).ok()?;
            writeln!(declarations, "    (void)v{id}; (void)init_{id};").ok()?;
        }
    }
    c.insert_str(insertion, &declarations);
    // Release only initialized managed slots absent from the selected edge's
    // live-in set. Clear the flag before any later terminal cleanup.
    let release_edge = |c: &mut String, pc: usize, next: usize| -> Option<()> {
        // A slot can be initialized here only if it was live on entry
        // or defined by this node. Earlier edges already cleared dead slots.
        let mut candidates = live.get(pc)?.clone();
        if let Some(i) = graph.evaluation(pc) {
            if let HStmtKind::Let { local, .. } = &graph.flat.body.stmts[i].kind {
                candidates.insert(*local);
            }
        }
        for id in candidates.iter().rev().filter(|id| !live[next].contains(id)) {
            let id = *id;
            let initialized = flag(id);
            if graph.flat.locals.get(id)?.ty.needs_drop() {
                let value = slot(id);
                let release = support.layouts[id].release.replace("@value@", &value);
                writeln!(c, "        if ({initialized}) {{ {release} {value} = {}; {initialized} = false; }}", support.layouts[id].zero).ok()?;
            } else {
                writeln!(c, "        {initialized} = false;").ok()?;
            }
        }
        Some(())
    };
    for (pc, node) in graph.nodes.iter().enumerate() {
        writeln!(c, "    case {pc}: {{").ok()?;
        if let Some(i) = graph.evaluation(pc) {
            let stmt = &graph.flat.body.stmts[i];
            for id in reads(stmt) { writeln!(c, "        if (!{}) abort();", flag(id)).ok()?; }
            match &stmt.kind {
                HStmtKind::Let { local, value } => {
                    writeln!(c, "        if ({}) abort();", flag(*local)).ok()?;
                    let value = if let HExprKind::Local(source) = value.kind {
                        support.layouts[source].retain.replace("@value@", &slot(source))
                    } else { support.call(i, &slot)? };
                    writeln!(c, "        {} = {value}; {} = true;", slot(*local), flag(*local)).ok()?;
                }
                HStmtKind::Assign { local, value } => {
                    let rhs = if let HExprKind::Local(source) = value.kind {
                        support.layouts[source].retain.replace("@value@", &slot(source))
                    } else { support.call(i, &slot)? };
                    let layout = &support.layouts[*local];
                    writeln!(c, "        {} replacement = {rhs};", layout.ctype).ok()?;
                    if graph.flat.locals[*local].ty.needs_drop() {
                        writeln!(c, "        {}", layout.release.replace("@value@", &slot(*local))).ok()?;
                    }
                    writeln!(c, "        {} = replacement;", slot(*local)).ok()?;
                }
                HStmtKind::Expr(HExpr { kind: HExprKind::Call(id, args), ty: Ty::Unit }) if *id == timer => {
                    let [duration] = args.as_slice() else { return None; };
                    let value = if let HExprKind::Int(ms) = duration.kind {
                        u64::try_from(ms).ok()?.checked_mul(1_000_000)?;
                        format!("INT64_C({ms})")
                    }
                        else { support.call(i, &slot)? };
                    writeln!(c, "        int64_t ms = {value};").ok()?;
                    release_edge(&mut c, pc, pc + 1)?;
                    writeln!(c, "        if (ms < 0 || (uint64_t)ms > UINT64_MAX / UINT64_C(1000000)) abort();\n        uint64_t delay = (uint64_t)ms * UINT64_C(1000000);\n        if (now > UINT64_MAX - delay) abort();\n        f->resume_pc = {};\n        if (!fc_task_suspend(t, {}, now + delay)) abort();\n        return;", pc + 1, pc + 1).ok()?;
                    c.push_str("    }\n");
                    continue;
                }
                HStmtKind::Expr(_) => { writeln!(c, "        {};", support.call(i, &slot)?).ok()?; }
                _ => return None,
            }
        }
        match node {
            Op::Eval(_) => { release_edge(&mut c, pc, pc + 1)?; writeln!(c, "        pc = {}; continue;", pc + 1).ok()?; }
            Op::Select { local, yes, no, .. } => {
                writeln!(c, "        if ({}) {{", slot(*local)).ok()?;
                release_edge(&mut c, pc, *yes)?;
                writeln!(c, "        pc = {yes}; }} else {{").ok()?;
                release_edge(&mut c, pc, *no)?;
                writeln!(c, "        pc = {no}; }} continue;").ok()?;
            }
            Op::Jump(next) => { release_edge(&mut c, pc, *next)?; writeln!(c, "        pc = {next}; continue;").ok()?; }
            Op::Done => c.push_str("        if (!fc_task_finish(t)) abort();\n        return;\n"),
        }
        c.push_str("    }\n");
    }
    c.push_str("    default: abort();\n    } }\n}\nvoid generated_init(fc_task *task, generated_frame *frame) {\n    if (!task || !frame) abort();\n    *frame = (generated_frame){0};\n    fc_task_init(task, frame, generated_step, generated_drop);\n}\n");
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn local(id: usize, ty: Ty) -> HExpr { HExpr { kind: HExprKind::Local(id), ty } }
    #[test]
    fn join_rejects_a_value_initialized_on_only_one_incoming_edge() {
        let mut flat = values::tests::checked("fn main() { _flag = true\nx = \"value\"\nprint(x) }").fns.remove(0);
        flat.body.stmts[2].kind = HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(fastc_check::hir::Out::Stdout), vec![local(1, Ty::Str)]), ty: Ty::Unit });
        let graph = Graph { flat, nodes: vec![
            Op::Select { evaluation: 0, local: 0, yes: 1, no: 2 },
            Op::Eval(1), Op::Eval(2), Op::Done,
        ] };
        assert!(graph.verify().is_none());
    }
    #[test]
    fn liveness_distinguishes_selected_edges() {
        let flat = values::tests::checked("fn main() { x = \"value\"\n_flag = true\nprint(x) }").fns.remove(0);
        let graph = Graph { flat, nodes: vec![
            Op::Eval(0),
            Op::Select { evaluation: 1, local: 1, yes: 2, no: 3 },
            Op::Eval(2), Op::Done,
        ] };
        let live = graph.live_in().expect("valid graph");
        assert!(live[1].contains(&0));
        assert!(live[2].contains(&0));
        assert!(!live[3].contains(&0));
        assert!(!live[0].contains(&0));
    }
    #[test]
    fn cyclic_liveness_propagates_around_backedge() {
        let flat = values::tests::checked("fn main() { x = \"value\"\nprint(x) }").fns.remove(0);
        let graph = Graph { flat, nodes: vec![
            Op::Eval(0), Op::Eval(1), Op::Jump(1),
        ] };
        let live = graph.solve_liveness().expect("cyclic fixed point");
        assert!(!live[0].contains(&0));
        assert!(live[1].contains(&0));
        assert!(live[2].contains(&0));
        // Cyclic emission is still gated on initialization verification.
        assert!(graph.live_in().is_none());
    }
    #[test]
    fn cyclic_initialization_accepts_carried_and_rebound_values() {
        let flat = values::tests::checked("fn main() { x = \"value\"\nprint(x) }").fns.remove(0);
        for target in [0, 1] {
            let graph = Graph { flat: flat.clone(), nodes: vec![
                Op::Eval(0), Op::Eval(1), Op::Jump(target),
            ] };
            assert!(graph.verify_cyclic().is_some());
        }
    }
    #[test]
    fn cyclic_initialization_rejects_missing_first_iteration_value() {
        let flat = values::tests::checked("fn main() { x = \"value\"\nprint(x) }").fns.remove(0);
        let graph = Graph { flat, nodes: vec![
            Op::Eval(1), Op::Eval(0), Op::Jump(0),
        ] };
        assert!(graph.verify_cyclic().is_none());
    }
    #[test]
    fn cyclic_solver_rejects_invalid_targets() {
        let flat = values::tests::checked("fn main() { _x = 1 }").fns.remove(0);
        assert!(Graph { flat, nodes: vec![Op::Jump(99)] }.solve_liveness().is_none());
    }
    #[test]
    fn rejects_backedges_invalid_targets_and_double_initialization() {
        let flat = values::tests::checked("fn main() { _x = 1 }").fns.remove(0);
        for nodes in [vec![Op::Jump(0)], vec![Op::Jump(99)], vec![Op::Eval(0), Op::Eval(0), Op::Done]] {
            assert!(Graph { flat: flat.clone(), nodes }.verify().is_none());
        }
    }
}
