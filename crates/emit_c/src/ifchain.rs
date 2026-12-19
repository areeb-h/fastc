//! A default branch for if-chains of assignments (ADR 0124,
//! `FASTC_IF_CHAIN_ELSE`).
//!
//! `if b == 67 { v = 1 } else if b == 71 { v = 2 } else if b == 84 { v = 3 }`
//! is the shape GCC turns into a lookup table (its if-to-switch and switch
//! conversion passes) only when the last `if` has an `else` that assigns
//! too: C written with `?:` gets the table, the same chain of statements
//! (measured: GCC 13) gets three compare-and-branch steps per iteration.
//! So a chain of at least two `if`s, each branch one assignment of a
//! literal to the same scalar local, gets `else { FC_CHAIN_DEFAULT(v); }`
//! at its end: `v = v` under GCC (rt.h), nothing under other compilers.
//! Assigning a local its own value changes nothing, so the program is the
//! same; no check is involved.

use super::*;

impl Gen<'_> {
    /// The local every branch of the if-chain `s` assigns a literal to,
    /// with the chain's last `if`, if `s` is such a chain.
    fn assign_chain(s: &HStmt) -> Option<(LocalId, &HStmt)> {
        let HStmtKind::If { then, els, .. } = &s.kind else { return None };
        let [HStmt { kind: HStmtKind::Assign { local, value }, .. }] = then.stmts.as_slice() else { return None };
        if !matches!(value.kind, HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Bool(_)) {
            return None;
        }
        match els {
            None => Some((*local, s)),
            Some(b) => match b.stmts.as_slice() {
                [next] => Self::assign_chain(next).filter(|(l, _)| l == local),
                _ => None,
            },
        }
    }

    /// Notes where the if-chain starting at `s` should end with a default
    /// branch, if it qualifies and the switch is on.
    pub(crate) fn note_chain(&mut self, s: &HStmt) {
        if !self.if_chain_else || self.chain_tail.is_some() {
            return;
        }
        let HStmtKind::If { els: Some(_), .. } = &s.kind else { return };
        if let Some((local, tail)) = Self::assign_chain(s) {
            let scalar = matches!(self.local_tys[local], Ty::Int | Ty::Float | Ty::Bool);
            if scalar && !self.names[local].starts_with("(*") {
                self.chain_tail = Some((tail as *const HStmt as usize, local));
            }
        }
    }

    /// The default branch for the `if` statement `s`, if it ends a noted chain.
    pub(crate) fn chain_default(&mut self, s: &HStmt) -> Option<String> {
        match self.chain_tail {
            Some((tail, local)) if tail == s as *const HStmt as usize => {
                self.chain_tail = None;
                let name = &self.names[local];
                Some(format!("}} else {{ FC_CHAIN_DEFAULT({name}); }}"))
            }
            _ => None,
        }
    }
}
