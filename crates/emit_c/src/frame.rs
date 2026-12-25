//! Resumable functions (ADR 0107, slice C1): stackless frames.
//!
//! A function that can reach a suspension point (`fastc_check::suspension`)
//! is emitted as:
//!
//! - `NAME__frame`: its parameters, its result, and every local that must
//!   survive a suspension (`frame_c.rs` decides which);
//! - `NAME__step`: its body, entered at the start or at a resume point,
//!   returning `FC_DONE`, `FC_WAIT` or `FC_UNWOUND` (runtime/include/fastc/task.h);
//! - `NAME__start`, `NAME__take` and `NAME__free`, which a resumable caller
//!   uses to make, finish and discard a callee's frame;
//! - `NAME` with its ordinary signature, for every caller that can't
//!   suspend (direct functions, C callbacks, `main`'s entry): it runs the
//!   frame as a task to its end.
//!
//! The body is the ordinary emitter's, unchanged except at suspension
//! points: a call to a resumable function, and std.time's sleep. Each gets a
//! resume point. Cancellation unwinds at each resume point with exactly the
//! releases a `return` there would make (every pending temporary and every
//! scope), so cleanup runs once, in the order of a normal return.

use super::*;

/// The research flag `FASTC_FORCE_RESUMABLE` (ADR 0107 section 10).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum ForceResumable {
    /// Only functions that can reach a suspension point are resumable.
    #[default]
    Off,
    /// Every function is resumable.
    Lower,
    /// Every function is resumable, and every call to one suspends once
    /// before it runs, so every resume point is taken.
    Yield,
}

impl Gen<'_> {
    /// Whether a call to function `idx` from the code being emitted goes
    /// through the callee's frame.
    pub(crate) fn suspends(&self, idx: usize) -> bool {
        self.frame_mode && self.resumable.get(idx).copied().unwrap_or(false)
    }

    fn resume_point(&mut self) -> u32 {
        self.resumes += 1;
        self.resumes
    }

    /// Unwinds after cancellation: what a `return` here would release,
    /// the owned blocks still held (`blocks`: the program frees those
    /// itself on the paths it returns by, ADR 0067 O6), the blocks made for
    /// a call whose arguments are still running, and the std.json
    /// scratch arrays the function left open (the same, for its source).
    fn unwind(&mut self, blocks: &[LocalId]) {
        self.release_all_frames();
        self.release_scopes_from(0);
        for &b in blocks.iter().rev() {
            let Ty::Block(et) = &self.local_tys[b] else { unreachable!("the linear check lists blocks") };
            let free = format!("fc_block_free({}, sizeof({}), FC_LOC);", self.names[b], self.ctype(et));
            self.line(free);
        }
        for (c, et) in self.pending_blocks.clone().iter().rev() {
            self.line(format!("fc_block_free({c}, sizeof({et}), FC_LOC);"));
        }
        if self.scratch_unwind {
            self.line("fc_scratch_unwind(fc_scratch0);");
        }
        self.line("FC_UNWIND();");
    }

    /// A call `e` to resumable function `idx` from a resumable function.
    pub(crate) fn suspending_call(&mut self, e: &HExpr, idx: usize, args: &[HExpr]) -> V {
        self.frame_edges.push((self.frame_parent, idx));
        let ty = &e.ty;
        let blocks = self.owned_blocks.get(&(e as *const HExpr as usize)).cloned().unwrap_or_default();
        let name = fn_name(&self.prog.fns[idx]);
        let vals = self.call_args(idx, args);
        let k = self.resume_point();
        let child = format!("fc_c{k}");
        let args = vals.iter().map(|v| v.c.as_str()).collect::<Vec<_>>().join(", ");
        self.line(format!("void *{child} = {name}__start({args});"));
        if self.force == ForceResumable::Yield {
            self.line(format!("FC_SUSPEND({k});"));
        }
        self.line(format!("fc_resume_{k}:;"));
        self.line(format!("fc_rc = {name}__step({child});"));
        self.line("if (fc_rc != FC_DONE) {");
        self.indent += 1;
        self.line(format!("if (fc_rc == FC_WAIT) FC_SUSPEND({k});"));
        self.line(format!("{name}__free({child});"));
        self.unwind(&blocks);
        self.indent -= 1;
        self.line("}");
        if *ty == Ty::Unit {
            self.line(format!("{name}__take({child});"));
            V::plain("/* nothing */")
        } else {
            self.materialize(ty, format!("{name}__take({child})"), true)
        }
    }

    /// std.time's sleep (`fastc_time_sleep(ns)`) in a resumable function:
    /// the task waits for its timer instead of blocking the thread.
    pub(crate) fn suspending_sleep(&mut self, args: &[HExpr]) -> V {
        let [ns] = args else { unreachable!("the checker gave the sleep shim one argument") };
        let v = self.expr(ns);
        let ns = self.tmp();
        self.line(format!("int64_t {ns} = {};", v.c));
        let k = self.resume_point();
        self.line(format!("if ({ns} > 0) {{"));
        self.indent += 1;
        self.line(format!("fc_task_sleep({ns});"));
        self.line(format!("FC_SUSPEND({k});"));
        self.line(format!("fc_resume_{k}:;"));
        self.line("if (fc_task_cancelled()) {");
        self.indent += 1;
        self.unwind(&[]);
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
        V::plain("/* nothing */")
    }

    /// The C parameters of `f` (type and name), as `signature` writes them.
    fn c_params(&self, f: &HFn) -> Vec<(String, String)> {
        f.params.iter().filter(|&&p| f.locals[p].ty != Ty::Unit)
            .map(|&p| (format!("{}{}", self.ctype(&f.locals[p].ty), if f.locals[p].by_ref { " *" } else { "" }), local_name(f, p)))
            .collect()
    }

    fn c_ret(&self, f: &HFn) -> String {
        let ret = match &f.errs {
            Some(errs) => Ty::Fail(Box::new(f.ret.clone()), errs.clone()),
            None => f.ret.clone(),
        };
        self.ctype(&ret)
    }

    /// The zero value of `f`'s C return type: a failing function's is its
    /// ok variant holding the zero value.
    fn ret_zero(&self, f: &HFn) -> String {
        match &f.errs {
            Some(errs) => {
                let ret = self.ctype(&Ty::Fail(Box::new(f.ret.clone()), errs.clone()));
                if f.ret == Ty::Unit {
                    format!("({ret}){{ .tag = 0u }}")
                } else {
                    format!("({ret}){{ .tag = 0u, .u.ok = {} }}", self.zero(&f.ret))
                }
            }
            None => self.zero(&f.ret),
        }
    }

    /// The prototypes a resumable caller uses.
    pub(crate) fn frame_prototypes(&self, f: &HFn) -> String {
        let name = fn_name(f);
        let ret = self.c_ret(f);
        let params = self.c_params(f).iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(", ");
        let params = if params.is_empty() { "void".to_owned() } else { params };
        format!("static __attribute__((unused)) int {name}__step(void *fc_p);\n\
                 static __attribute__((unused)) void *{name}__start({params});\n\
                 static __attribute__((unused)) {ret} {name}__take(void *fc_p);\n\
                 static __attribute__((unused)) void {name}__free(void *fc_p);\n\
                 static __attribute__((unused)) void {name}__unparam(void *fc_p);\n\
                 static __attribute__((unused)) void {name}__reparam(void *fc_p);\n\
                 static __attribute__((unused)) void {name}__take_into(void *fc_p, void *fc_out);\n")
    }

    /// Emits resumable function `f`.
    pub(crate) fn resumable_function(&mut self, f: &HFn) {
        let saved = std::mem::take(&mut self.out);
        self.frame_mode = true;
        self.resumes = 0;
        let mut scratch = false;
        fastc_check::visit::by_ref::walk_block(&f.body, &mut |n| {
            scratch |= matches!(n, fastc_check::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Builtin(Builtin::ScratchMark, _), .. }));
        });
        self.scratch_unwind = scratch;
        self.owned_blocks = fastc_check::linear::facts_of(self.prog, f)
            .map_or_else(HashMap::new, |b| b.owned_at_calls.into_iter().collect());
        self.function(f);
        self.owned_blocks.clear();
        self.frame_mode = false;
        self.scratch_unwind = false;
        let text = std::mem::replace(&mut self.out, saved);
        let head = format!("{} {{\n", self.signature(f));
        let at = text.find(&head).expect("the function starts with its signature");
        let body = text[at + head.len()..].strip_suffix("}\n\n").expect("the function ends with its brace");
        let name = fn_name(f);
        let ret = self.c_ret(f);
        let has_ret = ret != "void";
        let params = self.c_params(f);
        let names: Vec<String> = params.iter().map(|(_, n)| n.clone()).collect();
        let lowered = frame_c::lower(body, &names, has_ret)
            .unwrap_or_else(|e| panic!("internal error: can't make `{}` resumable: {e}", f.name));
        let wrap = |out: &mut String, conds: &[String], line: &str| {
            if conds.is_empty() {
                let _ = writeln!(out, "{line}");
            } else {
                let _ = writeln!(out, "#if {}\n{line}\n#endif", conds.iter().map(|c| format!("({c})")).collect::<Vec<_>>().join(" && "));
            }
        };
        // What the ordinary emitter wrote before the signature (a helper
        // such as a recurrence's worker, then `#line`) comes once; each
        // later definition repeats only the `#line`.
        let mut out = String::new();
        out.push_str(&text[..at]);
        let line = text[..at].lines().rev().find(|l| l.starts_with("#line")).map_or(String::new(), |l| format!("{l}\n"));
        let _ = writeln!(out, "typedef struct {name}__frame {{\n    uint32_t pc;");
        if has_ret { let _ = writeln!(out, "    {ret} ret;"); }
        for (t, n) in &params { let _ = writeln!(out, "    {t} {n};"); }
        for field in &lowered.fields { wrap(&mut out, &field.conds, &format!("    {}", field.decl)); }
        let _ = writeln!(out, "}} {name}__frame;");
        out.push_str(&line);
        let _ = writeln!(out, "static int {name}__step(void *fc_p) {{\n    {name}__frame *fc_fr = fc_p;\n    int fc_rc; (void)fc_rc;\n    switch (fc_fr->pc) {{\n    case 0: break;");
        for r in &lowered.resumes { wrap(&mut out, &r.conds, &format!("    case {0}: goto fc_resume_{0};", r.index)); }
        // Cancelled before its first step, it owns only the blocks handed
        // to it (ADR 0067 O6), which it frees.
        let frees: String = f.params.iter().filter(|&&p| matches!(f.locals[p].ty, Ty::Block(_)) && f.locals[p].borrow.is_none())
            .map(|&p| {
                let Ty::Block(et) = &f.locals[p].ty else { unreachable!() };
                format!(" fc_block_free(fc_fr->{}, sizeof({}), __FILE__, {});", local_name(f, p), self.ctype(et), f.line)
            }).collect();
        let _ = writeln!(out, "    default: abort();\n    }}\n    if (fc_task_cancelled()) {{{frees} return FC_UNWOUND; }}");
        out.push_str(&lowered.body);
        let _ = writeln!(out, "    return FC_DONE;\n}}");
        let plist = params.iter().map(|(t, n)| format!("{t} {n}")).collect::<Vec<_>>().join(", ");
        let plist = if plist.is_empty() { "void".to_owned() } else { plist };
        let stores: String = params.iter().map(|(_, n)| format!(" fc_fr->{n} = {n};")).collect();
        let param_wipes: String = f.params.iter().copied()
            .filter(|&p| !f.locals[p].by_ref && f.locals[p].ty != Ty::Unit && self.is_secret(&f.locals[p].ty))
            .map(|p| format!("    fc_wipe(&({0}), sizeof({0}));\n", local_name(f, p)))
            .collect();
        let _ = writeln!(out, "static void *{name}__start({plist}) {{\n    {name}__frame *fc_fr = fc_frame_alloc(sizeof *fc_fr);\n    fc_fr->pc = 0;{stores}\n{param_wipes}    return fc_fr;\n}}");
        let mut body_has_secret = false;
        fastc_check::visit::by_ref::walk_block(&f.body, &mut |n| {
            if let fastc_check::visit::by_ref::Node::Expr(e) = n {
                if self.is_secret(&e.ty) {
                    body_has_secret = true;
                }
            }
        });
        let has_secret = body_has_secret
            || f.locals.iter().any(|l| self.is_secret(&l.ty))
            || self.is_secret(&f.ret)
            || f.errs.as_ref().is_some_and(|es| es.iter().any(|e| self.is_secret(e)));
        let wipe_fr = if has_secret { "    fc_wipe(fc_fr, sizeof *fc_fr);\n" } else { "" };
        let wipe_p = if has_secret { format!("    fc_wipe(fc_p, sizeof({name}__frame));\n") } else { String::new() };
        if has_ret {
            let _ = writeln!(out, "static {ret} {name}__take(void *fc_p) {{\n    {name}__frame *fc_fr = fc_p;\n    {ret} fc_r = fc_fr->ret;\n{wipe_fr}    fc_frame_free(fc_fr, sizeof *fc_fr);\n    return fc_r;\n}}");
        } else {
            let _ = writeln!(out, "static void {name}__take(void *fc_p) {{\n{wipe_p}    fc_frame_free(fc_p, sizeof({name}__frame));\n}}");
        }
        let _ = writeln!(out, "static void {name}__free(void *fc_p) {{\n{wipe_p}    fc_frame_free(fc_p, sizeof({name}__frame));\n}}");
        // A task started with `task_call` borrows its parameters while its
        // first step runs and owns them once it is parked (C2).
        let (mut drops, mut holds) = (String::new(), String::new());
        for &p in f.params.iter().filter(|&&p| f.locals[p].ty.needs_drop() && !f.locals[p].by_ref) {
            let field = format!("fc_fr->{}", local_name(f, p));
            let _ = write!(drops, " {}", self.release(&f.locals[p].ty, &field));
            let _ = write!(holds, " {field} = {};", self.retain(&f.locals[p].ty, &field));
        }
        let _ = writeln!(out, "static void {name}__unparam(void *fc_p) {{\n    {name}__frame *fc_fr = fc_p;\n    (void)fc_fr;{drops}\n}}");
        let _ = writeln!(out, "static void {name}__reparam(void *fc_p) {{\n    {name}__frame *fc_fr = fc_p;\n    (void)fc_fr;{holds}\n}}");
        if has_ret {
            let _ = writeln!(out, "static void {name}__take_into(void *fc_p, void *fc_out) {{\n    *({ret} *)fc_out = {name}__take(fc_p);\n}}");
        } else {
            let _ = writeln!(out, "static void {name}__take_into(void *fc_p, void *fc_out) {{\n    (void)fc_out;\n    {name}__take(fc_p);\n}}");
        }
        // The direct entry: the ordinary signature, running the frame as a
        // task. Its frame is on the C stack, for the length of the call.
        let stores: String = params.iter().map(|(_, n)| format!(" fc_f.{n} = {n};")).collect();
        out.push_str(&line);
        // The barrier tells the C compiler the frame may be written behind
        // its back: it can't see that a resume point is only entered after
        // the code before it ran, and would warn about fields it thinks
        // uninitialized once the step is inlined here.
        let _ = writeln!(out, "{} {{\n    {name}__frame fc_f;\n    fc_f.pc = 0;{stores}\n    __asm__(\"\" : : \"r\"(&fc_f) : \"memory\");", self.signature(f));
        if has_ret {
            // Unwound, it gives its type's zero value, in which a function
            // value's entry is never NULL (dispatch.rs).
            if has_secret {
                let _ = writeln!(out, "    if (fc_task_run({name}__step, &fc_f) != FC_DONE) fc_f.ret = {};\n    {ret} fc_r = fc_f.ret;\n    fc_wipe(&fc_f, sizeof fc_f);\n{param_wipes}    return fc_r;", self.ret_zero(f));
            } else {
                let _ = writeln!(out, "    if (fc_task_run({name}__step, &fc_f) != FC_DONE) fc_f.ret = {};\n    return fc_f.ret;", self.ret_zero(f));
            }
        } else {
            let _ = writeln!(out, "    (void)fc_task_run({name}__step, &fc_f);");
            if has_secret {
                let _ = write!(out, "    fc_wipe(&fc_f, sizeof fc_f);\n{param_wipes}");
            }
        }
        out.push_str("}\n\n");
        self.out.push_str(&out);
    }
}
