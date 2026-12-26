//! std.http's request tasks (ADR 0107, slice C2): the builtins its server
//! loop calls (`fastc_check`'s `task_builtins.rs`).
//!
//! `task_call(f(x), …)` on a function that can't suspend is the call itself,
//! its value wrapped as present: a server whose handlers never suspend
//! compiles as before. On one that can, the call runs as a task of its own
//! (runtime/include/fastc/task.h), stepped once at once, borrowing its
//! arguments as a direct call does. Finished, its value is the result;
//! suspended, it takes a reference to each argument and is parked in the
//! task table for the loop to resume or cancel. A program with no function that can suspend has no task table:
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
            Builtin::TaskCall => self.task_call(&args[0], &args[1..], ty),
            Builtin::TaskResume => self.task_resume(&args[0], ty),
            Builtin::TaskExpired if linked => {
                let id = self.expr(&args[0]);
                self.materialize(&Ty::Bool, format!("fc_task_expired({})", id.c), false)
            }
            Builtin::TaskExpired => V::plain("false"),
            Builtin::TaskCancel => {
                let id = self.expr(&args[0]);
                if linked {
                    self.line(format!("fc_task_cancel({});", id.c));
                } else {
                    // No task table: the id is still a value the loop made.
                    self.line(format!("(void)({});", id.c));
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

    fn task_call(&mut self, call: &HExpr, limits: &[HExpr], ty: &Ty) -> V {
        // A call of a function value may come with its arguments bound to
        // locals first.
        if let HExprKind::Inline { binds, body, .. } = &call.kind {
            for (id, x) in binds {
                // Lent here, as `inline` does without a count to give.
                self.moved.remove(id);
                let v = self.expr(x);
                if x.ty != Ty::Unit {
                    let n = self.names[*id].clone();
                    self.line(format!("{} {n} = {}; (void){n};", self.ctype(&x.ty), v.c));
                }
            }
            return self.task_call(body, limits, ty);
        }
        let HExprKind::Call(idx, cargs) = &call.kind else { unreachable!("function values are calls after defunctionalization") };
        if !self.resumable.get(*idx).copied().unwrap_or(false) {
            let v = self.expr(call);
            let o = self.take(v, &call.ty);
            let some = self.opt_some(ty, &o);
            return self.materialize(ty, some, true);
        }
        self.http_roots.insert(*idx);
        self.referenced_functions.insert(*idx);
        let callee = &self.prog.fns[*idx];
        let name = fn_name(callee);
        assert!(callee.params.iter().all(|&p| !callee.locals[p].by_ref), "a task's call takes no `mut` argument");
        let vals = self.call_args(*idx, cargs);
        let (r, id, outer, ft, al, fr, rc) = (self.tmp(), self.tmp(), self.tmp(), self.tmp(), self.tmp(), self.tmp(), self.tmp());
        let zero = self.zero(ty);
        self.line(format!("{} {r} = {zero};", self.ctype(ty)));
        self.line(format!("int64_t {id} = -1;"));
        // These are private std.http arguments (integer locals and fields).
        let limits: Vec<_> = limits.iter().map(|e| self.expr(e).c).collect();
        let [slots, timeout, request, worker] = limits.as_slice() else { unreachable!() };
        self.line(format!("if (fc_http_reserve(fc_http_cost_{idx}, {slots}, {request}, {worker})) {{"));
        self.indent += 1;
        // The first step borrows the arguments, as a direct call does; a
        // task that is parked takes a reference to each, as it may outlive
        // the statement that made them.
        let args: Vec<String> = vals.iter().map(|v| v.c.clone()).collect();
        self.line(format!("FcTask {ft}; FcAlloc {al} = fc_rt_al;"));
        self.line(format!("FcTask *{outer} = fc_task_begin(&{ft});"));
        self.line(format!("{ft}.reserve = fc_http_cost_{idx};"));
        self.line(format!("{ft}.deadline = fc_http_deadline(fc_task_now(), {timeout});"));
        self.line(format!("void *{fr} = {name}__start({});", args.join(", ")));
        self.line(format!("int {rc} = {name}__step({fr});"));
        let some = self.opt_some(ty, &format!("{name}__take({fr})"));
        self.line(format!("if ({rc} == FC_DONE) {{ {r} = {some}; fc_http_release(&{ft}); fc_tasks.task = {outer}; }}"));
        self.line(format!("else {{ {name}__reparam({fr}); {id} = fc_task_park(&{ft}, {outer}, {fr}, {name}__step, {name}__take_into, {name}__unparam, {name}__free, {al}); }}"));
        self.indent -= 1;
        self.line("}");
        self.line(format!("fc_tasks.last = {id};"));
        if ty.needs_drop() { self.pend(&r, ty); }
        V { c: r, owned: ty.needs_drop() }
    }

    fn task_resume(&mut self, id: &HExpr, ty: &Ty) -> V {
        if !self.tasks_linked() {
            return V::plain(self.zero(ty));
        }
        let Ty::Opt(inner) = ty else { unreachable!("task_resume gives an optional") };
        let id = self.expr(id);
        let (r, v) = (self.tmp(), self.tmp());
        let zero = self.zero(ty);
        self.line(format!("{} {r} = {zero};", self.ctype(ty)));
        let some = self.opt_some(ty, &v);
        self.line(format!("{{ {} {v}; if (fc_task_resume({}, &{v}) == FC_DONE) {r} = {some}; }}", self.ctype(inner), id.c));
        if ty.needs_drop() { self.pend(&r, ty); }
        V { c: r, owned: ty.needs_drop() }
    }
}
