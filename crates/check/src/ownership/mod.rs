//! Ownership facts over the checked HIR (ADR 0067, slice O1).
//!
//! For each function this records how each parameter is used (kept,
//! changed, invalidated), every use of a local with whether it is the last
//! on every path, and for each binding that needs dropping where it may
//! escape and which other bindings may share its storage. Facts only ever
//! show that work is unnecessary; a function the analysis can't finish
//! gets a pessimistic summary, and so does every function in its
//! recursive component. Nothing here changes generated code.
//!
//! Uniqueness and exclusivity (section 2) are left to slice O4, the only
//! consumer of them.
mod borrow;
mod chains;
mod flow;
mod live;
mod loops;
mod lower;
mod moves;
mod reuse;

pub use borrow::{refusals as borrow_refusals, refusals_with as borrow_refusals_with, Refusal};
pub use chains::{chain, Chain, ChainFact, Impure, Kept, Terminal};
pub use loops::{root_binding, Keep, LoopFact};
pub use moves::{movable_type, MoveFact, NoMove};
pub use reuse::{candidate, Form, NoReuse, ReuseFact};
pub(crate) use flow::free_locals;

pub mod dump;

use crate::hir::*;
use crate::visit::by_ref::{walk_block, Node as Walked};

/// Limits on the work done for one function (ADR 0067 section 4).
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub depth: usize,
    pub locals: usize,
    pub uses: usize,
    /// Passes over one loop, and over one recursive component.
    pub iterations: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Budget { depth: 256, locals: 4096, uses: 65536, iterations: 64 }
    }
}

/// How a function uses one parameter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParamSummary {
    /// Stored, captured, or passed where it's kept: it may outlive the
    /// call other than through its result or error.
    pub kept: bool,
    /// May be part of the result, or of an error it raises, so either may
    /// share its storage.
    pub returned: bool,
    /// Storage it shares may be written (a copy-on-write copy today).
    pub mutated: bool,
    /// Something during the call may release or replace storage it
    /// depends on: a call to C, through a function value, or to a callee
    /// that may.
    pub invalidated: bool,
}

impl ParamSummary {
    pub const PESSIMISTIC: ParamSummary = ParamSummary { kept: true, returned: true, mutated: true, invalidated: true };
}

/// One use of a local, identified as ADR 0067 section 9 says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub local: LocalId,
    /// The statement's position in a pre-order walk of the body.
    pub stmt: usize,
    /// The use's position among the statement's own uses, in evaluation order.
    pub occurrence: usize,
    pub line: usize,
    /// No later use follows on any path.
    pub last: bool,
    pub in_loop: bool,
    /// The innermost loop around the use, numbered in pre-order; a lambda
    /// the callee may run many times counts as one.
    pub loop_id: Option<usize>,
    /// The address of the `HExpr` read, for a use that is a local read as
    /// an expression; 0 for a place, a compound assignment or a capture.
    pub address: usize,
}

/// How a value may outlive its function.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Escape {
    Returned,
    Raised,
    Captured,
    Extern,
    UnknownCall,
    /// Passed to a parameter the named function keeps.
    KeptBy(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EscapeFact {
    pub line: usize,
    pub how: Escape,
}

/// A local whose type needs dropping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub local: LocalId,
    /// False for a parameter, which the caller owns.
    pub owned: bool,
    /// Every way it may escape, by line.
    pub escapes: Vec<EscapeFact>,
    /// Other bindings that may share its storage.
    pub aliases: Vec<LocalId>,
    /// It, or a binding that may share its storage, is changed.
    pub mutated: bool,
}

/// Where a parameter stops being only read, by line, for the `borrow`
/// check (ADR 0067 O2b).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParamEvidence {
    /// Every way it may outlive the call, by line.
    pub escapes: Vec<EscapeFact>,
    /// The first change to it or to storage it may share.
    pub changed: Option<usize>,
    /// The first call that may release or replace what it depends on.
    pub invalidated: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Analysis {
    Complete,
    /// No facts: why, and the summary is pessimistic.
    Pessimistic(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FnFacts {
    pub analysis: Analysis,
    /// Something it calls may release or replace storage it can see.
    pub invalidates: bool,
    pub params: Vec<ParamSummary>,
    /// Per parameter, whether the function takes ownership of it (O7).
    pub owned: Vec<bool>,
    /// Per parameter, the lines behind its summary.
    pub evidence: Vec<ParamEvidence>,
    pub uses: Vec<Use>,
    pub bindings: Vec<Binding>,
    /// Each `for` over an array, in program order.
    pub loops: Vec<LoopFact>,
    /// Each last use of an owned value, proven a move or not, in use order.
    pub moves: Vec<MoveFact>,
    /// Each pipeline ending in a reduction, fused or not, in program order.
    pub chains: Vec<ChainFact>,
    /// Each `map` or `filter` that could write into its source, in
    /// statement order.
    pub reuses: Vec<ReuseFact>,
}

/// One entry per `HProgram::fns`; `None` for generic templates, which are
/// never emitted.
pub struct Facts {
    pub fns: Vec<Option<FnFacts>>,
}

pub fn analyze(prog: &HProgram) -> Facts {
    analyze_with(prog, &Budget::default())
}

pub fn analyze_with(prog: &HProgram, budget: &Budget) -> Facts {
    let _p = crate::profile::phase("ownership.analyze");
    let n = prog.fns.len();
    let emitted: Vec<bool> = prog.fns.iter().map(|f| !f.is_generic()).collect();
    // Analysed functions start from the optimistic summary and only move
    // towards the pessimistic one; a template is never analysed, so a call
    // to one keeps and invalidates everything.
    let mut summaries = Summaries {
        params: prog.fns.iter().zip(&emitted)
            .map(|(f, &e)| vec![if e { ParamSummary::default() } else { ParamSummary::PESSIMISTIC }; f.params.len()]).collect(),
        invalidates: emitted.iter().map(|&e| !e).collect(),
    };
    let mut facts: Vec<Option<FnFacts>> = vec![None; n];
    for scc in components(prog, &emitted) {
        let mut failure = None;
        let mut settled = false;
        for _ in 0..budget.iterations {
            let mut changed = false;
            for &i in &scc {
                match function(prog, &prog.fns[i], &summaries, budget) {
                    Ok(f) => {
                        if f.params != summaries.params[i] || f.invalidates != summaries.invalidates[i] {
                            summaries.params[i] = f.params.clone();
                            summaries.invalidates[i] = f.invalidates;
                            changed = true;
                        }
                        facts[i] = Some(f);
                    }
                    Err(why) => failure = Some(format!("{}: {why}", prog.fns[i].name)),
                }
            }
            if failure.is_some() {
                break;
            }
            if !changed {
                settled = true;
                break;
            }
        }
        if !settled && failure.is_none() {
            failure = Some(format!("its recursive calls needed more than {} passes", budget.iterations));
        }
        if let Some(why) = failure {
            for &i in &scc {
                summaries.params[i] = vec![ParamSummary::PESSIMISTIC; prog.fns[i].params.len()];
                summaries.invalidates[i] = true;
                facts[i] = Some(FnFacts {
                    analysis: Analysis::Pessimistic(why.clone()),
                    invalidates: true,
                    params: summaries.params[i].clone(),
                    owned: vec![false; prog.fns[i].params.len()],
                    evidence: Vec::new(),
                    uses: Vec::new(),
                    bindings: Vec::new(),
                    loops: Vec::new(),
                    moves: Vec::new(),
                    chains: Vec::new(),
                    reuses: Vec::new(),
                });
            }
        }
    }
    Facts { fns: facts }
}

/// What callers see of each function while the facts are computed.
pub(super) struct Summaries {
    pub params: Vec<Vec<ParamSummary>>,
    /// The function may release or replace storage it can reach.
    pub invalidates: Vec<bool>,
}

/// The facts for one function, given its callees' summaries.
fn function(prog: &HProgram, f: &HFn, summaries: &Summaries, budget: &Budget) -> Result<FnFacts, String> {
    if f.locals.len() > budget.locals {
        return Err(format!("more than {} locals", budget.locals));
    }
    let mut lower = lower::Lower::new(f, budget);
    let root = lower.block(&f.body);
    if let Some(why) = lower.error.take() {
        return Err(why);
    }
    let mut uses = lower.uses;
    let array_loops = lower.array_loops;
    let definitions = lower.definitions;
    let holders = lower.holders;
    // A lambda's own locals stay in the table after defunctionalization
    // moves its body out; only parameters and locals the body writes are
    // this function's.
    let mut written = vec![false; f.locals.len()];
    lower::defined(&root, &mut written);
    let mut live = live::Live { uses: &mut uses, locals: f.locals.len(), iterations: budget.iterations, fails: Vec::new() };
    let empty = live::Set::empty(f.locals.len());
    live.live(&root, &empty, &empty, &empty)?;

    let mut flow = flow::Flow::new(prog, f, summaries);
    flow.block(&f.body);
    let invalidates = flow.unknown_calls || flow.invalidating_call;
    let successors = successors(&flow);
    let reach = |start: LocalId| reached(&successors, flow.sinks.len(), start);
    let mut bindings = Vec::new();
    let mut params = Vec::new();
    let components = alias_components(&flow.edges, flow.nodes());
    // A group of nodes that may share storage is changed if any of them
    // is, or reaches a callee that changes what it's given.
    let mut group_mutated = vec![false; flow.nodes()];
    for (node, m) in flow.mutated.iter().enumerate() {
        group_mutated[components[node]] |= m.is_some();
    }
    for &(from, to) in &flow.edges {
        if let flow::Dest::Sink(s) = to {
            group_mutated[components[from]] |= flow.sinks[s].mutates;
        }
    }
    for (id, local) in f.locals.iter().enumerate() {
        let is_param = f.params.contains(&id);
        if (!local.ty.needs_drop() && !is_param) || !(is_param || written[id]) {
            continue;
        }
        let (locals, sinks) = reach(id);
        let mut escapes: Vec<EscapeFact> = sinks.iter().map(|&s| &flow.sinks[s]).filter(|s| s.escapes)
            .map(|s| EscapeFact { how: s.how.clone(), line: s.line }).collect();
        escapes.sort();
        escapes.dedup();
        let changed = locals.iter().filter_map(|&l| flow.mutated[l])
            .chain(sinks.iter().map(|&s| &flow.sinks[s]).filter(|s| s.mutates).map(|s| s.line)).min();
        let mutated = changed.is_some();
        if local.ty.needs_drop() {
            let aliases = (0..f.locals.len())
                .filter(|&o| o != id && components[o] == components[id] && f.locals[o].ty.needs_drop()).collect();
            bindings.push(Binding { local: id, owned: !is_param, escapes: escapes.clone(), aliases, mutated: group_mutated[components[id]] });
        }
        if is_param {
            let out = |e: &EscapeFact| matches!(e.how, Escape::Returned | Escape::Raised);
            let returned = escapes.iter().any(out);
            let kept = escapes.iter().any(|e| !out(e));
            let evidence = ParamEvidence { escapes, changed, invalidated: if invalidates { flow.invalidated_at } else { None } };
            params.push((id, ParamSummary { kept, returned, mutated, invalidated: invalidates }, evidence));
        }
    }
    let of = |p: &LocalId| params.iter().find(|(id, ..)| id == p);
    let evidence = f.params.iter().map(|p| of(p).map(|(.., e)| e.clone()).unwrap_or_default()).collect();
    let params: Vec<ParamSummary> = f.params.iter().map(|p| of(p).map(|(_, s, _)| *s).unwrap_or_default()).collect();
    let loops = array_loops.into_iter().map(|(stmt, s)| loops::fact(prog, &summaries.invalidates, stmt, s)).collect();
    let mut moves = moves::facts(prog, f, &uses, &definitions, &holders);
    // Without them, a field is shared as before.
    moves.extend(moves::field_facts(prog, f, &definitions, budget).unwrap_or_default());
    let owned = moves::owned_params(f, &params, &mut moves);
    let chains = chains::facts(prog, f);
    let reuses = reuse::facts(f, &moves, &definitions);
    Ok(FnFacts { analysis: Analysis::Complete, invalidates, params, owned, evidence, uses, bindings, loops, moves, chains, reuses })
}

/// The flow nodes and sinks reachable from `start` along value edges.
fn reached(successors: &[Vec<flow::Dest>], sink_count: usize, start: LocalId) -> (Vec<usize>, Vec<usize>) {
    let mut seen = vec![false; successors.len()];
    let mut seen_sink = vec![false; sink_count];
    let mut sinks = Vec::new();
    let mut stack = vec![start];
    seen[start] = true;
    let mut found = vec![start];
    while let Some(l) = stack.pop() {
        for &to in &successors[l] {
            match to {
                flow::Dest::Local(t) if !seen[t] => {
                    seen[t] = true;
                    found.push(t);
                    stack.push(t);
                }
                flow::Dest::Sink(s) if !seen_sink[s] => {
                    seen_sink[s] = true;
                    sinks.push(s);
                }
                _ => {}
            }
        }
    }
    sinks.sort_unstable();
    (found, sinks)
}

/// Each flow node's outgoing edges, so a walk visits each edge once.
fn successors(flow: &flow::Flow<'_>) -> Vec<Vec<flow::Dest>> {
    let mut out = vec![Vec::new(); flow.nodes()];
    for &(from, to) in &flow.edges {
        out[from].push(to);
    }
    out
}

/// A component number per flow node: nodes joined by any value edge, in
/// either direction, may share storage.
fn alias_components(edges: &[(usize, flow::Dest)], nodes: usize) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..nodes).collect();
    fn root(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    for &(from, to) in edges {
        if let flow::Dest::Local(t) = to {
            let (a, b) = (root(&mut parent, from), root(&mut parent, t));
            parent[a.max(b)] = a.min(b);
        }
    }
    (0..nodes).map(|x| root(&mut parent, x)).collect()
}

/// The emitted functions grouped into strongly connected components of
/// the call graph, callees before callers (Tarjan's algorithm).
fn components(prog: &HProgram, emitted: &[bool]) -> Vec<Vec<usize>> {
    let calls: Vec<Vec<usize>> = prog.fns.iter().map(|f| {
        let mut out = Vec::new();
        walk_block(&f.body, &mut |n| {
            if let Walked::Expr(HExpr { kind: HExprKind::Call(g, _), .. }) = n {
                out.push(*g);
            }
        });
        out.sort_unstable();
        out.dedup();
        out
    }).collect();
    // Tarjan's algorithm with an explicit stack, so a long call chain
    // can't overflow the thread's stack.
    let n = prog.fns.len();
    let mut index: Vec<Option<usize>> = vec![None; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut next = 0;
    let mut out = Vec::new();
    for root in 0..n {
        if index[root].is_some() {
            continue;
        }
        // Each frame: a function and how many of its callees it has visited.
        let mut frames = vec![(root, 0usize)];
        index[root] = Some(next);
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut i)) = frames.last_mut() {
            if let Some(&w) = calls[v].get(*i) {
                *i += 1;
                match index[w] {
                    None => {
                        index[w] = Some(next);
                        low[w] = next;
                        next += 1;
                        stack.push(w);
                        on_stack[w] = true;
                        frames.push((w, 0));
                    }
                    Some(iw) if on_stack[w] => low[v] = low[v].min(iw),
                    Some(_) => {}
                }
                continue;
            }
            frames.pop();
            if let Some(&(parent, _)) = frames.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if Some(low[v]) == index[v] {
                let mut scc = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    scc.push(w);
                    if w == v {
                        break;
                    }
                }
                scc.sort_unstable();
                out.push(scc);
            }
        }
    }
    out.into_iter().map(|scc| scc.into_iter().filter(|&i| emitted[i]).collect::<Vec<_>>())
        .filter(|scc| !scc.is_empty()).collect()
}

#[cfg(test)]
mod tests;
