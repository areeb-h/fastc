//! Syntactic may-effects, not a proof of purity or termination.
//! All branches and deferred bodies are included conservatively.
use crate::hir::*;
use crate::visit::by_ref::{walk_block, walk_stmt, Node};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub reads: BTreeSet<LocalId>,
    pub writes: BTreeSet<LocalId>,
    pub defines: BTreeSet<LocalId>,
    pub may_allocate: bool,
    pub may_fail: bool,
    pub may_output: bool,
    pub unknown_call: bool,
    pub control: bool,
}

impl Effects {
    pub fn references(&self, id: LocalId) -> bool {
        self.reads.contains(&id) || self.writes.contains(&id)
    }

    fn place(&mut self, p: &Place) {
        self.reads.insert(p.local);
        self.writes.insert(p.local);
        self.may_allocate = true; // COW
        self.may_fail = true;
    }

    fn pattern(&mut self, p: &HPat) {
        match p {
            HPat::Bind(id) => { self.defines.insert(*id); }
            HPat::Variant { fields, .. } => {
                for (_, p) in fields { self.pattern(p); }
            }
            HPat::Or(ps) => {
                for p in ps { self.pattern(p); }
            }
            HPat::Some(p) | HPat::Member(_, p) => self.pattern(p),
            HPat::Wild | HPat::Int(_) | HPat::Range { .. } |
            HPat::Bool(_) | HPat::Str(_) | HPat::None => {}
        }
    }

    fn expr(&mut self, e: &HExpr) {
        use HExprKind::*;
        match &e.kind {
            Local(id) => { self.reads.insert(*id); }
            Int(_) | Decimal(_) | Float(_) | Bool(_) | Str(_) | ApiDoc(_) | None | Tuple(_) |
            Record { .. } | Variant { .. } | Some(_) | Field(..) |
            BitNot(_) | Not(_) | And(..) | Or(..) | IfElse(..) => {}
            Array(_) | Map(_) | Interp(_) => {
                self.may_allocate = true;
                self.may_fail = true;
            }
            LogWrite(_) => self.may_output = true,
            IntNeg(_) | FloatNeg(_) | Arith(..) | Cmp(..) | Index { .. } | Key { .. } => {
                self.may_fail = true;
            }
            Call(..) | ExternCall(..) | CallParam(..) | CallFn(..) => {
                self.unknown_call = true;
                self.may_allocate = true;
                self.may_fail = true;
                self.may_output = true;
                self.control = true;
                if let CallParam(id, _) = &e.kind { self.reads.insert(*id); }
            }
            Lambda(l) => self.defines.extend(l.params.iter().copied()),
            MakeFn(l, _) => {
                self.defines.extend(l.params.iter().copied());
                self.may_allocate = true;
                self.may_fail = true;
            }
            Inline { binds, .. } => self.defines.extend(binds.iter().map(|(id, _)| *id)),
            Each { lambda, .. } => {
                self.defines.extend(lambda.params.iter().copied());
                self.may_allocate = true;
                self.may_fail = true;
                self.control = true;
            }
            // Freeing a block changes what its binding holds (ADR 0067 O6).
            Builtin(crate::hir::Builtin::BlockFree, args) => {
                self.may_allocate = true;
                self.may_fail = true;
                if let [HExpr { kind: Local(x), .. }, ..] = args.as_slice() {
                    self.writes.insert(*x);
                }
            }
            Builtin(b, _) => match b {
                crate::hir::Builtin::Print(_) => {
                    self.may_output = true;
                    self.may_allocate = true;
                    self.may_fail = true;
                }
                crate::hir::Builtin::ArrCount | crate::hir::Builtin::IntWrap | crate::hir::Builtin::BlockCount | crate::hir::Builtin::ArrContains => {}
                crate::hir::Builtin::Wrapping(_) => {}
                crate::hir::Builtin::Decimal(_) | crate::hir::Builtin::SumInt | crate::hir::Builtin::SumFloat |
                crate::hir::Builtin::IntToFloat | crate::hir::Builtin::FloatToInt |
                crate::hir::Builtin::IntAbs | crate::hir::Builtin::FloatAbs |
                crate::hir::Builtin::Sqrt | crate::hir::Builtin::Trunc |
                crate::hir::Builtin::Ceil | crate::hir::Builtin::Floor |
                crate::hir::Builtin::Round | crate::hir::Builtin::IntTo |
                crate::hir::Builtin::ReadBytes(_) | crate::hir::Builtin::Panic |
                crate::hir::Builtin::Min | crate::hir::Builtin::Max => self.may_fail = true,
                crate::hir::Builtin::Enumerate | crate::hir::Builtin::Take | crate::hir::Builtin::Flatten | crate::hir::Builtin::ArrayRepeat | crate::hir::Builtin::Copy |
                crate::hir::Builtin::BlockAlloc | crate::hir::Builtin::BlockToArray | crate::hir::Builtin::BlockFree |
                crate::hir::Builtin::ScratchMark | crate::hir::Builtin::ScratchPush | crate::hir::Builtin::ScratchTake |
                crate::hir::Builtin::TaskCall | crate::hir::Builtin::TaskLast | crate::hir::Builtin::TaskResume |
                crate::hir::Builtin::TaskCancel | crate::hir::Builtin::TaskDue | crate::hir::Builtin::TaskWait |
                crate::hir::Builtin::TaskExpired | crate::hir::Builtin::TaskCount |
                crate::hir::Builtin::ArraySlice | crate::hir::Builtin::ArraySliceFrom |
                crate::hir::Builtin::Map(_) | crate::hir::Builtin::Text(_) => {
                    self.may_allocate = true;
                    self.may_fail = true;
                }
                // A std.par call allocates its result and runs functions
                // that may fail (ADR 0117).
                crate::hir::Builtin::Par(_) => {
                    self.may_allocate = true;
                    self.may_fail = true;
                    self.control = true;
                }
            },
            Push(p, _) | Append(p, _) | Pop(p) | Truncate(p, _) | Sort(p, _) | Remove(p, _) | WriteBytes { place: p, .. } => self.place(p),
            Match { arms, .. } => {
                self.control = true;
                for arm in arms { self.pattern(&arm.pat); }
            }
            Catch { bind, .. } => {
                self.defines.extend(bind.iter().copied());
                self.control = true;
                self.may_fail = true;
            }
            Try(_) | Fallible { .. } => {
                self.control = true;
                self.may_fail = true;
            }
        }
    }

    fn stmt(&mut self, s: &HStmt) {
        use HStmtKind::*;
        match &s.kind {
            Let { local, .. } => { self.defines.insert(*local); }
            Assign { local, .. } => { self.writes.insert(*local); }
            Compound { local, .. } => {
                self.reads.insert(*local);
                self.writes.insert(*local);
                self.may_fail = true;
            }
            PlaceSet { place, .. } | PlaceCompound { place, .. } => self.place(place),
            Expr(_) | Seq(_) | If { .. } | Region { .. } => {}
            IfLet { local, .. } => { self.defines.insert(*local); }
            ForRange { var, .. } | ForArray { var, .. } => {
                self.defines.extend(var.iter().copied());
                self.control = true;
            }
            While { .. } | Return(_) | Raise(_) | Break | Continue => self.control = true,
        }
    }
}

pub fn summarize(s: &HStmt) -> Effects {
    let mut effects = Effects::default();
    walk_stmt(s, &mut |node| match node {
        Node::Expr(e) => effects.expr(e),
        Node::Stmt(s) => effects.stmt(s),
    });
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_roots_and_nested_effects_are_visible() {
        let src = "fn main() {\n    mut a: [int] = [1]\n    mut total = 0\n    for i in 0..1 {\n        a[i] = 2\n        total += a[i]\n        print(total)\n    }\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("effects.fc", src.to_owned());
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        let a = f.locals.iter().position(|l| l.name == "a").unwrap();
        let total = f.locals.iter().position(|l| l.name == "total").unwrap();
        let e = summarize(&f.body.stmts[2]);
        assert!(e.reads.contains(&a) && e.writes.contains(&a));
        assert!(e.reads.contains(&total) && e.writes.contains(&total));
        assert!(e.may_allocate && e.may_fail && e.may_output && e.control);
        assert!(!e.unknown_call);
    }
}

// Function-level facts deliberately exclude local IDs: they are scoped to
// their owning function. These are may-effects, not purity certificates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FunctionEffects {
    pub may_allocate: bool,
    pub may_fail: bool,
    pub may_output: bool,
    pub unknown_call: bool,
    pub may_not_return: bool,
}

impl FunctionEffects {
    fn merge(&mut self, other: Self) -> bool {
        let before = *self;
        self.may_allocate |= other.may_allocate;
        self.may_fail |= other.may_fail;
        self.may_output |= other.may_output;
        self.unknown_call |= other.unknown_call;
        self.may_not_return |= other.may_not_return;
        *self != before
    }

    fn unknown() -> Self {
        Self { may_allocate: true, may_fail: true, may_output: true, unknown_call: true, may_not_return: true }
    }
}

/// Conservative transitive effects in HIR function-index order.
/// Direct calls conservatively retain possible stack failure and divergence.
/// No optimization is authorized by these facts alone.
pub fn function_effects(program: &HProgram) -> Vec<FunctionEffects> {
    let n = program.fns.len();
    let mut facts = vec![FunctionEffects::default(); n];
    let mut callers = vec![Vec::new(); n];
    for (i, function) in program.fns.iter().enumerate() {
        let mut local = Effects::default();
        let mut edges = BTreeSet::new();
        let mut may_not_return = false;
        walk_block(&function.body, &mut |node| match node {
            Node::Expr(e) => {
                if let HExprKind::Call(target, _) = &e.kind {
                    edges.insert(*target);
                    local.may_fail = true;
                    may_not_return = true;
                } else {
                    local.expr(e);
                }
            }
            Node::Stmt(s) => {
                if matches!(&s.kind, HStmtKind::While { .. }) { may_not_return = true; }
                local.stmt(s);
            }
        });
        facts[i] = FunctionEffects {
            may_allocate: local.may_allocate,
            may_fail: local.may_fail || function.errs.is_some(),
            may_output: local.may_output,
            unknown_call: local.unknown_call,
            may_not_return: may_not_return || local.unknown_call,
        };
        for target in edges {
            if target < n { callers[target].push(i); }
            else { facts[i].merge(FunctionEffects::unknown()); }
        }
    }
    propagate(&mut facts, &callers);
    facts
}

fn propagate(facts: &mut [FunctionEffects], callers: &[Vec<usize>]) {
    use std::collections::VecDeque;
    let mut queue: VecDeque<usize> = (0..facts.len()).collect();
    let mut queued = vec![true; facts.len()];
    while let Some(i) = queue.pop_front() {
        queued[i] = false;
        let fact = facts[i];
        for &caller in &callers[i] {
            if facts[caller].merge(fact) && !queued[caller] {
                queued[caller] = true;
                queue.push_back(caller);
            }
        }
    }
}

#[test]
fn transitive_effects_follow_calls_without_merging_local_ids() {
    let src = "fn leaf() { print(1) }\nfn middle() { leaf() }\nfn main() { middle() }\nfn identity(x: int) -> int = x\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("effects.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let facts = function_effects(&program);
    assert!(facts[program.main].may_output);
    assert!(facts[program.main].may_allocate);
    assert!(!facts[program.main].unknown_call);
    let id = program.fns.iter().position(|f| f.name == "identity").unwrap();
    assert_eq!(facts[id], FunctionEffects::default());
}

#[test]
fn effect_worklist_converges_on_cycles() {
    let mut facts = vec![FunctionEffects::default(); 3];
    facts[2].may_output = true;
    propagate(&mut facts, &[vec![1], vec![0, 2], vec![1]]);
    assert!(facts.iter().all(|f| f.may_output));
}

#[test]
fn propagation_matches_independent_reachability_oracle() {
    // All directed graphs on three vertices, including self edges.
    // Independently compute transitive reachability, then union seed facts.
    for graph in 0u16..512 {
        let mut callers = vec![Vec::new(); 3];
        for from in 0..3 {
            for (to, incoming) in callers.iter_mut().enumerate() {
                if graph & (1 << (from * 3 + to)) != 0 {
                    incoming.push(from);
                }
            }
        }
        for seed in 0u8..8 {
            let initial: Vec<_> = (0..3).map(|i| FunctionEffects {
                may_output: seed & (1 << i) != 0,
                may_allocate: i == 0,
                may_fail: i == 1,
                unknown_call: i == 2,
                may_not_return: i == 2,
            }).collect();
            let mut actual = initial.clone();
            propagate(&mut actual, &callers);
            for (from, result) in actual.iter().enumerate() {
                let mut reachable = [false; 3];
                reachable[from] = true;
                for _ in 0..3 {
                    for a in 0..3 {
                        for b in 0..3 {
                            if reachable[a] && graph & (1 << (a * 3 + b)) != 0 {
                                reachable[b] = true;
                            }
                        }
                    }
                }
                let any = |predicate: fn(&FunctionEffects) -> bool| {
                    initial.iter().enumerate().any(|(i, f)| reachable[i] && predicate(f))
                };
                assert_eq!(*result, FunctionEffects {
                    may_output: any(|f| f.may_output),
                    may_allocate: any(|f| f.may_allocate),
                    may_fail: any(|f| f.may_fail),
                    unknown_call: any(|f| f.unknown_call),
                    may_not_return: any(|f| f.may_not_return),
                }, "graph={graph} seed={seed} caller={from}");
            }
        }
    }
}

// Local usage is not an escape or borrowing certificate. In particular,
// reads include values passed onward, returned, or captured by lambdas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParameterUsage {
    pub local: LocalId,
    pub read: bool,
    pub written: bool,
}

pub fn parameter_usage(function: &HFn) -> Vec<ParameterUsage> {
    let mut effects = Effects::default();
    walk_block(&function.body, &mut |node| match node {
        Node::Expr(e) => effects.expr(e),
        Node::Stmt(s) => effects.stmt(s),
    });
    function.params.iter().map(|&local| ParameterUsage {
        local,
        read: effects.reads.contains(&local),
        written: effects.writes.contains(&local),
    }).collect()
}

#[test]
fn parameter_usage_preserves_parameter_order_and_local_scope() {
    let src = "fn choose(a: int, b: int) -> int = b\nfn main() { print(choose(1, 2)) }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("usage.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let f = program.fns.iter().find(|f| f.name == "choose").unwrap();
    let usage = parameter_usage(f);
    assert_eq!(usage, vec![
        ParameterUsage { local: f.params[0], read: false, written: false },
        ParameterUsage { local: f.params[1], read: true, written: false },
    ]);
}

/// Deliberately narrow syntactic classification, not a lifetime proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterEscape {
    Unused,
    DirectReturn,
    Unproven,
}

/// Recognize only an entire body consisting of a direct parameter return.
/// Other uses, including aliases, captures and forwarding, remain unproven.
pub fn parameter_escape(function: &HFn) -> Vec<ParameterEscape> {
    let returned = match function.body.stmts.as_slice() {
        [stmt] => match &stmt.kind {
            HStmtKind::Return(Some(expr)) => match &expr.kind {
                HExprKind::Local(id) => Some(*id),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    };
    parameter_usage(function).into_iter().map(|usage| {
        if usage.written {
            ParameterEscape::Unproven
        } else if returned == Some(usage.local) {
            ParameterEscape::DirectReturn
        } else if !usage.read {
            ParameterEscape::Unused
        } else {
            ParameterEscape::Unproven
        }
    }).collect()
}

#[test]
fn parameter_escape_recognizes_only_direct_returns() {
    let src = "fn identity(a: [int]) -> [int] = a\nfn count(a: [int]) -> int = a.count()\nfn forward(a: [int]) -> [int] = identity(a)\nfn choose(a: int, b: int) -> int = b\nfn main() {}\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("escape.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let facts = |name: &str| parameter_escape(program.fns.iter().find(|f| f.name == name).unwrap());
    assert_eq!(facts("identity"), vec![ParameterEscape::DirectReturn]);
    assert_eq!(facts("count"), vec![ParameterEscape::Unproven]);
    assert_eq!(facts("forward"), vec![ParameterEscape::Unproven]);
    assert_eq!(facts("choose"), vec![ParameterEscape::Unused, ParameterEscape::DirectReturn]);
}


/// Execution effects are independent of allocation, failure and purity.
/// Output is currently synchronous and may block. Unknown calls are top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExecutionEffects {
    pub may_suspend: bool,
    pub may_block: bool,
}

impl ExecutionEffects {
    fn merge(&mut self, other: Self) -> bool {
        let before = *self;
        self.may_suspend |= other.may_suspend;
        self.may_block |= other.may_block;
        *self != before
    }
}

/// Prototype analysis only: seeds describe trusted intrinsic or interface
/// contracts in HIR function order. It lowers nothing: which functions the
/// emitter makes resumable is `crate::suspension` (ADR 0107, C1).
/// Reject mismatched seed tables rather than silently losing effects.
pub fn execution_effects(program: &HProgram, seeds: &[ExecutionEffects]) -> Option<Vec<ExecutionEffects>> {
    let n = program.fns.len();
    if seeds.len() != n { return None; }
    let mut facts = seeds.to_vec();
    let mut callers = vec![Vec::new(); n];
    let unknown = ExecutionEffects { may_suspend: true, may_block: true };
    for (i, function) in program.fns.iter().enumerate() {
        let mut edges = BTreeSet::new();
        walk_block(&function.body, &mut |node| {
            if let Node::Expr(e) = node {
                match &e.kind {
                    HExprKind::Call(target, _) => { edges.insert(*target); }
                    HExprKind::CallParam(..) => { facts[i].merge(unknown); }
                    // C code may block, but it can't suspend a fastc task.
                    HExprKind::ExternCall(..) | HExprKind::Builtin(Builtin::Print(_) | Builtin::Panic, _) => {
                        facts[i].may_block = true;
                    }
                    _ => {}
                }
            }
        });
        for target in edges {
            if target < n { callers[target].push(i); }
            else { facts[i].merge(unknown); }
        }
    }
    let mut queue: std::collections::VecDeque<_> = (0..n).collect();
    let mut queued = vec![true; n];
    while let Some(i) = queue.pop_front() {
        queued[i] = false;
        let fact = facts[i];
        for &caller in &callers[i] {
            if facts[caller].merge(fact) && !queued[caller] {
                queued[caller] = true;
                queue.push_back(caller);
            }
        }
    }
    Some(facts)
}

#[test]
fn execution_effects_distinguish_suspension_and_blocking() {
    let src = "fn leaf() {}\nfn middle() { leaf() }\nfn output() { print(1) }\nfn main() { middle() }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("execution.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let index = |name: &str| program.fns.iter().position(|f| f.name == name).unwrap();
    let mut seeds = vec![ExecutionEffects::default(); program.fns.len()];
    seeds[index("leaf")].may_suspend = true;
    let facts = execution_effects(&program, &seeds).unwrap();
    assert!(facts[program.main].may_suspend);
    assert!(!facts[program.main].may_block);
    assert!(facts[index("output")].may_block);
    assert!(!facts[index("output")].may_suspend);
    assert!(execution_effects(&program, &[]).is_none());
}


/// Initial lowering decision, independent of blocking policy.
/// A direct call is permitted only when suspension is ruled out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionLowering {
    Direct,
    Resumable,
}

pub fn execution_lowering(program: &HProgram, seeds: &[ExecutionEffects])
    -> Option<Vec<ExecutionLowering>> {
    Some(execution_effects(program, seeds)?.into_iter().map(|effect| {
        if effect.may_suspend { ExecutionLowering::Resumable }
        else { ExecutionLowering::Direct }
    }).collect())
}

#[test]
fn execution_lowering_preserves_direct_calls_and_recursive_suspension() {
    let src = "fn a() { b() }\nfn b() { a() }\nfn output() { print(1) }\nfn main() { a() }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("lowering.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let index = |name: &str| program.fns.iter().position(|f| f.name == name).unwrap();
    let mut seeds = vec![ExecutionEffects::default(); program.fns.len()];
    assert!(execution_lowering(&program, &seeds).unwrap().iter()
        .all(|mode| *mode == ExecutionLowering::Direct));
    seeds[index("b")].may_suspend = true;
    let modes = execution_lowering(&program, &seeds).unwrap();
    for name in ["a", "b", "main"] {
        assert_eq!(modes[index(name)], ExecutionLowering::Resumable);
    }
    assert_eq!(modes[index("output")], ExecutionLowering::Direct);
    assert!(execution_lowering(&program, &[]).is_none());
}


/// Check explicit no-suspension contracts against the inferred fixed point.
/// Indices are HIR-local; callers must bind contracts after name resolution.
pub fn suspension_contract_violations(program: &HProgram, seeds: &[ExecutionEffects],
    synchronous: &[bool]) -> Option<Vec<usize>> {
    if synchronous.len() != program.fns.len() { return None; }
    Some(execution_effects(program, seeds)?.iter().zip(synchronous).enumerate()
        .filter_map(|(i, (effect, sync))| (*sync && effect.may_suspend).then_some(i))
        .collect())
}

#[test]
fn synchronous_contract_rejects_transitive_suspension_not_blocking() {
    let src = "fn leaf() {}\nfn middle() { leaf() }\nfn output() { print(1) }\nfn main() { middle() }\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("contract.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let index = |name: &str| program.fns.iter().position(|f| f.name == name).unwrap();
    let mut seeds = vec![ExecutionEffects::default(); program.fns.len()];
    let mut sync = vec![false; program.fns.len()];
    sync[index("middle")] = true;
    sync[index("output")] = true;
    assert!(suspension_contract_violations(&program, &seeds, &sync).unwrap().is_empty());
    seeds[index("leaf")].may_suspend = true;
    assert_eq!(suspension_contract_violations(&program, &seeds, &sync),
        Some(vec![index("middle")]));
    assert!(suspension_contract_violations(&program, &seeds, &[]).is_none());
}

/// Prefix of the functions the view compiler generates for event handlers
/// (fastc_syntax::ui::ir::HANDLER_PREFIX).
pub const UI_HANDLER_PREFIX: &str = "ui__handler_";
/// Prefix of the generated function holding a client view's body, which
/// runs in the browser (ADR 0076).
pub const UI_CLIENT_PREFIX: &str = "ui__client_";

/// A function's declared name, without the module prefix (`fcmod_<hex>_`)
/// module checking gives it for native emission.
fn declared_name(name: &str) -> &str {
    name.strip_prefix("fcmod_").and_then(|rest| rest.split_once('_')).map_or(name, |(_, n)| n)
}

/// Event handlers of interactive views run on GET requests, which browsers,
/// crawlers and link prefetchers may repeat. A handler may only compute new
/// view state: transitively, no output and no call whose effects can't be
/// established (C functions, which reach files, the network, databases and
/// processes, or function values the analysis can't follow). Unknown
/// effects are refused, never trusted.
///
/// A client view's whole body (its handlers included) also runs in the
/// browser, which has no files, network, database or process, and whose
/// output is the view's markup alone: the same rule applies to all of it.
///
/// Returns each offending function's declared name with the reason.
pub fn ui_handler_violations(program: &HProgram) -> Vec<(String, &'static str)> {
    let checked = |f: &HFn| {
        let n = declared_name(&f.name);
        n.starts_with(UI_HANDLER_PREFIX) || n.starts_with(UI_CLIENT_PREFIX)
    };
    if !program.fns.iter().any(checked) {
        return Vec::new();
    }
    let facts = function_effects(program);
    let mut out = Vec::new();
    for (f, fact) in program.fns.iter().zip(&facts) {
        let name = declared_name(&f.name);
        if !checked(f) || out.iter().any(|(n, _): &(String, &str)| n == name) {
            continue;
        }
        if fact.unknown_call {
            out.push((name.to_owned(), "it calls code whose effects can't be established: a C function (files, network, databases, processes) or a function value"));
        } else if fact.may_output {
            out.push((name.to_owned(), "it writes output"));
        }
    }
    out
}
