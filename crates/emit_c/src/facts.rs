//! Range facts that drop checks which can't fail: immutable int locals
//! known to be >= 0, so `x - c` needs no overflow check, and bounds on
//! float values, so comparing them needs no NaN check (ADR 0012).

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

    /// An upper bound on `|e|` that holds whenever `e` is evaluated, or
    /// none. Rounding is monotonic, so the value never exceeds the bound
    /// computed in floats; a finite bound means only finite arithmetic
    /// ran, so `e` isn't NaN.
    pub(crate) fn float_bound(&self, e: &HExpr) -> Option<f64> {
        let b = match &e.kind {
            HExprKind::Float(v) => v.abs(),
            HExprKind::Builtin(Builtin::IntToFloat, _) => 18446744073709551616.0,
            HExprKind::FloatNeg(x) => self.float_bound(x)?,
            HExprKind::Local(id) => *self.float_bounds.get(id)?,
            HExprKind::Arith(op, a, b) => match op {
                Arith::FloatAdd | Arith::FloatSub => self.float_bound(a)? + self.float_bound(b)?,
                Arith::FloatMul => self.float_bound(a)? * self.float_bound(b)?,
                Arith::FloatDiv => match b.kind {
                    HExprKind::Float(c) if c != 0.0 => self.float_bound(a)? / c.abs(),
                    _ => return None,
                },
                _ => return None,
            },
            _ => return None,
        };
        b.is_finite().then_some(b)
    }
}
