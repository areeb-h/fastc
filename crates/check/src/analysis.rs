//! Backend-independent conservative integer range analysis.
use crate::hir::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub fn wide(lo: i128, hi: i128) -> Option<Self> {
        Some(Self { lo: i64::try_from(lo).ok()?, hi: i64::try_from(hi).ok()? })
    }

    pub fn arithmetic(self, op: Arith, rhs: Self) -> Option<Self> {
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


/// Whole-function invariant for local integer arrays initialized by a
/// literal and subsequently only appended to or popped. No flow-sensitive
/// facts are used: every possible inserted value must satisfy the bound.
pub fn collection_invariants(f: &HFn, local_mut: &[bool]) -> std::collections::HashMap<LocalId, Interval> {
    use crate::visit::by_ref::{walk_block, Node};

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
            if local_mut[*local] && matches!(&value.ty, Ty::Array(t) if **t == Ty::Int) {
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
    candidates
}

