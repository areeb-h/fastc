//! std.http's request tasks (ADR 0107, slice C2): the builtins its server
//! loop calls (`fastc_check`'s `task_builtins.rs`).
//!
//! `task_call(f(x))` on a function that can't suspend is the call itself,
//! its value wrapped as present: a server whose handlers never suspend
//! compiles as before. On one that can, the call runs as a task of its own
//! (runtime/include/fastc/task.h): it owns a reference to each argument,
//! and is stepped once at once. Finished, its value is the result;
//! suspended, it is parked in the task table for the loop to resume or
//! cancel. A program with no function that can suspend has no task table:
//! the other builtins are constants there.
use super::*;

impl Gen<'_> {
    fn tasks_linked(&self) -> bool {
        self.resumable.iter().any(|r| *r)
    }

    pub(crate) fn task_builtin(&mut self, b: Builtin, args: &[HExpr], ty: &Ty) -> V {
        let linked = self.tasks_linked();
        let int = |g: &mut Self, c: &str| g.materialize(&Ty::Int, c.to_string(), false);
        match b {
            Builtin::TaskCall => self.task_call(&args[0], ty),
            Builtin::TaskResume => self.task_resume(&args[0], ty),
            Builtin::TaskCancel => {
                let id = self.expr(&args[0]);
                if linked {
                    self.line(format!("fc_task_cancel({});", id.c));
                }
                V::plain("/* nothing */")
            }
            Builtin::TaskLast if linked => int(self, "fc_tasks.last"),
            Builtin::TaskDue if linked => int(self, "fc_task_due()"),
            Builtin::TaskWait if linked => int(self, "fc_task_wait_us()"),
            Builtin::TaskCount if linked => int(self, "(int64_t)fc_tasks.count"),
            Builtin::TaskCount => V::plain("INT64_C(0)"),
            Builtin::TaskLast | Builtin::TaskDue | Builtin::TaskWait => V::plain("INT64_C(-1)"),
            _ => unreachable!("not a task builtin"),
        }
    }

    fn task_call(&mut self, call: &HExpr, ty: &Ty) -> V {
        // A call of a function value may come with its arguments bound to
        // locals first.
        if let HExprKind::Inline { binds, body } = &call.kind {
            for (id, x) in binds {
                let v = self.expr(x);
                if x.ty != Ty::Unit {
                    let n = self.names[*id].clone();
                    self.line(format!("{} {n} = {}; (void){n};", self.ctype(&x.ty), v.c));
                }
            }
            return self.task_call(body, ty);
        }
        let HExprKind::Call(idx, cargs) = &call.kind else { unreachable!("function values are calls after defunctionalization") };
        if !self.resumable.get(*idx).copied().unwrap_or(false) {
            let v = self.expr(call);
            let o = self.take(v, &call.ty);
            let some = self.opt_some(ty, &o);
            return self.materialize(ty, some, true);
        }
        self.referenced_functions.insert(*idx);
        let callee = &self.prog.fns[*idx];
        let name = fn_name(callee);
        let params: Vec<Ty> = callee.params.iter().filter(|&&p| callee.locals[p].ty != Ty::Unit).map(|&p| {
            assert!(!callee.locals[p].by_ref, "a task's call takes no `mut` argument");
            callee.locals[p].ty.clone()
        }).collect();
        let vals = self.call_args(*idx, cargs);
        // The task owns a reference to each argument: it may outlive the
        // statement that made them.
        let args: Vec<String> = vals.iter().zip(&params)
            .map(|(v, t)| if t.needs_drop() { self.retain(t, &v.c) } else { v.c.clone() }).collect();
        let (r, id, outer, fr, rc) = (self.tmp(), self.tmp(), self.tmp(), self.tmp(), self.tmp());
        let zero = self.zero(ty);
        self.line(format!("{} {r} = {zero};", self.ctype(ty)));
        self.line(format!("int64_t {id} = fc_task_open();"));
        self.line(format!("fc_tasks.last = {id};"));
        self.line(format!("if ({id} >= 0) {{"));
        self.indent += 1;
        self.line(format!("FcTask *{outer} = fc_task_enter({id});"));
        self.line(format!("void *{fr} = {name}__start({});", args.join(", ")));
        self.line(format!("int {rc} = {name}__step({fr});"));
        self.line(format!("fc_task_leave({outer});"));
        let some = self.opt_some(ty, &format!("{name}__take({fr})"));
        self.line(format!("if ({rc} == FC_DONE) {{ {name}__unparam({fr}); {r} = {some}; fc_task_close({id}); fc_tasks.last = -1; }}"));
        self.line(format!("else fc_task_park({id}, {fr}, {name}__step, {name}__take_into, {name}__unparam, {name}__free);"));
        self.indent -= 1;
        self.line("}");
        if ty.needs_drop() { self.pend(&r, ty); }
        V { c: r, owned: ty.needs_drop() }
    }

    fn task_resume(&mut self, id: &HExpr, ty: &Ty) -> V {
        if !self.tasks_linked() {
            return V::plain(self.zero(ty));
        }
        let Ty::Opt(inner) = ty else { unreachable!("task_resume gives an optional") };
        let id = self.expr(id);
        let (r, t, outer, rc, v) = (self.tmp(), self.tmp(), self.tmp(), self.tmp(), self.tmp());
        let zero = self.zero(ty);
        self.line(format!("{} {r} = {zero};", self.ctype(ty)));
        self.line("{");
        self.indent += 1;
        self.line(format!("FcTask *{t} = fc_task_at({});", id.c));
        self.line(format!("FcTask *{outer} = fc_task_enter({});", id.c));
        self.line(format!("int {rc} = {t}->step({t}->frame);"));
        self.line(format!("fc_task_leave({outer});"));
        self.line(format!("if ({rc} == FC_DONE) {{"));
        self.indent += 1;
        self.line(format!("{} {v};", self.ctype(inner)));
        self.line(format!("{t}->unparam({t}->frame);"));
        self.line(format!("{t}->take({t}->frame, &{v});"));
        let some = self.opt_some(ty, &v);
        self.line(format!("{r} = {some};"));
        self.line(format!("fc_task_close({});", id.c));
        self.indent -= 1;
        self.line(format!("}} else if ({rc} == FC_WAIT) fc_task_parked({}); else fc_panic(FC_LOC, \"a task unwound without being cancelled (this is a compiler bug)\");", id.c));
        self.indent -= 1;
        self.line("}");
        if ty.needs_drop() { self.pend(&r, ty); }
        V { c: r, owned: ty.needs_drop() }
    }
}
