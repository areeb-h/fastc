//! `task_call(f(x), …)` through a function value (ADR 0107 slice C2), after
//! defunctionalization has made the call `dispatch(f, x)`.
//!
//! Run as a task, the dispatch function would take a frame of its own, and
//! hold the arguments again, in front of the function's. Instead the
//! dispatch's `match` on which function `f` is moves to the call site, and
//! each variant that only calls a function gets its own `task_call` of
//! that function: one that can't suspend is called directly, with no
//! frame, and one that can is the task. A variant whose body does more
//! than call a function, or whose call's arguments call a function, still
//! runs the whole dispatch as the task.

use crate::hir::*;
use crate::specialize::remap;
use crate::visit::by_mut::{walk_block, NodeMut};
use crate::visit::by_ref::{walk_expr, Node};

/// Rewrites the task calls of every function before `first_dispatch` whose
/// call is to one of the dispatch functions from there on.
pub(crate) fn run(prog: &mut HProgram, first_dispatch: usize) {
    for i in 0..first_dispatch {
        if prog.fns[i].is_generic() {
            continue;
        }
        let mut body = std::mem::take(&mut prog.fns[i].body);
        let mut locals = std::mem::take(&mut prog.fns[i].locals);
        walk_block(&mut body, &mut |n| {
            let NodeMut::Expr(e) = n else { return };
            let HExprKind::Builtin(Builtin::TaskCall, args) = &mut e.kind else { return };
            if let Some(direct) = split(&prog.fns, first_dispatch, &mut locals, &args[0], &args[1..], &e.ty) {
                *e = direct;
            }
        });
        prog.fns[i].body = body;
        prog.fns[i].locals = locals;
    }
}

/// `call`'s task call with the dispatch's match moved out, or None when
/// `call` isn't a call of a dispatch function that can be split.
fn split(fns: &[HFn], first_dispatch: usize, locals: &mut Vec<Local>, call: &HExpr, limits: &[HExpr], ty: &Ty) -> Option<HExpr> {
    // The checker may bind the arguments first.
    if let HExprKind::Inline { binds, body, at } = &call.kind {
        let inner = split(fns, first_dispatch, locals, body, limits, ty)?;
        return Some(HExpr { kind: HExprKind::Inline { binds: binds.clone(), body: Box::new(inner), at: *at }, ty: ty.clone() });
    }
    let HExprKind::Call(d, args) = &call.kind else { return None };
    if *d < first_dispatch || fns[*d].errs.is_some() {
        return None;
    }
    let dispatch = &fns[*d];
    let [HStmt { kind: HStmtKind::Return(Some(m)), .. }] = dispatch.body.stmts.as_slice() else { return None };
    let HExprKind::Match { arms, .. } = &m.kind else { return None };
    // The dispatch's locals join the caller's; its parameters become the
    // call's arguments, bound once.
    let base = locals.len();
    locals.extend(dispatch.locals.iter().map(|l| Local { kind: if l.kind == LocalKind::Param { LocalKind::Var } else { l.kind }, ..l.clone() }));
    let map = |x: LocalId| base + x;
    let binds: Vec<(LocalId, HExpr)> = dispatch.params.iter().zip(args).map(|(&p, a)| (map(p), a.clone())).collect();
    let param = |p: LocalId| HExpr { kind: HExprKind::Local(map(p)), ty: dispatch.locals[p].ty.clone() };
    let whole = HExpr { kind: HExprKind::Call(*d, dispatch.params.iter().map(|&p| param(p)).collect()), ty: call.ty.clone() };
    // The limit expressions belong to the caller. Only the chosen arm
    // evaluates them, after the dispatch arguments have been bound.
    let task = |c: HExpr| {
        let mut args = vec![c];
        args.extend_from_slice(limits);
        HExpr { kind: HExprKind::Builtin(Builtin::TaskCall, args), ty: ty.clone() }
    };
    let mut split_arms = Vec::new();
    for arm in arms {
        let HArmBody::Expr(body) = &arm.body else { return None };
        let mut arm = arm.clone();
        let mut body = body.clone();
        remap(&mut body, &map);
        let mut probe = HExpr { kind: HExprKind::Match { scrut: Box::new(param(dispatch.params[0])), arms: vec![arm.clone()] }, ty: ty.clone() };
        remap(&mut probe, &map);
        let HExprKind::Match { arms: mut one, .. } = probe.kind else { unreachable!() };
        arm = one.remove(0);
        arm.body = HArmBody::Expr(if only_calls(&body) { task(body) } else { task(whole.clone()) });
        split_arms.push(arm);
    }
    let matched = HExpr { kind: HExprKind::Match { scrut: Box::new(param(dispatch.params[0])), arms: split_arms }, ty: ty.clone() };
    Some(HExpr { kind: HExprKind::Inline { binds, body: Box::new(matched), at: At::NONE }, ty: ty.clone() })
}

/// Whether `e`, under the binds of its lambda's parameters, is one call
/// whose arguments and binds call nothing. The arguments and binds are
/// evaluated by the caller before the task starts, so a call among them
/// (one that could sleep) must run inside the whole dispatch's task.
pub(crate) fn only_calls(e: &HExpr) -> bool {
    match &e.kind {
        HExprKind::Inline { binds, body, .. } => binds.iter().all(|(_, x)| calls_nothing(x)) && only_calls(body),
        HExprKind::Call(_, args) => args.iter().all(calls_nothing),
        _ => false,
    }
}

/// Whether evaluating `e` calls no function, Fastc or external.
fn calls_nothing(e: &HExpr) -> bool {
    let mut none = true;
    walk_expr(e, &mut |n| {
        if let Node::Expr(HExpr { kind: HExprKind::Call(..) | HExprKind::ExternCall(..), .. }) = n {
            none = false;
        }
    });
    none
}
