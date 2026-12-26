//! `T?` and `T fails E`: `?`, `catch`, `if let`, returning errors.
//!
//! A function that can fail returns a result struct (tag 0: ok). Raising
//! an error starts the error-return trace and each `?` that passes it on
//! adds its place, so the cost is paid only on the failure path.

use super::*;

impl Gen<'_> {
    /// The C statement that returns `value` (None: nothing) as the current
    /// function's ok result.
    pub(crate) fn ret_ok(&self, value: Option<&str>) -> String {
        // A generic copy returning nothing (`T` is unit) gives no value.
        let value = if self.ret == Ty::Unit { None } else { value };
        match (&self.errs, value) {
            (None, Some(v)) => format!("return {v};"),
            (None, None) => "return;".into(),
            (Some(errs), Some(v)) => format!("return ({}){{ .tag = 0u, .u.ok = {v} }};", self.res_ctype(errs)),
            (Some(errs), None) => format!("return ({}){{ .tag = 0u }};", self.res_ctype(errs)),
        }
    }

    fn res_ctype(&self, errs: &[Ty]) -> String {
        self.ctype(&Ty::Fail(Box::new(self.ret.clone()), errs.to_vec()))
    }

    /// Leaves the function with the error `err` (an owned value of one of
    /// `from`), converted to this function's error set. Releases
    /// everything first.
    pub(crate) fn leave_with_error(&mut self, err: &str, from: &[Ty], start: bool) {
        if !self.fail_targets.is_empty() {
            return self.fail_to_block(err, from, start);
        }
        let to = self.errs.clone().expect("checker: only a function that can fail passes errors on");
        let e = self.held_err(err, from, &to, 0);
        self.release_all_frames();
        self.release_scopes_from(0);
        self.line(if start { "fc_trace_start(FC_LOC);" } else { "fc_trace_push(FC_LOC);" });
        let res = self.res_ctype(&to);
        self.line(format!("return ({res}){{ .tag = 1u, .u.err = {e} }};"));
    }

    /// `convert_err`, for use after the frames from `depth` are released.
    /// Releasing a value that holds a secret wipes it, so when one may be
    /// what the error is read out of, the error is copied first.
    pub(crate) fn held_err(&mut self, err: &str, from: &[Ty], to: &[Ty], depth: usize) -> String {
        let e = self.convert_err(err, from, to);
        let wiped = self.frames[depth..].iter().flatten().any(|(_, t)| *t == Ty::Error || self.is_secret(t));
        if !wiped && !from.iter().any(|t| self.is_secret(t)) {
            return e;
        }
        let t = self.tmp();
        self.line(format!("{} {t} = {e};", self.ctype(&error_of(to))));
        t
    }

    /// An error of one of `from` as one of `to`, which includes all of
    /// them. Both sets are sorted, so member indices are found by lookup.
    pub(crate) fn convert_err(&mut self, err: &str, from: &[Ty], to: &[Ty]) -> String {
        if from == to {
            return err.to_string();
        }
        let target = self.ctype(&error_of(to));
        let pos = |t: &Ty| to.iter().position(|x| x == t).expect("checker: the error set includes it");
        if let [one] = from {
            return format!("({target}){{ .tag = {}u, .u.m{} = {err} }}", pos(one), pos(one));
        }
        let t = self.tmp();
        self.line(format!("{target} {t};"));
        self.line(format!("switch (({err}).tag) {{"));
        for (k, m) in from.iter().enumerate() {
            let j = pos(m);
            self.line(format!("case {k}u: {t} = ({target}){{ .tag = {j}u, .u.m{j} = ({err}).u.m{k} }}; break;"));
        }
        self.line("default: FC_UNREACHABLE(FC_LOC, \"an error tag outside its set\");");
        self.line("}");
        t
    }

    /// `x?`
    pub(crate) fn try_value(&mut self, inner: &HExpr, ty: &Ty) -> V {
        let v = self.expr(inner);
        match &inner.ty {
            Ty::Opt(_) => {
                let none = self.opt_none(&inner.ty, &v.c);
                self.line(format!("if ({}) {{", bare(&none)));
                self.indent += 1;
                self.release_all_frames();
                self.release_scopes_from(0);
                let none = self.zero(&self.ret);
                let r = self.ret_ok(Some(&none));
                self.line(r);
                self.indent -= 1;
                self.line("}");
                V::plain(format!("({}).v", v.c))
            }
            Ty::Fail(_, errs) => {
                self.line(format!("if ({}.tag != 0u) {{", v.c));
                self.indent += 1;
                // A builtin's error starts here; a call's was started where it was raised.
                // A std.par call's error was raised in its worker, whose trace came with it.
                let start = matches!(inner.kind, HExprKind::Builtin(..)) && !matches!(inner.kind, HExprKind::Builtin(Builtin::Par(_), _));
                self.leave_with_error(&format!("{}.u.err", v.c), errs, start);
                self.indent -= 1;
                self.line("}");
                if *ty == Ty::Unit {
                    V::plain("/* nothing */")
                } else {
                    self.materialize(ty, format!("{}.u.ok", v.c), true)
                }
            }
            _ => unreachable!("checker: `?` takes a `T?` or a call that can fail"),
        }
    }

    /// `x catch handler`: the value if there is one, otherwise the handler.
    pub(crate) fn catch_value(&mut self, value: &HExpr, bind: Option<LocalId>, handler: &HHandler, ty: &Ty) -> V {
        let v = self.expr(value);
        let result = (*ty != Ty::Unit).then(|| self.tmp());
        if let Some(r) = &result {
            self.line(format!("{} {r} = {};", self.ctype(ty), self.zero(ty)));
        }
        let failed = match &value.ty {
            Ty::Opt(_) => self.opt_none(&value.ty, &v.c),
            _ => format!("{}.tag != 0u", v.c),
        };
        self.line(format!("if ({}) {{", bare(&failed)));
        self.indent += 1;
        // The error is owned here: named, and released when the handler ends.
        let mut scope = Vec::new();
        if let Ty::Fail(_, errs) = &value.ty {
            let et = error_of(errs);
            let name = match bind {
                Some(local) => self.names[local].clone(),
                None => self.tmp(),
            };
            self.line(format!("{} {name} = {}.u.err;", self.ctype(&et), v.c));
            self.line(format!("(void){name};"));
            if et.needs_drop() {
                scope.push((name, et));
            }
        }
        self.scopes.push(scope);
        match handler {
            HHandler::Value(h) => {
                self.begin_frame();
                let hv = self.expr(h);
                if let Some(r) = &result {
                    let o = self.take(hv, ty);
                    self.line(format!("{r} = {o};"));
                }
                self.end_frame();
            }
            HHandler::Jump(s) => {
                let line = self.cur_line;
                self.stmt(s);
                self.src_line(line);
            }
            HHandler::Block(b, None) => {
                let line = self.cur_line;
                self.indent -= 1;
                self.block(b, false);
                self.indent += 1;
                self.src_line(line);
            }
            // The statements, then the value while the block's locals are
            // still live, then their release, as a valued `match` arm.
            HHandler::Block(b, Some(e)) => {
                let line = self.cur_line;
                self.scopes.push(Vec::new());
                for st in &b.stmts {
                    self.stmt(st);
                }
                self.begin_frame();
                let hv = self.expr(e);
                match &result {
                    Some(r) => {
                        let o = self.take(hv, ty);
                        self.line(format!("{r} = {o};"));
                    }
                    None if e.ty != Ty::Unit && !e.ty.needs_drop() => self.line(format!("(void)({});", hv.c)),
                    None => {}
                }
                self.end_frame();
                let depth = self.scopes.len() - 1;
                self.release_scopes_from(depth);
                self.scopes.pop();
                self.src_line(line);
            }
        }
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.scopes.pop();
        self.indent -= 1;
        match &result {
            Some(r) => {
                self.line("} else {");
                let ok = match &value.ty {
                    Ty::Opt(_) => self.retain_if_needed(ty, &format!("({}).v", v.c)),
                    // `none` for an error makes the value an optional.
                    Ty::Fail(ok, _) if matches!(ty, Ty::Opt(t) if t == ok) => self.opt_some(ty, &format!("{}.u.ok", v.c)),
                    _ => format!("{}.u.ok", v.c),
                };
                self.line(format!("    {r} = {ok};"));
                self.line("}");
                if ty.needs_drop() {
                    self.pend(r, ty);
                }
                V { c: r.clone(), owned: ty.needs_drop() }
            }
            None => {
                self.line("}");
                V::plain("/* nothing */")
            }
        }
    }

    fn retain_if_needed(&self, ty: &Ty, c: &str) -> String {
        if ty.needs_drop() {
            self.retain(ty, c)
        } else {
            c.to_string()
        }
    }

    /// Returning an error: start the trace here.
    pub(crate) fn raise(&mut self, value: &HExpr) {
        self.begin_frame();
        let v = self.expr(value);
        let o = self.take(v, &value.ty);
        let t = self.tmp();
        self.line(format!("{} {t} = {o};", self.ctype(&value.ty)));
        let from = match &value.ty { Ty::Errs(errors) => errors.as_slice(), _ => std::slice::from_ref(&value.ty) };
        self.leave_with_error(&t, from, true);
        self.frames.pop();
    }

    /// `if let x = opt { … } else { … }`. Like `match`, the optional is
    /// held for the whole statement and `x` borrows from it.
    pub(crate) fn if_let(&mut self, local: LocalId, value: &HExpr, then: &HBlock, els: Option<&HBlock>) {
        let t = self.held(value);
        let has = self.opt_has(&value.ty, &t);
        self.line(format!("if ({}) {{", bare(&has)));
        let n = self.names[local].clone();
        self.line(format!("    {} {n} = {t}.v;", self.ctype(&self.local_tys[local])));
        self.line(format!("    (void){n};"));
        let wipes = if self.is_secret(&self.local_tys[local]) { vec![n] } else { Vec::new() };
        self.block_with_wipes(then, false, &wipes);
        if let Some(b) = els {
            self.line("} else {");
            self.block(b, false);
        }
        self.line("}");
        let depth = self.scopes.len() - 1;
        self.release_scopes_from(depth);
        self.scopes.pop();
    }
}
