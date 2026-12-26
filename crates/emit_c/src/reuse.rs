//! Reuse in place (ADR 0067, O4): a `map` or `filter` whose source's value
//! is dead after the statement writes into the source's storage when it
//! is unshared and not a view, the test copy-on-write makes, and into a
//! new array otherwise. One loop, writing through a destination pointer,
//! so the lambda is emitted once. The facts decide which `map` and
//! `filter` qualify; this only lowers them.
use super::*;
use fastc_check::ownership::{candidate, Form};

impl Gen<'_> {
    /// The reused `map` or `filter` `e`: an owned array. For `Form::Reassign`
    /// the caller stores it in the source without releasing the source,
    /// whose storage it is, or which this released.
    pub(crate) fn reused_each(&mut self, e: &HExpr, form: Form) -> V {
        let (x, op, _) = candidate(e).expect("the facts reuse only a map or filter over a local");
        let HExprKind::Each { lambda: l, .. } = &e.kind else { unreachable!() };
        let Ty::Array(elem) = &e.ty else { unreachable!("a map or filter makes an array") };
        let et = self.ctype(elem);
        let desc = self.desc(elem);
        let src = self.tmp();
        let dst = self.tmp();
        let here = self.tmp();
        self.line(format!("FcArr *{src} = {}; /* reuse: a new array {dst} only when shared or a view */", self.read_local(x)));
        self.line(format!("FcArr *{dst};"));
        self.line(format!("bool {here} = {src}->h.rc == 1 && !fc_arr_is_slice({src});"));
        self.line(format!("if ({here}) {{"));
        self.indent += 1;
        self.line(format!("FC_BORROW_CHECK({src}, \"reused in place\");"));
        self.line(format!("{dst} = {src};"));
        if form == Form::LastUse {
            // The local's count is the result's now.
            let moved = if self.moved.contains(&x) { self.move_local((x, None), &Ty::Array(elem.clone())) } else { format!("fc_arr_moved(&{})", self.names[x]) };
            self.line(format!("(void){moved};"));
        }
        self.indent -= 1;
        let cap = if op == Each::Map { format!("{src}->len") } else { "0".into() };
        self.line(format!("}} else {dst} = fc_arr_new({desc}, {cap});"));
        // What a cancellation inside the lambda (ADR 0107) releases of the
        // array being written: the destination, which the local no longer
        // holds after its last use; for `Form::Reassign`, only a new array,
        // since storage reused in place is still the local's and its scope
        // releases it. Elements are plain (the facts reuse no others), so
        // the length written so far doesn't matter.
        // Only a resumable function (`frame_mode`) unwinds inside the loop.
        let held = match form {
            Form::LastUse => Some(dst.clone()),
            Form::Reassign if self.frame_mode => {
                let g = self.tmp();
                self.line(format!("FcArr *{g} = {here} ? NULL : {dst}; (void){g};"));
                Some(g)
            }
            Form::Reassign => None,
        };
        if let Some(h) = &held {
            self.pend(h, &e.ty);
        }
        let w = self.tmp();
        let i = self.tmp();
        if op == Each::Filter {
            self.line(format!("size_t {w} = 0;"));
        }
        self.line(format!("for (size_t {i} = 0; {i} < {src}->len; {i}++) {{"));
        self.indent += 1;
        let p = self.names[l.params[0]].clone();
        self.line(format!("{et} {p} = (({et} const *){src}->data)[{i}]; (void){p};"));
        self.begin_frame();
        let v = self.lambda_body(l);
        let r = self.tmp();
        let rt = if op == Each::Map { et.clone() } else { "bool".into() };
        self.line(format!("{rt} {r} = {};", v.c));
        self.end_frame();
        if op == Each::Map {
            self.line(format!("(({et} *){dst}->data)[{i}] = {r};"));
        } else {
            self.line(format!("if ({r}) {{ if ({here}) (({et} *){dst}->data)[{w}++] = {p}; else FC_ARR_PUSH(&{dst}, {et}, {p}); }}"));
        }
        self.indent -= 1;
        self.line("}");
        if op == Each::Map {
            self.line(format!("{dst}->len = {src}->len;"));
        } else {
            self.line(format!("if ({here}) {dst}->len = {w};"));
        }
        if form == Form::Reassign {
            // The caller stores the destination in the local; it is no
            // longer this statement's to release.
            if let Some(h) = held {
                let _ = self.take(V { c: h, owned: true }, &e.ty);
            }
            let rel = self.release(&e.ty, &src);
            self.line(format!("if (!{here}) {rel}"));
        }
        V { c: dst, owned: true }
    }
}
