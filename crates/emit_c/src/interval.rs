//! Conservative integer interval transfer functions. Unknown means no proof.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Interval {
    lo: i64,
    hi: i64,
}

impl Interval {
    fn wide(lo: i128, hi: i128) -> Option<Self> {
        Some(Self { lo: i64::try_from(lo).ok()?, hi: i64::try_from(hi).ok()? })
    }

    fn arithmetic(self, op: Arith, rhs: Self) -> Option<Self> {
        let (a, b, c, d) = (i128::from(self.lo), i128::from(self.hi), i128::from(rhs.lo), i128::from(rhs.hi));
        match op {
            Arith::IntAdd => Self::wide(a + c, b + d),
            Arith::IntSub => Self::wide(a - d, b - c),
            Arith::IntMul => {
                let products = [a * c, a * d, b * c, b * d];
                Self::wide(*products.iter().min()?, *products.iter().max()?)
            }
            Arith::IntMod if rhs.lo == rhs.hi && rhs.lo > 0 => Self::wide(0, d - 1),
            _ => None,
        }
    }
}

impl Gen<'_> {
    /// Bounds of a range's immutable induction variable, scoped to its body.
    pub(crate) fn range_bound(&self, start: &HExpr, end: &HExpr, inclusive: bool) -> Option<Interval> {
        let lo = self.int_bound(start)?.lo;
        let hi = self.int_bound(end)?.hi.checked_sub(i64::from(!inclusive))?;
        (lo <= hi).then_some(Interval { lo, hi })
    }

    /// Refine immutable locals on a comparison edge. Restore after the edge.
    pub(crate) fn refine_int(&mut self, cond: &HExpr, truth: bool) -> Option<(LocalId, Option<Interval>)> {
        let HExprKind::Cmp(op, a, b) = &cond.kind else { return None };
        let (HExprKind::Local(id), HExprKind::Int(k)) = (&a.kind, &b.kind) else { return None };
        if a.ty != Ty::Int || self.local_mut[*id] {
            return None;
        }
        let old = self.int_bounds.get(id).copied();
        let mut bound = old.unwrap_or(Interval { lo: i64::MIN, hi: i64::MAX });
        match (op, truth) {
            (Cmp::Lt, true) | (Cmp::Ge, false) => bound.hi = bound.hi.min(k.checked_sub(1)?),
            (Cmp::Le, true) | (Cmp::Gt, false) => bound.hi = bound.hi.min(*k),
            (Cmp::Ge, true) | (Cmp::Lt, false) => bound.lo = bound.lo.max(*k),
            (Cmp::Gt, true) | (Cmp::Le, false) => bound.lo = bound.lo.max(k.checked_add(1)?),
            _ => return None,
        }
        if bound.lo > bound.hi {
            return None;
        }
        self.int_bounds.insert(*id, bound);
        Some((*id, old))
    }

    pub(crate) fn restore_int(&mut self, previous: Option<(LocalId, Option<Interval>)>) {
        if let Some((id, old)) = previous {
            if let Some(bound) = old {
                self.int_bounds.insert(id, bound);
            } else {
                self.int_bounds.remove(&id);
            }
        }
    }

    /// Whole-function invariant for local integer arrays initialized by a
    /// literal and subsequently only appended to or popped. No flow-sensitive
    /// facts are used: every possible inserted value must satisfy the bound.
    pub(crate) fn collection_invariants(&mut self, f: &HFn) {
        use fastc_check::visit::by_ref::{walk_block, Node};

        fn inserted(e: &HExpr) -> Option<Interval> {
            if e.ty != Ty::Int {
                return None;
            }
            match &e.kind {
                HExprKind::Int(v) => Some(Interval { lo: *v, hi: *v }),
                HExprKind::Arith(Arith::IntMod, _, b) => match b.kind {
                    HExprKind::Int(k) if k > 0 => Some(Interval { lo: 0, hi: k - 1 }),
                    _ => None,
                },
                _ => None,
            }
        }

        let mut candidates = std::collections::HashMap::<LocalId, Interval>::new();
        for s in &f.body.stmts {
            if let HStmtKind::Let { local, value } = &s.kind {
                if self.local_mut[*local] && matches!(&value.ty, Ty::Array(t) if **t == Ty::Int) {
                    if let HExprKind::Array(items) = &value.kind {
                        // An empty array satisfies [0, 0] vacuously.
                        let mut b = Interval { lo: 0, hi: 0 };
                        if items.iter().all(|x| {
                            if let Some(v) = inserted(x) {
                                b.lo = b.lo.min(v.lo);
                                b.hi = b.hi.max(v.hi);
                                true
                            } else {
                                false
                            }
                        }) {
                            candidates.insert(*local, b);
                        }
                    }
                }
            }
        }
        walk_block(&f.body, &mut |n| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => {
                candidates.remove(local);
            }
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => {
                candidates.remove(&place.local);
            }
            Node::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) => {
                if let Some(v) = inserted(x).filter(|_| p.path.is_empty()) {
                    if let Some(b) = candidates.get_mut(&p.local) {
                        b.lo = b.lo.min(v.lo);
                        b.hi = b.hi.max(v.hi);
                    }
                } else {
                    candidates.remove(&p.local);
                }
            }
            Node::Expr(HExpr { kind: HExprKind::Remove(p, _), .. }) => {
                candidates.remove(&p.local);
            }
            // Until interprocedural and inline binding effects are modeled,
            // decline this proof for functions containing these constructs.
            Node::Expr(HExpr { kind: HExprKind::Inline { .. } | HExprKind::Call(..) | HExprKind::CallParam(..) | HExprKind::Each { .. }, .. }) => {
                candidates.clear();
            }
            _ => {}
        });
        self.array_bounds.extend(candidates);
    }

    /// Bounds of integer elements in a literal or proven array value.
    pub(crate) fn array_bound(&self, e: &HExpr) -> Option<Interval> {
        if !matches!(&e.ty, Ty::Array(t) if **t == Ty::Int) {
            return None;
        }
        match &e.kind {
            HExprKind::Local(id) => self.array_bounds.get(id).copied(),
            HExprKind::Array(items) => {
                let mut bounds = items.iter().map(|item| self.int_bound(item));
                let mut out = bounds.next()??;
                for bound in bounds {
                    let bound = bound?;
                    out.lo = out.lo.min(bound.lo);
                    out.hi = out.hi.max(bound.hi);
                }
                Some(out)
            }
            _ => None,
        }
    }

    /// Native absolute value is defined only when MIN is excluded.
    pub(crate) fn abs_is_safe(&self, e: &HExpr) -> bool {
        self.int_bound(e).is_some_and(|b| b.lo > i64::MIN)
    }

    pub(crate) fn nonnegative_upper(&self, e: &HExpr) -> Option<i64> {
        let b = self.int_bound(e)?;
        (b.lo >= 0).then_some(b.hi)
    }

    pub(crate) fn int_bound(&self, e: &HExpr) -> Option<Interval> {
        if e.ty != Ty::Int {
            return None;
        }
        match &e.kind {
            HExprKind::Int(v) => Some(Interval { lo: *v, hi: *v }),
            HExprKind::Local(id) => self.int_bounds.get(id).copied(),
            HExprKind::Index { arr, .. } => self.array_bound(arr),
            HExprKind::Builtin(Builtin::IntAbs, args) => {
                let x = self.int_bound(args.first()?)?;
                let a = i128::from(x.lo).abs();
                let b = i128::from(x.hi).abs();
                let lo = if x.lo <= 0 && x.hi >= 0 { 0 } else { a.min(b) };
                Interval::wide(lo, a.max(b))
            }
            HExprKind::IntNeg(x) => {
                let x = self.int_bound(x)?;
                Interval::wide(-i128::from(x.hi), -i128::from(x.lo))
            }
            HExprKind::Arith(op, a, b) => self.int_bound(a)?.arithmetic(*op, self.int_bound(b)?),
            HExprKind::IfElse(_, a, b) => {
                let (a, b) = (self.int_bound(a)?, self.int_bound(b)?);
                Some(Interval { lo: a.lo.min(b.lo), hi: a.hi.max(b.hi) })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widened_arithmetic() {
        let a = Interval { lo: -3, hi: 2 };
        let b = Interval { lo: -4, hi: 5 };
        assert_eq!(a.arithmetic(Arith::IntMul, b), Some(Interval { lo: -15, hi: 12 }));
        assert_eq!(a.arithmetic(Arith::IntSub, b), Some(Interval { lo: -8, hi: 6 }));
        let max = Interval { lo: i64::MAX, hi: i64::MAX };
        assert_eq!(max.arithmetic(Arith::IntAdd, max), None);
        let min = Interval { lo: i64::MIN, hi: i64::MIN };
        assert_eq!(min.arithmetic(Arith::IntMul, min), None);
        assert_eq!(min.arithmetic(Arith::IntSub, max), None);
        let modulus = Interval { lo: 1000, hi: 1000 };
        assert_eq!(a.arithmetic(Arith::IntMod, modulus), Some(Interval { lo: 0, hi: 999 }));
    }

    #[test]
    fn exhaustive_small_intervals() {
        for lo in -5i64..=5 {
            for hi in lo..=5 {
                for rl in -5i64..=5 {
                    for rh in rl..=5 {
                        let a = Interval { lo, hi };
                        let b = Interval { lo: rl, hi: rh };
                        for op in [Arith::IntAdd, Arith::IntSub, Arith::IntMul] {
                            let bound = a.arithmetic(op, b).unwrap();
                            for x in lo..=hi {
                                for y in rl..=rh {
                                    let v = match op {
                                        Arith::IntAdd => x + y,
                                        Arith::IntSub => x - y,
                                        Arith::IntMul => x * y,
                                        _ => unreachable!(),
                                    };
                                    assert!((bound.lo..=bound.hi).contains(&v));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn randomized_boundary_soundness() {
        let mut state = 0x9e3779b97f4a7c15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as i64
        };
        for i in 0..100_000 {
            let mut sample = || {
                let v = next();
                match i % 4 {
                    0 => v,
                    1 => v % 100_000,
                    2 => i64::MAX - (v & 1023),
                    _ => i64::MIN + (v & 1023),
                }
            };
            let (x, y, z, w) = (sample(), sample(), sample(), sample());
            let a = Interval { lo: x.min(y), hi: x.max(y) };
            let b = Interval { lo: z.min(w), hi: z.max(w) };
            for op in [Arith::IntAdd, Arith::IntSub, Arith::IntMul] {
                if let Some(bound) = a.arithmetic(op, b) {
                    for x in [a.lo, a.hi, ((i128::from(a.lo) + i128::from(a.hi)) / 2) as i64] {
                        for y in [b.lo, b.hi, ((i128::from(b.lo) + i128::from(b.hi)) / 2) as i64] {
                            let actual = match op {
                                Arith::IntAdd => x.checked_add(y),
                                Arith::IntSub => x.checked_sub(y),
                                Arith::IntMul => x.checked_mul(y),
                                _ => unreachable!(),
                            };
                            assert!((bound.lo..=bound.hi).contains(&actual.expect("unsound overflow proof")));
                        }
                    }
                }
            }
            let m = (w & i64::MAX).max(1);
            let bound = a.arithmetic(Arith::IntMod, Interval { lo: m, hi: m }).unwrap();
            assert!((bound.lo..=bound.hi).contains(&x.rem_euclid(m)));
            assert!((bound.lo..=bound.hi).contains(&y.rem_euclid(m)));
        }
    }
}
