//! std.http's request tasks (ADR 0107, slice C2): seven functions std.http
//! declares `= builtin` and calls from its server loop, which runs each
//! handler as a task of its own. Not exported.
//!
//! - `task_call(f(x))`: makes the call; its value when it finished, `none`
//!   when it suspended (its task is parked) or couldn't start because
//!   `max_in_flight` tasks are parked;
//! - `task_last()`: the parked task's id, or -1 when none could start;
//! - `task_resume(T, id)`: runs task `id` on; its value, of type `T`, once
//!   it has finished;
//! - `task_cancel(id)`: unwinds task `id` and frees it;
//! - `task_due()`: a task whose timer is due, or -1;
//! - `task_wait_us()`: microseconds until the next timer, or -1;
//! - `task_count()`: tasks parked.
use crate::builtins::Known;
use crate::hir::*;
use crate::*;

impl Checker<'_> {
    pub(crate) fn task_fn(&self, idx: usize) -> Option<Known> {
        self.known_as(idx).filter(|k| matches!(k, Known::TaskCall | Known::TaskLast | Known::TaskResume
            | Known::TaskCancel | Known::TaskDue | Known::TaskWait | Known::TaskCount))
    }

    pub(crate) fn task_call(&mut self, cx: &mut FnCx, k: Known, recv: Option<HExpr>, given: &args::Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if recv.is_some() || !given.named.is_empty() {
            self.err(span, "std.http's task functions take their arguments by position", "");
            return err;
        }
        match (k, given.positional.as_slice()) {
            (Known::TaskCall, [call]) => {
                let call = self.expr(cx, call, None);
                if call.ty.has_error() {
                    return err;
                }
                if !matches!(call.kind, HExprKind::Call(..) | HExprKind::CallFn(..) | HExprKind::CallParam(..)) || call.ty == Ty::Unit {
                    self.err(span, "std.http's `task_call` takes a call of a function giving a value", "");
                    return err;
                }
                let ty = Ty::Opt(Box::new(call.ty.clone()));
                (HExprKind::Builtin(Builtin::TaskCall, vec![call]), ty)
            }
            (Known::TaskResume, [Expr { kind: ast::ExprKind::Name(name), span: tspan }, id]) => {
                let ty = self.resolve_type(&ast::TypeExpr::Name(name.clone(), *tspan));
                let id = self.expr(cx, id, Some(&Ty::Int));
                if ty.has_error() || id.ty.has_error() {
                    return err;
                }
                (HExprKind::Builtin(Builtin::TaskResume, vec![id]), Ty::Opt(Box::new(ty)))
            }
            (Known::TaskCancel, [id]) => {
                let id = self.expr(cx, id, Some(&Ty::Int));
                (HExprKind::Builtin(Builtin::TaskCancel, vec![id]), Ty::Unit)
            }
            (Known::TaskLast, []) => (HExprKind::Builtin(Builtin::TaskLast, vec![]), Ty::Int),
            (Known::TaskDue, []) => (HExprKind::Builtin(Builtin::TaskDue, vec![]), Ty::Int),
            (Known::TaskWait, []) => (HExprKind::Builtin(Builtin::TaskWait, vec![]), Ty::Int),
            (Known::TaskCount, []) => (HExprKind::Builtin(Builtin::TaskCount, vec![]), Ty::Int),
            _ => {
                self.err(span, "this call to std.http's task functions has the wrong arguments", "");
                err
            }
        }
    }
}
