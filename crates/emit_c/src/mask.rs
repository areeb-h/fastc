//! Indices masked into bounds (ADR 0124, `FASTC_BOUNDS_MASK`).
//!
//! `x & m` with `m >= 0` lies in `0..=m` whatever `x` is (two's
//! complement: the result's bits are a subset of `m`'s). A k-mer counter
//! keeps `code = ((code << 2) | v) & mask` and counts `counts[code] += 1`:
//! the index comes from the data, so neither ADR 0012 nor affine.rs trusts
//! it, but it can never leave `0..=mask`.
//!
//! In a range loop with no loop inside and no call (bounds.rs's rules), an
//! index `xs[c]` is trusted in the copy without checks when `xs` is an
//! array declared before the loop that the loop doesn't resize or assign,
//! and either
//! - `c` is an int declared before the loop (not a `mut` parameter) whose
//!   every change in the loop is `c = e & m` (or `m & e`), with `m` an
//!   invariant expression (literals and ints declared before the loop that
//!   the loop doesn't assign, under `+`, `-`, `*`); or
//! - the index is itself `e & m`.
//!
//! The guard also requires `0 <= m < xs.count()` (computed with checked
//! arithmetic; an overflow fails it) and, for a variable, `0 <= c <
//! xs.count()` on entry. Then `c` is in bounds on entry and after every
//! assignment, and nothing else changes it (no call can run in the loop),
//! so on every iteration. Debug builds check every such index with
//! `FC_PROVEN`; `all` drops the test, for the sabotage test only.

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

/// An index trusted because it is masked.
pub(crate) struct Masked {
    pub(crate) arr: LocalId,
    /// The index expression's address.
    pub(crate) index: usize,
    /// The mask.
    mask: HExpr,
    /// The variable holding the index, whose value on entry the guard checks.
    var: Option<LocalId>,
}

impl Gen<'_> {
    fn mask_invariant(&self, e: &HExpr, var: LocalId, assigned: &[LocalId], depth: u32) -> bool {
        if e.ty != Ty::Int || depth > 24 {
            return false;
        }
        match &e.kind {
            HExprKind::Int(_) => true,
            HExprKind::Local(id) => *id < var && self.local_tys[*id] == Ty::Int && !assigned.contains(id),
            HExprKind::Arith(Arith::IntAdd | Arith::IntSub | Arith::IntMul, a, b) => {
                self.mask_invariant(a, var, assigned, depth + 1) && self.mask_invariant(b, var, assigned, depth + 1)
            }
            _ => false,
        }
    }

    /// The mask of `e` if it is `x & m` with `m` invariant.
    fn mask_of<'b>(&self, e: &'b HExpr, var: LocalId, assigned: &[LocalId]) -> Option<&'b HExpr> {
        match &e.kind {
            HExprKind::Arith(Arith::BitAnd, a, b) if e.ty == Ty::Int => {
                [b, a].into_iter().map(|m| &**m).find(|m| self.mask_invariant(m, var, assigned, 0))
            }
            _ => None,
        }
    }

    /// The masked indices of the loop over `var` (see the module comment).
    /// `changed` are the arrays the loop may resize or reassign.
    pub(crate) fn masked_indices(&self, var: LocalId, body: &HBlock, changed: &[LocalId]) -> Vec<Masked> {
        if self.bounds_mask == FactUse::Off {
            return Vec::new();
        }
        let mut assigned: Vec<LocalId> = Vec::new();
        let mut sites: Vec<(LocalId, HExpr, usize)> = Vec::new();
        let mut opaque = false;
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::CallParam(..) | HExprKind::CallFn(..) | HExprKind::Call(..) | HExprKind::ExternCall(..)
                | HExprKind::Lambda(..) | HExprKind::MakeFn(..) | HExprKind::Each { .. }, .. }) => opaque = true,
            Node::Stmt(HStmt { kind: HStmtKind::While { .. } | HStmtKind::ForRange { .. } | HStmtKind::ForArray { .. }, .. }) => opaque = true,
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => assigned.push(*local),
            _ => {}
        });
        if opaque {
            return Vec::new();
        }
        // Each variable whose every change is a mask, with that mask
        // (all its assignments must share one, structurally).
        let mut vars: Vec<(LocalId, HExpr)> = Vec::new();
        let mut bad: Vec<LocalId> = Vec::new();
        walk_block(body, &mut |n| match n {
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, value }, .. }) => match self.mask_of(value, var, &assigned) {
                Some(m) => match vars.iter().find(|(v, _)| v == local) {
                    Some((_, old)) if format!("{old:?}") != format!("{m:?}") => bad.push(*local),
                    Some(_) => {}
                    None => vars.push((*local, m.clone())),
                },
                None => bad.push(*local),
            },
            Node::Stmt(HStmt { kind: HStmtKind::Compound { local, .. }, .. }) => bad.push(*local),
            _ => {}
        });
        vars.retain(|(v, _)| !bad.contains(v) && *v < var && self.local_tys[*v] == Ty::Int && !self.names[*v].starts_with("(*") && !self.moved.contains(v));
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, from_end: false }, .. }) => {
                if let HExprKind::Local(a) = arr.kind {
                    sites.push((a, (**index).clone(), &**index as *const HExpr as usize));
                }
            }
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => {
                if let Some(Step::Index { index, from_end: false }) = place.path.first() {
                    sites.push((place.local, index.clone(), index as *const HExpr as usize));
                }
            }
            _ => {}
        });
        let mut out = Vec::new();
        for (a, index, addr) in sites {
            if a >= var || !matches!(self.local_tys[a], Ty::Array(_)) || changed.contains(&a) || assigned.contains(&a) {
                continue;
            }
            let found = match &index.kind {
                HExprKind::Local(c) => vars.iter().find(|(v, _)| v == c).map(|(v, m)| (m.clone(), Some(*v))),
                _ => self.mask_of(&index, var, &assigned).map(|m| (m.clone(), None)),
            };
            if let Some((mask, v)) = found {
                out.push(Masked { arr: a, index: addr, mask, var: v });
            }
        }
        out
    }

    /// The guard's test for the masked indices, or nothing (`all`, or none).
    pub(crate) fn mask_guard(&mut self, masked: &[Masked]) -> Option<String> {
        if masked.is_empty() || self.bounds_mask == FactUse::Unproven {
            return None;
        }
        let bad = self.tmp();
        let mut lines = vec![format!("bool {bad} = false;")];
        let mut conds = vec![format!("!{bad}")];
        for m in masked {
            let len = format!("(int64_t){}->len", self.read_local(m.arr));
            let x = self.term_c(&m.mask, &bad, &mut lines);
            conds.push(format!("{x} >= 0 && {x} < {len}"));
            if let Some(v) = m.var {
                let n = self.read_local(v);
                conds.push(format!("{n} >= 0 && {n} < {len}"));
            }
        }
        conds.dedup();
        Some(format!("({{ {} {}; }})", lines.join(" "), conds.join(" && ")))
    }
}
