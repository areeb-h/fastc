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
