//! Moves at the last use (ADR 0067, O3). Where the emitter would retain an
//! owned local to hand a count to a destination, it may hand over the
//! local's own count instead, and clear the local, when that use is the
//! local's last and nothing else depends on the local's count. Each
//! candidate, a last use of a local whose type needs dropping, is a fact:
//! proven, or rejected with the reason.
use super::lower::Definition;
use super::{root_binding, Use};
use crate::hir::*;
use crate::visit::by_ref::{walk_block, Node as Walked};

/// Why a last use doesn't move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoMove {
    /// The caller owns a parameter's reference.
    Parameter,
    /// The value isn't a single counted pointer whose freeing nobody can
    /// observe: a record, sum, optional, tuple, function value or handle,
    /// or a collection that may hold one.
    Type,
    /// Something other than `let` or an assignment gives it a value.
    Definition,
    /// A loop iterates it, at this line.
    Iterated(usize),
    /// An `if let`, `match` or `catch` binds a value read from it, at this line.
    Bound(usize),
    /// It occurs more than once in the statement, or also in a statement
    /// whose expression holds this one (a `catch` handler's or a block
    /// arm's statements run while that expression is still being
    /// evaluated, and it may read the local after them).
    Occurrences,
    /// The use is in a loop the local isn't defined in.
    Loop,
    /// The local is given to a `mut` parameter there (ADR 0073): the
    /// callee changes it in place.
    MutArgument,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveFact {
    pub local: LocalId,
    pub stmt: usize,
    pub occurrence: usize,
    pub line: usize,
    /// The `HExpr` read, in the analysed program. The emitter looks moves
    /// up by it, so a fact can't be applied to other HIR.
    pub address: usize,
    /// `None` when the move is proven.
    pub rejected: Option<NoMove>,
}

/// Strings, and arrays and maps of strings, scalars and such collections:
/// one counted pointer, released as NULL without effect, freed unobserved.
pub fn movable_type(ty: &Ty) -> bool {
    fn plain(ty: &Ty) -> bool {
        match ty {
            Ty::Str => true,
            Ty::Array(e) => plain(e),
            Ty::Map(k, v) => plain(k) && plain(v),
            t => !t.needs_drop(),
        }
    }
    matches!(ty, Ty::Str | Ty::Array(_) | Ty::Map(..)) && plain(ty)
}

pub(super) fn facts(prog: &HProgram, f: &HFn, uses: &[Use], definitions: &[Definition], holders: &[Vec<usize>]) -> Vec<MoveFact> {
    let borrowed = borrowed(f);
    let in_place = mut_arg_addresses(prog, f);
    uses.iter().filter(|u| u.last && u.address != 0 && f.locals[u.local].ty.needs_drop()).map(|u| {
        let defs = || definitions.iter().filter(|d| d.local == u.local);
        let rejected = if f.params.contains(&u.local) {
            Some(NoMove::Parameter)
        } else if in_place.contains(&u.address) {
            Some(NoMove::MutArgument)
        } else if !movable_type(&f.locals[u.local].ty) {
            Some(NoMove::Type)
        } else if defs().any(|d| !d.plain) {
            Some(NoMove::Definition)
        } else if let Some(why) = borrowed[u.local].clone() {
            Some(why)
        } else if uses.iter().filter(|o| o.local == u.local && o.stmt == u.stmt).count() > 1
            || uses.iter().any(|o| o.local == u.local && holders[u.stmt].contains(&o.stmt)) {
            Some(NoMove::Occurrences)
        } else if u.loop_id.is_some() && defs().any(|d| d.loop_id != u.loop_id) {
            Some(NoMove::Loop)
        } else {
            None
        };
        MoveFact { local: u.local, stmt: u.stmt, occurrence: u.occurrence, line: u.line, address: u.address, rejected }
    }).collect()
}

/// For each local, the first loop iterating it or pattern binding into it.
/// The walk reaches expressions before their statement, so a `match` or
/// `catch` is noted with the line of the statement that holds it.
fn borrowed(f: &HFn) -> Vec<Option<NoMove>> {
    let mut out: Vec<Option<NoMove>> = vec![None; f.locals.len()];
    let mut pending: Vec<LocalId> = Vec::new();
    walk_block(&f.body, &mut |n| match n {
        Walked::Expr(e) => match &e.kind {
            HExprKind::Match { scrut: v, .. } | HExprKind::Catch { value: v, .. } => pending.extend(mentioned(v)),
            _ => {}
        },
        Walked::Stmt(s) => {
            match &s.kind {
                HStmtKind::ForArray { arr, .. } => {
                    if let Some(b) = root_binding(arr) {
                        out[b].get_or_insert(NoMove::Iterated(s.line));
                    }
                }
                HStmtKind::IfLet { value, .. } => pending.extend(mentioned(value)),
                _ => {}
            }
            for b in pending.drain(..) {
                out[b].get_or_insert(NoMove::Bound(s.line));
            }
        }
    });
    out
}

/// The addresses of the `mut` arguments of every call in `f` (ADR 0073).
fn mut_arg_addresses(prog: &HProgram, f: &HFn) -> Vec<usize> {
    let mut out = Vec::new();
    walk_block(&f.body, &mut |n| {
        if let Walked::Expr(HExpr { kind: HExprKind::Call(g, args), .. }) = n {
            for (i, _) in crate::hir::mut_args(prog, *g, args) {
                out.push(&args[i] as *const HExpr as usize);
            }
        }
    });
    out
}

/// Every local read in `e`.
fn mentioned(e: &HExpr) -> Vec<LocalId> {
    let mut found = Vec::new();
    crate::visit::by_ref::walk_expr(e, &mut |n| {
        if let Walked::Expr(HExpr { kind: HExprKind::Local(id), .. }) = n {
            found.push(*id);
        }
    });
    found
}
