//! Range facts: immutable int locals known to be >= 0, so `x - c` needs
//! no overflow check.

use super::*;

impl Gen<'_> {
    pub(crate) fn is_nonneg(&self, e: &HExpr) -> bool {
        match e.kind {
            HExprKind::Int(v) => v >= 0,
            HExprKind::Local(id) => self.nonneg.contains(&id),
            _ => false,
        }
    }

    pub(crate) fn assume(&mut self, facts: Vec<LocalId>) -> usize {
        let mark = self.nonneg.len();
        self.nonneg.extend(facts);
        mark
    }

    /// Locals known non-negative when `cond` is true, and when it's false.
    /// Only immutable int locals compared with a literal qualify.
    pub(crate) fn facts(&self, cond: &HExpr) -> (Vec<LocalId>, Vec<LocalId>) {
        let HExprKind::Cmp(op, l, r) = &cond.kind else { return (vec![], vec![]) };
        let (HExprKind::Local(x), HExprKind::Int(k)) = (&l.kind, &r.kind) else { return (vec![], vec![]) };
        if l.ty != Ty::Int || self.local_mut[*x] {
            return (vec![], vec![]);
        }
        let (k, x) = (*k, *x);
        match op {
            Cmp::Lt if k >= 0 => (vec![], vec![x]),  // else: x >= k >= 0
            Cmp::Le if k >= -1 => (vec![], vec![x]), // else: x > k >= -1
            Cmp::Ge if k >= 0 => (vec![x], vec![]),
            Cmp::Gt if k >= -1 => (vec![x], vec![]),
            _ => (vec![], vec![]),
        }
    }
}
