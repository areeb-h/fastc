//! Element counters (ADR 0124, `FASTC_ELEMENT_COUNTERS`).
//!
//! A histogram loop adds a positive literal to array elements:
//! `counts[code] += 1`. Each addition is checked for overflow, though no
//! element can reach the top of the int range unless it starts within
//! `iterations * increments` of it. bounds.rs's counters prove this for an
//! int variable from its value; for an array it takes one pass over the
//! elements, which this module puts before the loop when it costs less
//! than the loop.
//!
//! The rule. In a range loop over an immutable variable, with no loop
//! inside and no call (bounds.rs's rules), an int array declared before
//! the loop qualifies if every change to it in the loop is
//! `xs[idx] += k`, `k` an int literal in `1..=2^31`, and the loop neither
//! resizes nor assigns it (its storage isn't narrowed). A `mut` parameter
//! qualifies too: with no call in the loop, nothing else reaches it. Let `S`
//! be the sum of its `k`s and `T` the loop's trip count: each site runs at
//! most once per iteration, so no element grows by more than `S * T` in
//! the loop, and only by these additions (no call runs; an array is a
//! value, so another local's store can't reach its elements). If every
//! element lies in `0..=INT64_MAX - S * T` on entry, none of these
//! additions can overflow.
//!
//! The test, `fc_counts_room`, ORs the elements together: each nonnegative
//! element is at most the OR (its bits are a subset), and a negative one
//! sets the sign bit, which fails the test. It scans only when the array is
//! no longer than the trip count, so the pass costs less than the loop.
//! The test is taken inside the copy without checks (bounds.rs) but before
//! the copy's `restrict` pointers exist (noalias.rs), and chooses between
//! that copy with these additions unchecked and with them checked: a failed
//! test costs no other elision. Reading the elements through the array
//! inside a block that writes them through a `restrict` pointer would be
//! undefined behavior, which a compiler may use to reuse a stale scan. In a
//! nest, an enclosing copy's `restrict` pointer may already reach the array;
//! the scan then reads through that pointer, and an array split into index
//! forms (several pointers) keeps its checks. Debug builds check each such
//! addition with `FC_PROVEN_OP` and report an overflow as a compiler bug;
//! `all` drops the test, for the sabotage test only.

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

/// An array whose elements only grow by literals in the loop.
pub(crate) struct Counts {
    arr: LocalId,
    /// The most an element grows per iteration.
    step: i64,
    /// The addresses of the added literals (the additions' values).
    pub(crate) ops: Vec<usize>,
}

impl Gen<'_> {
    /// The element counters of the loop over `var` (see the module comment).
    pub(crate) fn element_counters(&self, var: LocalId, body: &HBlock, changed: &[LocalId]) -> Vec<Counts> {
        if self.element_counters == FactUse::Off || self.local_mut[var] {
            return Vec::new();
        }
        let mut opaque = false;
        let mut adds: Vec<(LocalId, i64, usize)> = Vec::new();
        let mut other: Vec<LocalId> = Vec::new();
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::CallParam(..) | HExprKind::CallFn(..) | HExprKind::Call(..) | HExprKind::ExternCall(..)
                | HExprKind::Lambda(..) | HExprKind::MakeFn(..) | HExprKind::Each { .. }, .. }) => opaque = true,
            Node::Stmt(HStmt { kind: HStmtKind::While { .. } | HStmtKind::ForRange { .. } | HStmtKind::ForArray { .. }, .. }) => opaque = true,
            Node::Stmt(HStmt { kind: HStmtKind::PlaceCompound { place, op: Arith::IntAdd, value }, .. })
                if matches!(place.path.as_slice(), [Step::Index { .. }]) =>
            {
                match value.kind {
                    HExprKind::Int(k) if (1..=1 << 31).contains(&k) => adds.push((place.local, k, value as *const HExpr as usize)),
                    _ => other.push(place.local),
                }
            }
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => other.push(place.local),
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => other.push(*local),
            _ => {}
        });
        if opaque {
            return Vec::new();
        }
        let mut out: Vec<Counts> = Vec::new();
        for (a, k, op) in adds {
            let int_array = matches!(&self.local_tys[a], Ty::Array(t) if **t == Ty::Int);
            let split = self.form_ptrs.iter().any(|(x, _, _)| *x == a);
            if a >= var || !int_array || other.contains(&a) || changed.contains(&a) || self.narrow.contains_key(&a) || split {
                continue;
            }
            match out.iter_mut().find(|c| c.arr == a) {
                // At most 64 sites of at most 2^31 each: no overflow here.
                Some(c) if c.ops.len() < 64 => {
                    c.step += k;
                    c.ops.push(op);
                }
                Some(_) => other.push(a),
                None => out.push(Counts { arr: a, step: k, ops: vec![op] }),
            }
        }
        out.retain(|c| !other.contains(&c.arr));
        out
    }

    /// The test that lets the loop add to these counters without checks,
    /// or nothing (`all`).
    pub(crate) fn counts_guard(&mut self, counts: &[Counts], ts: &str, te: &str, inclusive: bool) -> Option<String> {
        if self.element_counters == FactUse::Unproven {
            return None;
        }
        // An enclosing copy's `restrict` pointer to the elements is the only
        // way to read them in its block (see the module comment).
        let conds: Vec<String> = counts.iter()
            .map(|c| {
                let arr = self.read_local(c.arr);
                match self.restrict.iter().rev().find(|(x, _)| *x == c.arr) {
                    Some((_, p)) => format!("fc_counts_room_at({p}, {arr}->len, {}, {ts}, {te}, {inclusive})", c.step),
                    None => format!("fc_counts_room({arr}, {}, {ts}, {te}, {inclusive})", c.step),
                }
            })
            .collect();
        Some(conds.join(" && "))
    }
}
