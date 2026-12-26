//! Absence and failure: `T?`, `T fails E`, `?`, `catch`, `if let`, and
//! returning errors.
//!
//! A call that can fail has type `Fail`, which only `?` and `catch` accept,
//! so an error can't be stored, passed along or forgotten. A function
//! declared `-> T fails` has its error set inferred: checking runs again until
//! no set grows (see `check`).

use super::*;
use fastc_syntax::ast::Handler;

impl Checker<'_> {
    /// `v` where a `want` is expected: a T becomes a `T?` if that's what is
    /// wanted; otherwise the types must match.
    pub(crate) fn fit(&mut self, v: HExpr, want: &Ty, span: Span, ctx: impl FnOnce() -> String) -> HExpr {
        let v = match want {
            Ty::Decimal(d) => self.decimal_fit(v, *d),
            Ty::Opt(t) => if let Ty::Decimal(d) = **t { self.decimal_fit(v, d) } else { v },
            _ => v,
        };
        if let Ty::Opt(inner) = want {
            if v.ty == **inner {
                return HExpr { kind: HExprKind::Some(Box::new(v)), ty: want.clone() };
            }
        }
        if want.is_integer() && matches!(v.kind, HExprKind::Arith(Arith::IntDivFloat, ..)) {
            let msg = format!("expected {}, found float ({}): `/` always gives a float", want.name(), ctx());
            self.err(span, msg, "for integer division, use `//` (ADR 0009)");
            return v;
        }
        // `'a'` where a string is wanted: interpolating a byte gives its
        // number, so point at the double-quoted string instead.
        if *want == Ty::Str && v.ty == Ty::Fixed(Fixed::Byte) && matches!(v.kind, HExprKind::Int(_)) {
            self.err(span, format!("expected str, found byte ({})", ctx()), "single quotes make a byte; a string uses double quotes: \"a\"");
            return v;
        }
        self.expect_ty(&v.ty, want, span, ctx);
        v
    }

    /// The type of a call to function `idx`: its result, or `Fail` if it can fail.
    pub(crate) fn call_ty(&self, idx: usize) -> Ty {
        let sig = &self.sigs[idx];
        match &sig.errs {
            Some(errs) => Ty::Fail(Box::new(sig.ret.clone()), errs.clone()),
            None => sig.ret.clone(),
        }
    }

    /// Lets the current function fail with `err`: already declared, or
    /// added to an inferred set. Reports why not otherwise.
    pub(crate) fn allow_error(&mut self, cx: &mut FnCx, err: &Ty, span: Span) -> bool {
        if let Some(LambdaErrs { errs, open }) = cx.lambda_errs.last_mut().and_then(|e| e.as_mut()) {
            if errs.contains(err) {
                return true;
            }
            if *open {
                errs.push(err.clone());
                generic::canonical_errors(errs);
                return true;
            }
            let mut all = errs.clone();
            all.push(err.clone());
            generic::canonical_errors(&mut all);
            self.err(span, format!("this lambda can't fail with {}: its type lists only {}", err.name(), Ty::Errs(errs.clone()).name()),
                format!("list it in the function type: `fails {}`, or handle it here with `catch`", Ty::Errs(all).name()));
            return false;
        }
        let sig = &mut self.sigs[cx.index];
        let fname = &self.fn_names[cx.index];
        match &mut sig.errs {
            Some(set) if set.contains(err) => true,
            Some(set) if sig.infer => {
                set.push(err.clone());
                generic::canonical_errors(set);
                self.grew = true;
                true
            }
            Some(set) => {
                let mut all = set.clone();
                all.push(err.clone());
                generic::canonical_errors(&mut all);
                let ok = result_text(&sig.ret);
                let help = format!("add it: `{ok}fails {}`, or handle it here with `catch`", Ty::Errs(all).name());
                let msg = format!("`{fname}` can't fail with {}", err.name());
                self.err(span, msg, help);
                false
            }
            None => {
                let help = match misplaced_fails(&sig.ret) {
                    Some((inner, errs)) if errs.contains(err) => format!("`fails {}` belongs to the function type `{}` it gives; for `{fname}` itself to fail, write `-> ({}) fails {}`",
                        Ty::Errs(errs.clone()).name(), sig.ret.name(), inner.name(), err.name()),
                    _ => {
                        let ok = result_text(&sig.ret);
                        format!("declare that it can fail: `{ok}fails {}`, or `{ok}fails` to infer the errors; or handle it here with `catch`", err.name())
                    }
                };
                let msg = format!("`{fname}` doesn't fail, so it can't pass on {}", err.name());
                self.err(span, msg, help);
                false
            }
        }
    }

    /// Explicit typed failure. Error selection does not depend on the success
    /// return type; caught error unions are checked member by member.
    pub(crate) fn failed(&mut self, cx: &mut FnCx, e: &Expr) -> HStmtKind {
        let value = self.expr(cx, e, None);
        match &value.ty {
            Ty::Error => {},
            Ty::Record(_) | Ty::Sum(_) => { self.allow_error(cx, &value.ty, e.span); },
            Ty::Errs(errors) => for error in errors { self.allow_error(cx, error, e.span); },
            other => self.err(e.span, format!("`fail` needs a record, sum type or caught error union; found {}", other.name()),
                "construct an error value, for example `fail ParseError(...)`"),
        }
        HStmtKind::Raise(value)
    }

    /// `return v`, or a function's last line (`tail`): an ok value, or an
    /// error if the function can fail and `v` is a record or sum type other
    /// than its result. The last line of a function with no value is just
    /// a statement.
    pub(crate) fn returned(&mut self, cx: &mut FnCx, e: &Expr, tail: bool) -> HStmtKind {
        let ret = cx.ret.clone();
        let v = self.expr(cx, e, Some(&ret));
        let fails = self.sigs[cx.index].errs.is_some();
        if fails && matches!(v.ty, Ty::Record(_) | Ty::Sum(_)) && v.ty != ret && Some(&v.ty) != inner_opt(&ret) {
            let ty = v.ty.clone();
            if !self.raised_value_refused(cx, &ty, e.span, tail) {
                self.allow_error(cx, &ty, e.span);
            }
            return HStmtKind::Raise(v);
        }
        if ret == Ty::Unit && tail {
            return HStmtKind::Expr(v);
        }
        if ret == Ty::Unit {
            self.err(e.span, "this function doesn't return a value", "remove the value, or add `-> type` to the function");
            return HStmtKind::Return(Some(v));
        }
        let name = self.fn_names[cx.index].clone();
        let v = self.fit(v, &ret, e.span, || format!("`{name}` returns {}", ret.name()));
        HStmtKind::Return(Some(v))
    }

    /// A record or sum value returned from a function that can fail, or on
    /// its last line, is raised as its error. When the function can't fail
    /// with it, says so in those terms, since the value may not have been
    /// meant as an error at all; true when it reported.
    fn raised_value_refused(&mut self, cx: &FnCx, err: &Ty, span: Span, tail: bool) -> bool {
        if cx.lambda_errs.last().is_some_and(|e| e.is_some()) {
            return false; // a lambda's own report
        }
        let sig = &self.sigs[cx.index];
        let Some(set) = &sig.errs else { return false };
        if sig.infer || set.contains(err) {
            return false;
        }
        let mut all = set.clone();
        all.push(err.clone());
        generic::canonical_errors(&mut all);
        let (fname, t, all) = (self.fn_names[cx.index].clone(), err.name(), Ty::Errs(all).name());
        if sig.ret == Ty::Unit {
            let (what, instead) = if tail { ("a {t} on its last line", "keep the value as a statement with `_ = …`") } else { ("the {t} it returns", "write `return` alone") };
            let what = what.replace("{t}", &t);
            self.err(span, format!("`{fname}` returns nothing, so {what} is raised as its error, and `{fname}` can't fail with {t}"),
                format!("{instead}, or raise it on purpose: add it, `fails {all}`, and write `fail …`"));
        } else {
            let ret = sig.ret.name();
            self.err(span, format!("a {t} returned from `{fname}`, which returns {ret} and can fail, is raised as its error, and `{fname}` can't fail with {t}"),
                format!("return {ret} instead, or add it: `-> {ret} fails {all}`"));
        }
        true
    }

    /// `x?`
    /// `inner?`. A call is told the type expected of its ok value, which
    /// can give a type parameter used only by its result.
    pub(crate) fn try_expr(&mut self, cx: &mut FnCx, inner: &Expr, span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        if matches!(inner.kind, ExprKind::Transaction { .. }) {
            self.err(span, "a `transaction` block passes its errors on by itself", "remove the `?`");
        }
        let hint = expected.filter(|_| matches!(inner.kind, ExprKind::Call { .. } | ExprKind::Method { .. }));
        let v = self.expr_any(cx, inner, hint);
        let fname = self.fn_names[cx.index].clone();
        let ty = match &v.ty {
            Ty::Error => return (HExprKind::Int(0), Ty::Error),
            Ty::Opt(_) if !cx.lambdas.is_empty() && cx.open_transaction().is_none() => {
                self.err(span, "`?` on an optional can't leave a lambda", "handle `none` here with `catch`");
                return (HExprKind::Int(0), Ty::Error);
            }
            Ty::Opt(_) if cx.open_transaction().is_some() => {
                self.err(span, "`?` on an optional would leave the `transaction` block early",
                    "handle `none` here with `catch` or `if let`, or turn it into an error: `x catch fail NotFound` (transaction.early_exit)");
                return (HExprKind::Int(0), Ty::Error);
            }
            Ty::Opt(t) => {
                if !matches!(cx.ret, Ty::Opt(_)) {
                    let help = if self.sigs[cx.index].errs.is_some() {
                        "turn it into an error: `x catch fail SomeError(…)`".to_string()
                    } else {
                        format!("handle it here with `catch`, `if let` or `match`, or make `{fname}` return a `T?`")
                    };
                    self.err(span, format!("`?` passes `none` up, but `{fname}` returns {}", cx.ret.name()), help);
                    return (HExprKind::Int(0), Ty::Error);
                }
                (**t).clone()
            }
            Ty::Fail(ok, errs) => {
                let (ok, errs) = ((**ok).clone(), errs.clone());
                for e in &errs {
                    if !self.allow_error(cx, e, span) {
                        break;
                    }
                }
                ok
            }
            other => {
                self.err(span, format!("`?` needs a `T?` or a call that can fail; this is {}", other.name()), "remove the `?`");
                return (HExprKind::Int(0), Ty::Error);
            }
        };
        (HExprKind::Try(Box::new(v)), ty)
    }

    /// `x catch fallback` / `x catch e => fallback`
    pub(crate) fn catch_expr(&mut self, cx: &mut FnCx, value: &Expr, bind: &Option<(String, Span)>, handler: &Handler, expected: Option<&Ty>, statement: bool) -> (HExprKind, Ty) {
        let asserted = cx.must_fail == Some(value.span);
        if asserted {
            cx.must_fail = None;
        }
        // A `transaction` block's last line is checked against what is
        // expected, so it is told the value's type, not an optional of it.
        let want = match value.kind {
            ExprKind::Transaction { .. } => expected.cloned(),
            _ => expected.map(|t| Ty::Opt(Box::new(t.clone()))),
        };
        let v = self.expr_any(cx, value, want.as_ref());
        if asserted {
            cx.fails_secret = self.assert_touches_secret(cx, &v);
        }
        self.check_caught_statement(cx, value, &v.ty);
        let (ok, err) = match &v.ty {
            Ty::Error => (Ty::Error, None),
            other if asserted && !matches!(other, Ty::Fail(..)) => {
                let text = self.files[self.current_module].text.get(value.span.start as usize..value.span.end as usize).unwrap_or("").to_string();
                let help = match other {
                    Ty::Opt(_) => format!("`{text}` is a `T?`, and `none` isn't an error; test it with `assert {text} == none`"),
                    _ if text.ends_with('?') => "remove the `?`: `assert … fails` catches the error itself".to_string(),
                    _ => format!("assert its value instead: `assert {text} == …`"),
                };
                self.err(value.span, format!("`{text}` can't fail, so `assert … fails` would never pass; it is {}", other.name()), help);
                (Ty::Error, None)
            }
            Ty::Opt(t) => ((**t).clone(), None),
            Ty::Fail(ok, errs) => ((**ok).clone(), Some(error_of(errs))),
            other => {
                let help = match misplaced_fails(other) {
                    Some((inner, errs)) => format!("it is a function that can fail: call it to handle its errors, or, if the function giving it should fail, write that function's result type `({}) fails {}`",
                        inner.name(), Ty::Errs(errs.clone()).name()),
                    None => "remove the `catch`".to_string(),
                };
                self.err(value.span, format!("`catch` handles a `T?` or a call that can fail; this is {}", other.name()), help);
                (Ty::Error, None)
            }
        };
        // `x: T? = f() catch none`: a handler that gives an optional where
        // one is expected makes the whole an optional.
        let mut gives = ok.clone();
        let optional = expected.filter(|t| matches!(t, Ty::Opt(o) if **o == ok) && err.is_some());
        cx.scopes.push(Vec::new());
        let bound = match (bind, &err) {
            (Some((n, s)), Some(e)) => Some(self.declare(cx, n, *s, e.clone(), LocalKind::Caught, false)),
            (Some((n, s)), None) => {
                if !ok.has_error() {
                    self.err(*s, format!("there is no error to name: `none` carries nothing, so `{n}` would be empty"), "write `catch fallback`");
                    None
                } else {
                    // The expression already failed to check: name the
                    // error anyway, so its uses don't each report it
                    // undefined on top of the real mistake.
                    Some(self.declare(cx, n, *s, Ty::Error, LocalKind::Caught, false))
                }
            }
            (None, _) => None,
        };
        let h = match handler {
            Handler::Jump(s) => self.stmt(cx, s).map(|s| HHandler::Jump(Box::new(s))),
            // `catch e { … }` (ADR 0082): statements only when the block
            // leaves, the expression gives nothing or the whole is a
            // statement, whose value nothing reads; otherwise its last
            // line is the value, in the block's scope.
            Handler::Block(b) if matching::leaves(b) || ok == Ty::Unit || statement => Some(HHandler::Block(self.block(cx, b), None)),
            Handler::Block(b) => match matching::block_value(b) {
                Some(e) => {
                    cx.scopes.push(Vec::new());
                    let n = b.stmts.len() - 1;
                    let stmts = b.stmts[..n].iter().filter_map(|s| self.stmt(cx, s)).collect();
                    let v = self.expr(cx, e, Some(optional.filter(|_| may_be_none(e)).unwrap_or(&ok)));
                    if let Some(t) = optional.filter(|t| v.ty == **t) {
                        gives = t.clone();
                    }
                    let v = self.fit(v, &gives, e.span, || "`catch` gives the value the expression would have".into());
                    self.pop_scope(cx);
                    let end_line = self.line(Span::new(b.span.end as usize - 1, b.span.end as usize));
                    Some(HHandler::Block(HBlock { stmts, end_line }, Some(Box::new(v))))
                }
                None => {
                    let end = Span::new(b.span.end as usize - 1, b.span.end as usize);
                    self.err(
                        end,
                        format!("this `catch` block ends without a value; it must give {} or leave", ok.name()),
                        "end it with the value the expression takes, or leave with `return`, `fail`, `break` or `continue`",
                    );
                    self.block(cx, b);
                    None
                }
            },
            Handler::Value(e) if leaves(e) => {
                let p = self.expr(cx, e, None);
                Some(HHandler::Jump(Box::new(HStmt { kind: HStmtKind::Expr(p), line: self.line(e.span) })))
            }
            Handler::Value(e) => {
                let before = self.diags.len();
                let h = self.expr(cx, e, Some(optional.filter(|_| may_be_none(e)).unwrap_or(&ok)));
                if let Some(t) = optional.filter(|t| h.ty == **t) {
                    gives = t.clone();
                }
                // In an `if`, `while`, `for` or `match` head, `catch e {`
                // is the value `e`, then the body (ADR 0082): say so when
                // `e` was meant as the error's name.
                let text = &self.files[self.current_module].text;
                let brace_follows = text.get(e.span.end as usize..).is_some_and(|rest| rest.trim_start_matches([' ', '\t']).starts_with('{'));
                if let (ExprKind::Name(n), true) = (&e.kind, brace_follows) {
                    let undefined = format!("`{n}` is not defined");
                    if let Some(d) = self.diags[before..].iter_mut().find(|d| d.message == undefined) {
                        d.help = Some(format!(
                            "after `catch` in the head of an `if`, `while`, `for` or `match`, `{n}` is the fallback value, and the `{{` starts the body; for a `catch {n} {{ … }}` block there, put the expression in parentheses"
                        ));
                    }
                }
                if h.ty == Ty::Unit && has_block_arm(e) {
                    self.block_arms_give_nothing(e.span);
                    self.pop_scope(cx);
                    return (HExprKind::Int(0), Ty::Error);
                }
                // `f() catch Item(…).name`: the fallback is all of it, so a
                // field read meant for the result needs parentheses.
                if let (ExprKind::Field { name, .. }, HExprKind::Field(base, _)) = (&e.kind, &h.kind) {
                    if base.ty == ok && h.ty != ok && !h.ty.has_error() {
                        self.err(e.span, format!("expected {}, found {} (`catch` gives the value the expression would have)", ok.name(), h.ty.name()),
                            format!("the fallback is everything after `catch`, `.{name}` included: to read `.{name}` of the result, write `(… catch fallback).{name}`"));
                        self.pop_scope(cx);
                        return (HExprKind::Int(0), Ty::Error);
                    }
                }
                let h = self.fit(h, &gives, e.span, || "`catch` gives the value the expression would have".into());
                Some(HHandler::Value(h))
            }
        };
        self.pop_scope(cx);
        match h {
            Some(h) if !ok.has_error() => (HExprKind::Catch { value: Box::new(v), bind: bound, handler: Box::new(h) }, gives),
            _ => (HExprKind::Int(0), Ty::Error),
        }
    }

    /// `if let x = optional { … } else { … }`
    pub(crate) fn if_let(&mut self, cx: &mut FnCx, name: &str, name_span: Span, value: &Expr, then: &ast::Block, els: Option<&ast::Block>) -> Option<HStmtKind> {
        let v = self.expr(cx, value, None);
        let inner = match &v.ty {
            Ty::Opt(t) => (**t).clone(),
            Ty::Error => Ty::Error,
            other => {
                self.err(value.span, format!("`if let` takes a `T?`; this is {}", other.name()), "use a plain `if`, or `x = …` to name it");
                Ty::Error
            }
        };
        if self.lookup(cx, name).is_some() {
            self.err(name_span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
        }
        cx.scopes.push(Vec::new());
        let local = self.declare(cx, name, name_span, inner, LocalKind::Pattern, false);
        let t = self.block(cx, then);
        self.pop_scope(cx);
        let e = els.map(|b| self.block(cx, b));
        if v.ty.has_error() || !matches!(v.ty, Ty::Opt(_)) {
            return None;
        }
        Some(HStmtKind::IfLet { local, value: v, then: t, els: e })
    }
}

fn inner_opt(t: &Ty) -> Option<&Ty> {
    match t {
        Ty::Opt(i) => Some(i),
        _ => None,
    }
}

/// A `match` with an arm written as a `{ … }` block, which may end without a value.
pub(crate) fn has_block_arm(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Match { arms, .. } if arms.iter().any(|a| matches!(a.body, ast::ArmBody::Block(_))))
}

impl Checker<'_> {
    pub(crate) fn block_arms_give_nothing(&mut self, span: Span) {
        self.err(
            span,
            "this `match` gives no value, so it can't be the `catch` handler's value",
            "a `{ … }` arm gives its last line: end each with the value it gives, or leave with `return`, `fail`, `break` or `continue`",
        );
    }
}

/// A `catch` handler that leaves instead of giving a value: `panic(…)`,
/// or a `match` whose every arm leaves (`return`, `fail`, `break` or
/// `continue`).
pub(crate) fn leaves(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Call { name, .. } => name == "panic",
        ExprKind::Match { .. } => block_leaves(&[Stmt { kind: StmtKind::Expr(e.clone()), span: e.span }]),
        _ => false,
    }
}

/// `-> T ` for a function's result as written in a help, with a function
/// type in parentheses, so a `fails` after it is the function's own.
fn result_text(ret: &Ty) -> String {
    match ret {
        Ty::Unit => String::new(),
        Ty::Fn(..) => format!("-> ({}) ", ret.name()),
        _ => format!("-> {} ", ret.name()),
    }
}

/// A function type whose result fails, `fn(int) -> int fails E`, as its
/// type without the errors and the errors: what `-> fn(int) -> int fails E`
/// says, when `fails E` was meant for the function giving it.
fn misplaced_fails(t: &Ty) -> Option<(Ty, &Vec<Ty>)> {
    let Ty::Fn(ps, r) = t else { return None };
    let Ty::Fail(ok, errs) = &**r else { return None };
    Some((Ty::Fn(ps.clone(), ok.clone()), errs))
}

/// Whether `none` is written as a value `e` may give.
fn may_be_none(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::None => true,
        ExprKind::IfElse(_, a, b) => may_be_none(a) || may_be_none(b),
        ExprKind::Match { arms, .. } => arms.iter().any(|a| match &a.body {
            ast::ArmBody::Expr(e) => may_be_none(e),
            ast::ArmBody::Block(b) => matching::block_value(b).is_some_and(may_be_none),
        }),
        _ => false,
    }
}
