//! Backend-independent guarded actions over typed HIR.
//! Plans retain the original statements; they do not execute or rewrite HIR.
use crate::analysis::Interval;
use crate::hir::*;
pub use crate::periodic_pipeline::{PeriodicPipeline, RuntimePeriod};
pub use crate::polynomial::Polynomial;
use crate::symbolic::{self, PairDistance, PeriodicDot};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Original,
    PeriodicDot(PeriodicDot),
    PeriodicPipeline(PeriodicPipeline),
    VirtualRange(VirtualRange),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub start: usize,
    pub len: usize,
    pub action: Action,
}

/// Partition top-level statements in order without overlapping rewrites.
pub fn regions(f: &HFn) -> Vec<Region> {
    let mut result = Vec::new();
    let mut at = 0;
    while at < f.body.stmts.len() {
        let (len, action) = match symbolic::periodic_dot(f, at) {
            Some(p) => (5, Action::PeriodicDot(p)),
            None => match crate::periodic_pipeline::fold(f, at) {
                Some(value) => (3, Action::PeriodicPipeline(value)),
                None => match virtual_range(f, at) {
                    Some(bound) => (3, Action::VirtualRange(bound)),
                    None => (1, Action::Original),
                },
            },
        };
        result.push(Region { start: at, len, action });
        at += len;
    }
    result
}

/// A bounded-domain histogram candidate. The backend supplies its current
/// domain facts; the runtime must still check actual values and arithmetic.
pub fn histogram(
    s: &HStmt,
    mutable: &[bool],
    domain: impl FnOnce(LocalId) -> Option<Interval>,
) -> Option<(PairDistance, Interval)> {
    let p = symbolic::pair_distance(s, mutable)?;
    let b = domain(p.array)?;
    (b.hi >= b.lo && i128::from(b.hi) - i128::from(b.lo) < 4096).then_some((p, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partitions_regions_in_source_order() {
        let src = "fn main() {\n    n = 20\n    mut a: [int] = []\n    mut b: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n        b.push(i % 5)\n    }\n    mut total = 0\n    for j in 0..n {\n        total += a[j] * b[j]\n    }\n    print(total)\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("plan.fc", src.to_owned());
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        let plan = regions(f);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0], Region { start: 0, len: 1, action: Action::Original });
        assert_eq!((plan[1].start, plan[1].len), (1, 5));
        assert!(matches!(plan[1].action, Action::PeriodicDot(_)));
        assert_eq!(plan[2], Region { start: 6, len: 1, action: Action::Original });
        assert_eq!(plan.iter().map(|r| r.len).sum::<usize>(), f.body.stmts.len());
    }
}

pub struct PipelineStage<'a> {
    pub op: Each,
    pub lambda: &'a HLambda,
    pub input: Interval,
}

pub struct PipelineReduce<'a> {
    pub source: &'a HExpr,
    pub stages: Vec<PipelineStage<'a>>,
    pub output: Interval,
}

fn scalar(e: &HExpr, param: LocalId) -> bool {
    e.ty == Ty::Int && match e.kind {
        HExprKind::Int(_) => true,
        HExprKind::Local(id) => id == param,
        _ => false,
    }
}

fn total_predicate(e: &HExpr, param: LocalId) -> bool {
    if e.ty != Ty::Bool { return false; }
    match &e.kind {
        HExprKind::Bool(_) => true,
        HExprKind::Cmp(_, a, b) => scalar(a, param) && scalar(b, param),
        HExprKind::And(a, b) | HExprKind::Or(a, b) =>
            total_predicate(a, param) && total_predicate(b, param),
        HExprKind::Not(x) => total_predicate(x, param),
        _ => false,
    }
}

const FULL: Interval = Interval { lo: i64::MIN, hi: i64::MAX };

fn refine(e: &HExpr, param: LocalId, mut bound: Interval) -> Option<Interval> {
    if let HExprKind::And(a, b) = &e.kind {
        return refine(b, param, refine(a, param, bound)?);
    }
    if let HExprKind::Cmp(op, a, b) = &e.kind {
        let (op, k) = match (&a.kind, &b.kind) {
            (HExprKind::Local(id), HExprKind::Int(k)) if *id == param => (*op, *k),
            (HExprKind::Int(k), HExprKind::Local(id)) if *id == param => {
                let reversed = match op {
                    Cmp::Lt => Cmp::Gt, Cmp::Le => Cmp::Ge,
                    Cmp::Gt => Cmp::Lt, Cmp::Ge => Cmp::Le,
                    Cmp::Eq => Cmp::Eq, Cmp::Ne => Cmp::Ne,
                };
                (reversed, *k)
            }
            _ => return Some(bound),
        };
        match op {
            Cmp::Lt => bound.hi = bound.hi.min(k.checked_sub(1)?),
            Cmp::Le => bound.hi = bound.hi.min(k),
            Cmp::Gt => bound.lo = bound.lo.max(k.checked_add(1)?),
            Cmp::Ge => bound.lo = bound.lo.max(k),
            Cmp::Eq => {
                bound.lo = bound.lo.max(k);
                bound.hi = bound.hi.min(k);
            }
            Cmp::Ne => {}
        }
    }
    (bound.lo <= bound.hi).then_some(bound)
}

fn map_bound(e: &HExpr, param: LocalId, bound: Interval) -> Option<Interval> {
    if e.ty != Ty::Int { return None; }
    match &e.kind {
        HExprKind::Int(k) => Some(Interval { lo: *k, hi: *k }),
        HExprKind::Local(id) if *id == param => Some(bound),
        HExprKind::BitNot(x) => {
            let b = map_bound(x, param, bound)?;
            Some(Interval { lo: !b.hi, hi: !b.lo })
        }
        HExprKind::Arith(Arith::BitAnd | Arith::BitOr | Arith::BitXor, a, b) => {
            map_bound(a, param, bound)?;
            map_bound(b, param, bound)?;
            Some(FULL)
        }
        HExprKind::Arith(op @ (Arith::IntAdd | Arith::IntSub | Arith::IntMul), a, b) =>
            map_bound(a, param, bound)?.arithmetic(*op, map_bound(b, param, bound)?),
        HExprKind::Arith(Arith::IntMod, a, b) => {
            let lhs = map_bound(a, param, bound)?;
            if b.ty != Ty::Int || !matches!(b.kind, HExprKind::Int(k) if k > 0) { return None; }
            lhs.arithmetic(Arith::IntMod, map_bound(b, param, bound)?)
        }
        _ => None,
    }
}

/// Find an exact i64-to-i32 transition before the first map. Every
/// integer subexpression after the transition must fit, not just results.
fn fits(b: Interval) -> bool {
    b.lo >= i64::from(i32::MIN) && b.hi <= i64::from(i32::MAX)
}
fn narrow_expr(e: &HExpr, p: LocalId, b: Interval) -> bool {
    if e.ty == Ty::Int && !map_bound(e, p, b).is_some_and(fits) {
        return false;
    }
    match &e.kind {
        HExprKind::Int(_) | HExprKind::Bool(_) => true,
        HExprKind::Local(id) => *id == p,
        HExprKind::Not(x) | HExprKind::BitNot(x) => narrow_expr(x, p, b),
        HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul, a, c)
        | HExprKind::Cmp(_, a, c) | HExprKind::And(a, c) | HExprKind::Or(a, c) =>
            narrow_expr(a, p, b) && narrow_expr(c, p, b),
        _ => false,
    }
}

pub fn narrow_vector_start(plan: &PipelineReduce<'_>) -> Option<usize> {
    let start = plan.stages.iter().position(|s| s.op == Each::Map)?;
    if start == 0 || !fits(plan.output) { return None; }
    plan.stages[start..].iter().all(|s| fits(s.input)
        && narrow_expr(&s.lambda.body, s.lambda.params[0], s.input)).then_some(start)
}

/// Direct narrow loads: prove every physical lane, even rejected ones,
/// can execute every stage at signed i32 width.
pub fn direct_narrow_vector(plan: &PipelineReduce<'_>, storage: crate::analysis::IntStorage) -> bool {
    use crate::analysis::IntStorage::*;
    let (lo, hi) = match storage {
        U8 => (0, 255), I8 => (-128, 127),
        U16 => (0, 65535), I16 => (-32768, 32767),
        _ => return false,
    };
    let mut physical = Interval { lo, hi };
    for stage in &plan.stages {
        let p = stage.lambda.params[0];
        let body = &stage.lambda.body;
        if !narrow_expr(body, p, physical) { return false; }
        match stage.op {
            Each::Filter => {}
            Each::Map => {
                let Some(out) = map_bound(body, p, physical) else { return false; };
                physical = out;
            }
            _ => return false,
        }
    }
    true
}

/// Whether each vector stage must replace inactive lanes. Physical array
/// inputs are arbitrary i64 values. Filters do not narrow physical lanes.
pub fn vector_replacements(plan: &PipelineReduce<'_>) -> Vec<bool> {
    let mut physical = FULL;
    plan.stages.iter().map(|stage| {
        let p = stage.lambda.params[0];
        let body = &stage.lambda.body;
        match stage.op {
            Each::Filter => false, // total_predicate already proved
            Each::Map => {
                if let Some(out) = map_bound(body, p, physical) {
                    physical = out;
                    false
                } else {
                    physical = map_bound(body, p, stage.input)
                        .expect("active stage already proved");
                    true
                }
            }
            _ => unreachable!("only map/filter stages are planned"),
        }
    }).collect()
}

/// An exclusive, nonescaping range producer. Only total integer expressions
/// may move before the consumer's checked accumulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualRange {
    pub induction: Interval,
    pub source: Interval,
    pub max_count: Option<i64>,
    pub polynomial: Option<Polynomial>,
}

fn virtual_range(f: &HFn, at: usize) -> Option<VirtualRange> {
    let [decl, producer, consumer] = f.body.stmts.get(at..at.checked_add(3)?)? else { return None; };
    let HStmtKind::Let { local, value } = &decl.kind else { return None; };
    if !matches!(&value.ty, Ty::Array(t) if **t == Ty::Int)
        || !matches!(&value.kind, HExprKind::Array(xs) if xs.is_empty())
        || !f.locals.get(*local)?.mutable { return None; }
    let HStmtKind::ForRange { var: Some(i), start, end, inclusive: false, body } = &producer.kind else { return None; };
    if !matches!(start.kind, HExprKind::Int(0)) || end.ty != Ty::Int
        || f.locals.get(*i)?.mutable { return None; }
    let hi = match end.kind {
        HExprKind::Int(n) => n.saturating_sub(1).max(0),
        HExprKind::Local(id) if !f.locals.get(id)?.mutable => i64::MAX - 1,
        _ => return None,
    };
    let [push] = body.stmts.as_slice() else { return None; };
    let HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) = &push.kind else { return None; };
    if p.local != *local || !p.path.is_empty() { return None; }
    let arg = match &consumer.kind {
        HStmtKind::Expr(HExpr { kind: HExprKind::Builtin(Builtin::Print(_), args), .. }) => {
            let [arg] = args.as_slice() else { return None; };
            arg
        }
        HStmtKind::Return(Some(arg)) if f.ret == Ty::Int => arg,
        _ => return None,
    };
    let HExprKind::Each { op: Each::Reduce, arr, init: Some(init), lambda } = &arg.kind else { return None; };
    let prove = |hi| {
        let induction = Interval { lo: 0, hi };
        let source = map_bound(x, *i, induction)?;
        let plan = pipeline_reduce_from(arr, init, lambda, source)?;
        if !matches!(plan.source.kind, HExprKind::Local(id) if id == *local) || plan.stages.len() > 16 { return None; }
        Some(VirtualRange { induction, source, max_count: None, polynomial: None })
    };
    let mut proof = if let Some(p) = prove(hi) {
        p
    } else {
        if !matches!(end.kind, HExprKind::Local(_)) { return None; }
        // A successful proof is sound on its own; searching for a larger
        // interval is only a profitability heuristic. Never assume that
        // failed proofs establish actual overflow.
        let mut best = prove(0)?;
        let mut lo = 0;
        let mut upper = hi;
        while lo < upper {
            let mid = lo + (upper - lo) / 2 + 1;
            if let Some(p) = prove(mid) {
                lo = mid;
                best = p;
            } else {
                upper = mid - 1;
            }
        }
        best.max_count = Some(lo + 1);
        best
    };
    if f.body.stmts.iter().enumerate().any(|(pos, stmt)|
        !(at..at+3).contains(&pos) && crate::effects::summarize(stmt).references(*local)) {
        return None;
    }
    // Literal lengths need no runtime guard. A dynamic full-domain
    // proof covers every representable exclusive range.
    if proof.induction.hi == i64::MAX - 1 { proof.max_count = None; }
    let plan = pipeline_reduce_from(arr, init, lambda, proof.source)?;
    let HExprKind::Int(seed) = init.kind else { return None; };
    proof.polynomial = crate::polynomial::summarize(x, *i, &plan, seed, proof.induction.hi + 1);
    Some(proof)
}

/// Extract a chain of total producers in source order. The reduction
/// still uses checked addition; no reassociation or speculative arithmetic.
pub fn pipeline_reduce<'a>(arr: &'a HExpr, init: &HExpr, reduce: &HLambda) -> Option<PipelineReduce<'a>> {
    pipeline_reduce_from(arr, init, reduce, FULL)
}

/// Same pipeline proof with an independently established source interval.
pub fn pipeline_reduce_from<'a>(arr: &'a HExpr, init: &HExpr, reduce: &HLambda, source_bound: Interval) -> Option<PipelineReduce<'a>> {
    if init.ty != Ty::Int || !matches!(init.kind, HExprKind::Int(_))
        || reduce.body.ty != Ty::Int { return None; }
    let [acc, x] = reduce.params.as_slice() else { return None };
    let HExprKind::Arith(Arith::IntAdd, a, b) = &reduce.body.kind else { return None };
    if !matches!(a.kind, HExprKind::Local(id) if id == *acc)
        || !matches!(b.kind, HExprKind::Local(id) if id == *x) { return None; }
    let mut source = arr;
    let mut stages = Vec::new();
    while let HExprKind::Each { op, arr: inner, init: None, lambda } = &source.kind {
        if !matches!(&source.ty, Ty::Array(t) if **t == Ty::Int)
            || !matches!(&inner.ty, Ty::Array(t) if **t == Ty::Int) { return None; }
        if lambda.params.len() != 1 || !matches!(op, Each::Filter | Each::Map) { return None; }
        stages.push(PipelineStage { op: *op, lambda, input: FULL });
        source = inner;
    }
    if stages.is_empty() || !matches!(source.kind, HExprKind::Local(_)) { return None; }
    stages.reverse();
    let mut bound = source_bound;
    for stage in &mut stages {
        stage.input = bound;
        let p = stage.lambda.params[0];
        let body = &stage.lambda.body;
        bound = match stage.op {
            Each::Filter if total_predicate(body, p) => refine(body, p, bound)?,
            Each::Map => map_bound(body, p, bound)?,
            _ => return None,
        };
    }
    Some(PipelineReduce { source, stages, output: bound })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accumulation {
    pub max_i32_count: Option<u64>,
    pub max_i64_count: u64,
}

/// A count bound for all prefixes, not just the final sum. Nonnegative
/// terms and seed allow reassociation only inside the proven width.
pub fn accumulation(seed: i64, output: Interval) -> Option<Accumulation> {
    if seed < 0 || output.lo < 0 || output.hi < output.lo { return None; }
    let limit = |max: i64| -> Option<u64> {
        if seed > max || output.hi > max { return None; }
        if output.hi == 0 { return Some(u64::MAX); }
        Some(((max - seed) / output.hi) as u64)
    };
    Some(Accumulation {
        max_i32_count: limit(i64::from(i32::MAX)),
        max_i64_count: limit(i64::MAX)?,
    })
}

#[cfg(test)]
mod accumulation_tests {
    use super::*;

    #[test]
    fn prefix_count_boundaries() {
        assert_eq!(accumulation(0, Interval { lo: 0, hi: 149 }), Some(Accumulation {
            max_i32_count: Some(2147483647 / 149),
            max_i64_count: 9223372036854775807 / 149,
        }));
        assert_eq!(accumulation(i64::from(i32::MAX), Interval { lo: 0, hi: 1 }).unwrap().max_i32_count, Some(0));
        assert_eq!(accumulation(i64::MAX, Interval { lo: 0, hi: 0 }).unwrap().max_i64_count, u64::MAX);
        assert_eq!(accumulation(0, Interval { lo: 0, hi: i64::MAX }).unwrap().max_i32_count, None);
        assert_eq!(accumulation(0, Interval { lo: 0, hi: i64::MAX }).unwrap().max_i64_count, 1);
        assert!(accumulation(-1, Interval { lo: 0, hi: 1 }).is_none());
        assert!(accumulation(0, Interval { lo: -1, hi: 1 }).is_none());
        assert!(accumulation(0, Interval { lo: 2, hi: 1 }).is_none());
    }
}

#[cfg(test)]
mod narrow_vector_tests {
    use super::*;

    fn transition(chain: &str) -> Option<usize> {
        let src = format!("fn calc(a: [int]) -> int {{\n    return a{chain}.reduce(0, (acc, x) => acc + x)\n}}\nfn main() {{\n    print(calc([1, 2]))\n}}\n");
        let (ast, errors) = fastc_syntax::parse(&src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("narrow.fc", src);
        let prog = crate::check(&ast, &file).unwrap();
        let f = prog.fns.iter().find(|f| f.name == "calc").unwrap();
        let HStmtKind::Return(Some(arg)) = &f.body.stmts[0].kind else { panic!("return expected"); };
        let HExprKind::Each { arr, init: Some(init), lambda, .. } = &arg.kind else { panic!("reduce expected"); };
        let plan = pipeline_reduce(arr, init, lambda).expect("valid i64 pipeline");
        narrow_vector_start(&plan)
    }

    #[test]
    fn narrow_requires_every_integer_intermediate_to_fit() {
        assert_eq!(transition(".filter(it >= 0 and it < 100).map(it * 2 + 5).filter(it < 150).map(it * 3)"), Some(1));
        assert_eq!(transition(".filter(it >= 0 and it < 100).map(it + 2147483647 - 2147483647)"), None);
        assert_eq!(transition(".filter(it >= 0 and it < 100).map(it * 2).filter(it < 4294967296)"), None);
        assert_eq!(transition(".filter(it >= 0 and it < 100).map(it - 50).filter(it < 0).map(it + 50)"), Some(1));
        assert_eq!(transition(".filter(it >= 0).filter(it < 100).map(it * 2)"), Some(2));
    }
}
