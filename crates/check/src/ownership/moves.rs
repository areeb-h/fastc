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
    /// The caller owns a parameter's reference: the function would copy
    /// nothing by borrowing it, or gives it on in place.
    Parameter,
    /// Freeing the value could be observed, or it is wiped: a function
    /// value, a handle, a `Secret`, or something that may hold one.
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

/// Strings, and what holds only strings and scalars: arrays, maps, records,
/// sums, optionals and tuples (O7). Their moved-from state is all zeros,
/// which their release accepts, and nobody sees when they are freed.
pub fn movable_type(types: &[HType], ty: &Ty) -> bool {
    fn plain(types: &[HType], ty: &Ty, seen: &mut Vec<usize>) -> bool {
        match ty {
            Ty::Str => true,
            Ty::Array(t) | Ty::Opt(t) => plain(types, t, seen),
            Ty::Map(k, v) => plain(types, k, seen) && plain(types, v, seen),
            Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().all(|t| plain(types, t, seen)),
            Ty::Record(r) | Ty::Sum(r) if seen.contains(&r.id) => true,
            Ty::Record(r) | Ty::Sum(r) => {
                seen.push(r.id);
                let t = &types[r.id];
                !t.secret && !t.function && t.variants.iter().all(|v| v.fields.iter().all(|(_, t)| plain(types, t, seen)))
            }
            t => !t.needs_drop(),
        }
    }
    ty.needs_drop() && !ty.is_secret(types) && plain(types, ty, &mut Vec::new())
}

pub(super) fn facts(prog: &HProgram, f: &HFn, uses: &[Use], definitions: &[Definition], holders: &[Vec<usize>]) -> Vec<MoveFact> {
    let borrowed = borrowed(f);
    let in_place = mut_arg_addresses(prog, f);
    uses.iter().filter(|u| u.last && u.address != 0 && f.locals[u.local].ty.needs_drop()).map(|u| {
        let defs = || definitions.iter().filter(|d| d.local == u.local);
        let rejected = if f.locals[u.local].by_ref {
            Some(NoMove::Parameter)
        } else if in_place.contains(&u.address) {
            Some(NoMove::MutArgument)
        } else if !movable_type(&prog.types, &f.locals[u.local].ty) {
            Some(NoMove::Type)
        } else if defs().any(|d| !d.plain) {
            Some(NoMove::Definition)
        } else if let Some(why) = borrowed[u.local].clone() {
            Some(why)
        } else if uses.iter().filter(|o| o.local == u.local && o.stmt == u.stmt).count() > 1
            || uses.iter().any(|o| o.local == u.local && holders[u.stmt].contains(&o.stmt)) {
            Some(NoMove::Occurrences)
        } else {
            None
        };
        MoveFact { local: u.local, stmt: u.stmt, occurrence: u.occurrence, line: u.line, address: u.address, rejected }
    }).collect()
}

/// The parameters `f` takes ownership of (O7): each one it may change
/// through another binding, a copy when the caller's count stands, and
/// whose value a last use may hand on whole. Any other parameter is its
/// caller's, so no use of it moves. The emitter still lends to a function
/// run as a task or by a `std.par` worker.
pub(super) fn owned_params(f: &HFn, params: &[super::ParamSummary], moves: &mut [MoveFact]) -> Vec<bool> {
    let read = parts_read(f);
    let owned: Vec<bool> = f.params.iter().zip(params)
        .map(|(&p, s)| s.mutated && moves.iter().any(|m| m.local == p && m.rejected.is_none() && !read.contains(&m.address))).collect();
    for m in moves {
        if f.params.iter().zip(&owned).any(|(&p, o)| p == m.local && !o) {
            m.rejected = Some(NoMove::Parameter);
        }
    }
    owned
}

/// The addresses of the values only a part of is read: a field's or an
/// index's base, a method's receiver.
fn parts_read(f: &HFn) -> Vec<usize> {
    let mut out = Vec::new();
    walk_block(&f.body, &mut |n| {
        let Walked::Expr(e) = n else { return };
        match &e.kind {
            HExprKind::Field(base, _) | HExprKind::Index { arr: base, .. } | HExprKind::Key { map: base, .. } => out.push(&**base as *const HExpr as usize),
            HExprKind::Builtin(_, args) => out.extend(args.first().map(|a| a as *const HExpr as usize)),
            _ => {}
        }
    });
    out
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
