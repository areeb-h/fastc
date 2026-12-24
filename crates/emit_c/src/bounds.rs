//! Checks hoisted out of loops: bounds checks, counters and copy-on-write.
//!
//! In `for i in a..b`, the index `xs[i]`, read or stored to, is in bounds
//! on every iteration if `a >= 0` and `b <= xs.count()`, provided nothing
//! in the loop changes the length of `xs`. The same holds for an index that doesn't change during
//! the loop (an immutable int declared before it) once it is checked. Such
//! a loop is emitted twice, once without those checks, and one test before
//! it picks which copy runs: the program behaves exactly as with the checks.
//!
//! A counter, an int declared before a loop with no inner loop and changed
//! in it only by `x += k` with literal `k > 0`, grows by at most the sum of
//! those `k`s per iteration. The same test checks that it can't overflow,
//! and the copy adds without checks (ADR 0012).
//!
//! Only the innermost loop that qualifies is copied, so the C grows at
//! most twofold. A loop that calls functions isn't copied: next to a call a
//! bounds check costs little, and two copies of the call cost the C
//! compiler's inlining (measured: 30% slower on bench/errors).

use super::*;
use fastc_check::visit::by_ref::{walk_block, walk_expr, Node};

/// An index the copy without checks can trust: `(array, index)` locals.
pub(crate) type Trusted = (LocalId, LocalId);

/// What the copy of a range loop without checks relies on.
#[derive(Default)]
pub(crate) struct Hoist {
    pub(crate) trusted: Vec<Trusted>,
    /// Counters, each with the most it grows per iteration.
    pub(crate) counters: Vec<(LocalId, i64)>,
    /// Affine indices (affine.rs, ADR 0118).
    pub(crate) affine: Vec<affine::Proven>,
    /// Masked indices (mask.rs, ADR 0124).
    pub(crate) masked: Vec<mask::Masked>,
    /// Arrays whose elements only grow by literals (incr.rs, ADR 0124).
    pub(crate) counts: Vec<incr::Counts>,
}

impl Hoist {
    pub(crate) fn is_empty(&self) -> bool {
        self.trusted.is_empty() && self.counters.is_empty() && self.affine.is_empty() && self.masked.is_empty() && self.counts.is_empty()
    }
}

impl Gen<'_> {
    /// What a range loop over `var` can rely on once a guard passes, or
    /// nothing if the loop shouldn't be copied.
    pub(crate) fn hoist(&self, var: Option<LocalId>, body: &HBlock) -> Hoist {
        if self.range_loops == FactUse::Off {
            return Hoist::default();
        }
        let mut calls = false;
        let mut inner_loop = false;
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Call(..) | HExprKind::ExternCall(..), .. }) => calls = true,
            Node::Stmt(HStmt { kind: HStmtKind::While { .. } | HStmtKind::ForRange { .. } | HStmtKind::ForArray { .. }, .. }) => inner_loop = true,
            _ => {}
        });
        if calls {
            return Hoist::default();
        }
        let (trusted, affine) = var.map(|v| self.trusted(v, body)).unwrap_or_default();
        let counters = if inner_loop { Vec::new() } else { counters(body, &self.local_tys, &self.local_mut, |value| self.counter_step(var, value)) };
        let (masked, counts) = match var {
            Some(v) if !inner_loop => {
                let changed = self.trusted_here(v, body).1;
                (self.masked_indices(v, body, &changed), self.element_counters(v, body, &changed))
            }
            _ => (Vec::new(), Vec::new()),
        };
        Hoist { trusted, counters, affine, masked, counts }
    }

    // Restrict nonliteral steps to facts available before the loop body.
    // In particular, never use facts left by emission of a previous loop copy.
    fn counter_step(&self, var: Option<LocalId>, value: &HExpr) -> Option<i64> {
        if let HExprKind::Int(k) = value.kind {
            return (k > 0).then_some(k);
        }
        let var = var?;
        let mut stable = true;
        walk_expr(value, &mut |n| {
            if let Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = n {
                // A lifetime-proven array may change values, but its
                // element interval holds across every possible mutation.
                stable &= *id <= var && (!self.local_mut[*id] || self.array_bounds.contains_key(id));
            }
        });
        if !stable {
            return None;
        }
        self.nonnegative_upper(value)
    }

    fn trusted(&self, var: LocalId, body: &HBlock) -> (Vec<Trusted>, Vec<affine::Proven>) {
        let (found, changed) = self.trusted_here(var, body);
        let affine = self.affine_indices(var, body, &found, &changed);
        if found.is_empty() && affine.is_empty() {
            return (found, affine);
        }
        // Leave it to an inner loop that qualifies.
        let mut inner = false;
        walk_block(body, &mut |n| {
            if let Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(v), body, .. }, .. }) = n {
                let (plain, changed) = self.trusted_here(*v, body);
                inner |= !plain.is_empty() || !self.affine_indices(*v, body, &plain, &changed).is_empty();
            }
        });
        if inner {
            (Vec::new(), Vec::new())
        } else {
            (found, affine)
        }
    }

    /// The plain trusted indices of a loop over `var`, and the locals the
    /// loop may resize or reassign.
    pub(crate) fn trusted_here(&self, var: LocalId, body: &HBlock) -> (Vec<Trusted>, Vec<LocalId>) {
        let mut found: Vec<Trusted> = Vec::new();
        let mut changed: Vec<LocalId> = Vec::new();
        // Locals are numbered in order of declaration, so ones below the
        // loop variable exist before the loop starts.
        let trust = |a: LocalId, x: LocalId, found: &mut Vec<Trusted>| {
            let steady = x == var || (x < var && !self.local_mut[x] && self.local_tys[x] == Ty::Int);
            if a < var && steady && !found.contains(&(a, x)) {
                found.push((a, x));
            }
        };
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, from_end: false }, .. }) => {
                if let (HExprKind::Local(a), HExprKind::Local(x)) = (&arr.kind, &index.kind) {
                    trust(*a, *x, &mut found);
                }
            }
            // A store `xs[i] = v` or `xs[i] += v` into an array: its first
            // step is checked like a read (place.rs skips the check).
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => match place.path.first() {
                Some(Step::Index { index: HExpr { kind: HExprKind::Local(x), .. }, from_end: false }) if matches!(self.local_tys[place.local], Ty::Array(_)) => {
                    trust(place.local, *x, &mut found)
                }
                None => changed.push(place.local),
                _ => {}
            },
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _) | HExprKind::WriteBytes { place: p, at: None, .. }, .. }) if p.path.is_empty() => changed.push(p.local),
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => changed.push(*local),
            _ => {}
        });
        found.retain(|(a, _)| !changed.contains(a));
        (found, changed)
    }

    /// The C test that makes every trusted index in bounds and keeps every
    /// counter from overflowing, for a loop over `var` from `ts` to `te`.
    pub(crate) fn guard(&mut self, h: &Hoist, var: Option<LocalId>, ts: &str, te: &str, inclusive: bool) -> String {
        let mut conds = Vec::new();
        // `FASTC_RANGE_LOOPS=all` (sabotage only) leaves both tests out.
        let tested = self.range_loops != FactUse::Unproven;
        if tested && !h.trusted.is_empty() {
            conds.push(format!("{ts} >= 0"));
        }
        for &(a, x) in h.trusted.iter().filter(|_| tested) {
            let sep = if matches!(self.local_tys[a], Ty::Block(_)) { "." } else { "->" };
            let len = format!("(int64_t){}{sep}len", self.read_local(a));
            if Some(x) == var {
                conds.push(format!("{te} {} {len}", if inclusive { "<" } else { "<=" }));
            } else {
                let xn = &self.names[x];
                conds.push(format!("{xn} >= 0 && {xn} < {len}"));
            }
        }
        for &(c, k) in h.counters.iter().filter(|_| tested) {
            conds.push(format!("fc_room({}, {k}, {ts}, {te}, {inclusive})", self.names[c]));
        }
        conds.dedup();
        conds.extend(self.affine_guard(&h.affine, ts, te, inclusive));
        conds.extend(self.mask_guard(&h.masked));
        if conds.is_empty() {
            // Only facts a sabotage value (`all`) leaves untested.
            return "1".into();
        }
        conds.join(" && ")
    }
}

/// The counters in a loop body without inner loops: mutable ints declared
/// before it whose only changes are `x += k` with literal `k > 0`, each
/// with the sum of its `k`s.
fn counters(body: &HBlock, tys: &[Ty], muts: &[bool], step: impl Fn(&HExpr) -> Option<i64>) -> Vec<(LocalId, i64)> {
    let mut adds: Vec<(LocalId, i64)> = Vec::new();
    let mut other: Vec<LocalId> = Vec::new();
    walk_block(body, &mut |n| match n {
        Node::Stmt(HStmt { kind: HStmtKind::Compound { local, op: Arith::IntAdd, value }, .. }) => match step(value) {
            Some(k) if k > 0 => adds.push((*local, k)),
            _ => other.push(*local),
        },
        Node::Stmt(HStmt { kind: HStmtKind::Compound { local, .. } | HStmtKind::Assign { local, .. } | HStmtKind::Let { local, .. }, .. }) => other.push(*local),
        Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => other.push(place.local),
        _ => {}
    });
    let mut out: Vec<(LocalId, i64)> = Vec::new();
    for (x, k) in adds {
        if tys[x] != Ty::Int || !muts[x] || other.contains(&x) {
            continue;
        }
        match out.iter_mut().find(|(c, _)| *c == x) {
            Some((_, sum)) => match sum.checked_add(k) {
                Some(s) => *sum = s,
                None => other.push(x),
            },
            None => out.push((x, k)),
        }
    }
    out.retain(|(x, _)| !other.contains(x));
    out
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
        // Declared inside the loop: it doesn't exist yet where the check
        // would go, and is new on each pass anyway.
        let mut declared: Vec<LocalId> = Vec::new();
        let mut visit = |n: Node| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Let { local, .. }, .. }) => declared.push(*local),
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => written.push(place.local),
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _) | HExprKind::Remove(p, _) | HExprKind::WriteBytes { place: p, .. }, .. }) => written.push(p.local),
            // Assigning a whole new array may share it with another.
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => uses.push(*local),
            Node::Expr(HExpr { kind: HExprKind::Local(x), .. }) => uses.push(*x),
            // Not a loan when another part of the expression may change a
            // variable: the array is then held (retained) across it, and a
            // write in that part must copy rather than change it in place.
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, .. }, .. }) => {
                if let HExprKind::Local(x) = arr.kind {
                    if !self.changes_state(index) {
                        lent.push(x);
                    }
                }
            }
            // A slice is no loan: it may share the array's elements (a
            // view, or the array itself for `xs[0..]`) for as long as it
            // is held, so a write must check for it.
            Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::ArraySlice | Builtin::ArraySliceFrom, _), .. }) => {}
            Node::Expr(HExpr { kind: HExprKind::Builtin(_, args), .. }) if !args.iter().any(|a| self.changes_state(a)) => {
                lent.extend(args.iter().filter_map(|a| match a.kind {
                    HExprKind::Local(x) => Some(x),
                    _ => None,
                }))
            }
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
            .filter(|&a| matches!(self.local_tys[a], Ty::Array(_)) && !self.unique.contains(&a) && !declared.contains(&a)
                && count(&uses, a) == count(&lent, a))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}
