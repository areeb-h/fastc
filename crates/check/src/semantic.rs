//! Backend-independent guarded actions over typed HIR.
//! Plans retain the original statements; they do not execute or rewrite HIR.
use crate::analysis::Interval;
use crate::hir::*;
use crate::symbolic::{self, PairDistance, PeriodicDot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Original,
    PeriodicDot(PeriodicDot),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
            None => (1, Action::Original),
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
}

pub struct PipelineReduce<'a> {
    pub source: &'a HExpr,
    pub stages: Vec<PipelineStage<'a>>,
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

fn total_map(e: &HExpr, param: LocalId) -> bool {
    if e.ty != Ty::Int { return false; }
    match &e.kind {
        HExprKind::BitNot(x) => total_map(x, param),
        HExprKind::Arith(Arith::BitAnd | Arith::BitOr | Arith::BitXor, a, b) =>
            total_map(a, param) && total_map(b, param),
        HExprKind::Arith(Arith::IntMod, a, b) =>
            total_map(a, param) && b.ty == Ty::Int && matches!(b.kind, HExprKind::Int(k) if k > 0),
        _ => scalar(e, param),
    }
}

/// Extract a chain of total producers in source order. The reduction
/// still uses checked addition; no reassociation or speculative arithmetic.
pub fn pipeline_reduce<'a>(arr: &'a HExpr, init: &HExpr, reduce: &HLambda) -> Option<PipelineReduce<'a>> {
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
        let [p] = lambda.params.as_slice() else { return None };
        let total = match op {
            Each::Filter => total_predicate(&lambda.body, *p),
            Each::Map => total_map(&lambda.body, *p),
            _ => false,
        };
        if !total { return None; }
        stages.push(PipelineStage { op: *op, lambda });
        source = inner;
    }
    if stages.is_empty() || !matches!(source.kind, HExprKind::Local(_)) { return None; }
    stages.reverse();
    Some(PipelineReduce { source, stages })
}
