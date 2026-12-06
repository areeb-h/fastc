//! Checks hoisted out of loops: bounds checks and copy-on-write.
//!
//! In `for i in a..b`, the index `xs[i]` is in bounds on every iteration if
//! `a >= 0` and `b <= xs.count()`, provided nothing in the loop changes the
//! length of `xs`. The same holds for an index that doesn't change during
//! the loop (an immutable int declared before it) once it is checked. Such
//! a loop is emitted twice, once without those checks, and one test before
//! it picks which copy runs: the program behaves exactly as with the checks.
//!
//! Only the innermost loop that qualifies is copied, so the C grows at
//! most twofold. A loop that calls functions isn't copied: next to a call a
//! bounds check costs little, and two copies of the call cost the C
//! compiler's inlining (measured: 30% slower on bench/errors).

use super::*;
use fastc_check::visit::by_ref::{walk_block, walk_expr, Node};

/// An index the copy without checks can trust: `(array, index)` locals.
pub(crate) type Trusted = (LocalId, LocalId);

impl Gen<'_> {
    /// The indexes a `for` loop over `var` can trust once a guard passes,
    /// or nothing if the loop shouldn't be copied.
    pub(crate) fn trusted(&self, var: LocalId, body: &HBlock) -> Vec<Trusted> {
        let found = self.trusted_here(var, body);
        if found.is_empty() {
            return found;
        }
        // Leave it to an inner loop that qualifies.
        let mut inner = false;
        walk_block(body, &mut |n| {
            if let Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(v), body, .. }, .. }) = n {
                inner |= !self.trusted_here(*v, body).is_empty();
            }
        });
        if inner {
            Vec::new()
        } else {
            found
        }
    }

    fn trusted_here(&self, var: LocalId, body: &HBlock) -> Vec<Trusted> {
        let mut found: Vec<Trusted> = Vec::new();
        let mut changed: Vec<LocalId> = Vec::new();
        let mut calls = false;
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, from_end: false }, .. }) => {
                if let (HExprKind::Local(a), HExprKind::Local(x)) = (&arr.kind, &index.kind) {
                    // Locals are numbered in order of declaration, so ones
                    // below the loop variable exist before the loop starts.
                    let steady = *x == var || (*x < var && !self.local_mut[*x] && self.local_tys[*x] == Ty::Int);
                    if *a < var && steady && !found.contains(&(*a, *x)) {
                        found.push((*a, *x));
                    }
                }
            }
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Pop(p), .. }) if p.path.is_empty() => changed.push(p.local),
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => changed.push(*local),
            Node::Expr(HExpr { kind: HExprKind::Call(..), .. }) => calls = true,
            _ => {}
        });
        if calls {
            return Vec::new();
        }
        found.retain(|(a, _)| !changed.contains(a));
        found
    }

    /// The C test that makes every trusted index in bounds, for a loop
    /// from `ts` to `te`.
    pub(crate) fn guard(&self, trusted: &[Trusted], var: LocalId, ts: &str, te: &str, inclusive: bool) -> String {
        let mut conds = vec![format!("{ts} >= 0")];
        for &(a, x) in trusted {
            let len = format!("(int64_t){}->len", self.names[a]);
            if x == var {
                conds.push(format!("{te} {} {len}", if inclusive { "<" } else { "<=" }));
            } else {
                let xn = &self.names[x];
                conds.push(format!("{xn} >= 0 && {xn} < {len}"));
            }
        }
        conds.dedup();
        conds.join(" && ")
    }
}

impl Gen<'_> {
    /// Arrays a loop writes to that nothing in it can share: it only reads
    /// them by index, writes through them, and lends them to builtins. One
    /// copy-on-write check before the loop then covers every write in it.
    /// `head` is what the loop evaluates besides its body (a condition, a
    /// range, the array it walks).
    pub(crate) fn kept_unique(&self, head: &[&HExpr], body: &HBlock) -> Vec<LocalId> {
        let mut written: Vec<LocalId> = Vec::new();
        let mut uses: Vec<LocalId> = Vec::new();
        let mut lent: Vec<LocalId> = Vec::new();
        let mut visit = |n: Node| match n {
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => written.push(place.local),
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Pop(p), .. }) => written.push(p.local),
            // Assigning a whole new array may share it with another.
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => uses.push(*local),
            Node::Expr(HExpr { kind: HExprKind::Local(x), .. }) => uses.push(*x),
            Node::Expr(HExpr { kind: HExprKind::Index { arr, .. }, .. }) => {
                if let HExprKind::Local(x) = arr.kind {
                    lent.push(x);
                }
            }
            Node::Expr(HExpr { kind: HExprKind::Builtin(_, args), .. }) => lent.extend(args.iter().filter_map(|a| match a.kind {
                HExprKind::Local(x) => Some(x),
                _ => None,
            })),
            _ => {}
        };
        for e in head {
            walk_expr(e, &mut visit);
        }
        walk_block(body, &mut visit);
        let count = |xs: &[LocalId], a: LocalId| xs.iter().filter(|&&x| x == a).count();
        let mut out: Vec<LocalId> = written
            .iter()
            .copied()
            .filter(|&a| matches!(self.local_tys[a], Ty::Array(_)) && !self.unique.contains(&a) && count(&uses, a) == count(&lent, a))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}
