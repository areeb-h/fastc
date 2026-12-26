//! Functions as arguments (ADR 0007): lambdas, `it`, named functions, and
//! the array builtins that take them.
//!
//! A lambda only ever appears as an argument. Its parameters and the locals
//! its body declares are numbered after everything around it, so the
//! locals below its first one are the ones it reads from outside, which it
//! can't change.

use super::*;

/// What a function-typed argument turned out to be.
pub(crate) enum FnArg {
    Lambda(HLambda),
    /// A parameter of function type, passed on.
    Param(LocalId),
}

impl Checker<'_> {
    /// An argument for a parameter of type `fn(params) -> ret`. `ret` is
    /// None when the callee takes whatever the function gives (`map`).
    pub(crate) fn fn_arg(&mut self, cx: &mut FnCx, arg: &Expr, params: &[Ty], ret: Option<&Ty>, what: &str) -> Option<FnArg> {
        let n = params.len();
        let s = if n == 1 { "" } else { "s" };
        if let Some((idx, name)) = self.fn_named(cx, arg) {
            return self.named_fn(cx, idx, &name, arg.span, params, ret, what);
        }
        match &arg.kind {
            ExprKind::Lambda { params: names, types, body } => {
                if names.len() != n {
                    self.err(arg.span, format!("{what} takes a function of {n} parameter{s}, but this one has {}", names.len()), "");
                    return None;
                }
                if !self.lambda_types_fit(names, types, params, what) {
                    return None;
                }
                Some(FnArg::Lambda(self.lambda(cx, names, params, body, ret)))
            }
            ExprKind::Name(name) if self.lookup(cx, name).is_some_and(|id| matches!(cx.locals[id].ty, Ty::Fn(..))) => {
                let id = self.lookup(cx, name).unwrap();
                cx.locals[id].used = true;
                let ty = cx.locals[id].ty.clone();
                let Ty::Fn(_, r) = ty.clone() else { unreachable!() };
                let want = Ty::Fn(params.to_vec(), Box::new(ret.cloned().unwrap_or(*r)));
                if !ty.fn_fits(&want) {
                    self.err(arg.span, format!("expected {}, found {}", want.name(), ty.name()), "");
                    return None;
                }
                if ty == want && self.specialized_param(cx, id) {
                    return Some(FnArg::Param(id));
                }
                // A function value passed on is called through: `x => f(x)`.
                Some(self.call_through(cx, id, &ty))
            }
            _ if n == 1 && self.names_it(arg.span) => self.implicit_it(cx, arg, &params[0], ret, what),
            _ => {
                let want = ret.map(|r| Ty::Fn(params.to_vec(), Box::new(r.clone())));
                let v = self.expr(cx, arg, want.as_ref());
                match &v.ty {
                    Ty::Fn(ps, r) if ps.as_slice() == params && ret.is_none_or(|t| t == &**r) => Some(self.hoist(cx, v)),
                    t if t.has_error() => None,
                    t if n == 1 => {
                        self.not_a_function(arg.span, what, t);
                        None
                    }
                    _ => {
                        self.err(arg.span, format!("{what} takes a function of {n} parameters"), "name them: `(a, b) => …`");
                        None
                    }
                }
            }
        }
    }

    fn lambda(&mut self, cx: &mut FnCx, names: &[(String, Span)], params: &[Ty], body: &Expr, ret: Option<&Ty>) -> HLambda {
        let start = cx.locals.len();
        let ids = self.lambda_params(cx, names, params);
        let at = At { line: self.line(body.span), home: cx.index };
        let body = self.lambda_body(cx, start, body, ret);
        self.pop_scope(cx);
        HLambda { params: ids, body, at }
    }

    /// A lambda's parameters, declared in a new scope.
    fn lambda_params(&mut self, cx: &mut FnCx, names: &[(String, Span)], params: &[Ty]) -> Vec<LocalId> {
        cx.scopes.push(Vec::new());
        let mut ids = Vec::new();
        for ((name, span), ty) in names.iter().zip(params) {
            if self.lookup(cx, name).is_some() {
                self.err(*span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
            }
            ids.push(self.declare(cx, name, *span, ty.clone(), LocalKind::Param, false));
        }
        ids
    }

    /// A lambda whose errors decide a type parameter, as for
    /// `f: fn(int) -> T fails E` in `apply(2, n => three(n)?)`: its body
    /// may fail with any error, and its type lists those it does. None
    /// when `e` isn't a lambda taking `params`.
    pub(crate) fn open_lambda(&mut self, cx: &mut FnCx, e: &Expr, params: &[Ty]) -> Option<HExpr> {
        let ExprKind::Lambda { params: names, types, body } = &e.kind else { return None };
        if names.len() != params.len() {
            return None;
        }
        if !self.lambda_types_fit(names, types, params, "this call") {
            return Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
        }
        let start = cx.locals.len();
        let ids = self.lambda_params(cx, names, params);
        cx.lambdas.push(start);
        cx.lambda_errs.push(Some(LambdaErrs { errs: Vec::new(), open: true }));
        let loops = std::mem::replace(&mut cx.loops, 0);
        let v = self.expr(cx, body, None);
        cx.loops = loops;
        cx.lambdas.pop();
        // `expr` refuses a failing value, so the body's errors are those
        // its `?` and `fail` added, kept in order by `allow_error`.
        let errs = cx.lambda_errs.pop().flatten().map(|l| l.errs).unwrap_or_default();
        self.pop_scope(cx);
        let ret = if errs.is_empty() { v.ty.clone() } else { Ty::Fail(Box::new(v.ty.clone()), errs) };
        let ty = Ty::Fn(params.to_vec(), Box::new(ret));
        let l = HLambda { params: ids, body: v, at: At { line: self.line(body.span), home: cx.index } };
        Some(HExpr { kind: HExprKind::MakeFn(Box::new(l), FnSite { span: e.span, module: self.current_module }), ty })
    }

    /// A lambda's typed parameters (ADR 0116), resolved: one entry per
    /// parameter, None where it has no type.
    pub(crate) fn lambda_types(&mut self, types: &[Option<ast::TypeExpr>]) -> Vec<Option<Ty>> {
        types.iter().map(|t| t.as_ref().map(|t| self.lambda_param_type(t))).collect()
    }

    /// A lambda parameter's written type. A block is refused: the lambda
    /// would be a function value taking one (ADR 0067 O6).
    fn lambda_param_type(&mut self, t: &ast::TypeExpr) -> Ty {
        let ty = self.resolve_value_type(t);
        if matches!(ty, Ty::Block(_)) {
            self.err(t.span(), format!("a lambda can't take a block: {}", block::FN_VALUE_BLOCK),
                "take the block in a named function, `fn f(b: Block[…]) -> …`, and call it directly");
            return Ty::Error;
        }
        ty
    }

    /// Does each typed parameter of a lambda have the type `params` gives
    /// it? Reports each that doesn't.
    fn lambda_types_fit(&mut self, names: &[(String, Span)], types: &[Option<ast::TypeExpr>], params: &[Ty], what: &str) -> bool {
        let mut ok = true;
        for (((name, _), t), want) in names.iter().zip(types).zip(params) {
            let Some(t) = t else { continue };
            let got = self.lambda_param_type(t);
            if got.has_error() || want.has_error() {
                ok &= !got.has_error();
                continue;
            }
            if got != *want {
                self.err(t.span(), format!("the lambda's parameter `{name}` is declared {}, but {what} gives it {}", got.name(), want.name()),
                    format!("declare it `{name}: {}`, or leave the type out", want.name()));
                ok = false;
            }
        }
        ok
    }

    /// `(i: int, j: int) => body` where no function type is expected
    /// (ADR 0116): its parameters' types are written, and its result is
    /// its body's. None when some parameter has no type.
    pub(crate) fn typed_lambda_value(&mut self, cx: &mut FnCx, e: &Expr) -> Option<HExpr> {
        let ExprKind::Lambda { types, .. } = &e.kind else { return None };
        if types.is_empty() || types.iter().any(Option::is_none) {
            return None;
        }
        let params: Vec<Ty> = self.lambda_types(types).into_iter().map(|t| t.expect("typed")).collect();
        if params.iter().any(Ty::has_error) {
            return Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
        }
        let v = self.open_lambda(cx, e, &params)?;
        if matches!(&v.ty, Ty::Fn(_, r) if r.has_error()) {
            return Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
        }
        if let Some(verb) = block::block_in_fn_value(&v.ty) {
            self.err(e.span, format!("a lambda can't {verb} a block: {}", block::FN_VALUE_BLOCK),
                "allocate the block where it is used, or in a named function called directly");
            return Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
        }
        Some(v)
    }

    /// Whether the text at `span` has the word `it`; without it, a
    /// function argument that isn't a lambda is a computed function.
    fn names_it(&self, span: Span) -> bool {
        let text = self.files[self.current_module].text.get(span.start as usize..span.end as usize).unwrap_or("it");
        text.split(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '_').any(|w| w == "it")
    }

    fn not_a_function(&mut self, span: Span, what: &str, ty: &Ty) {
        self.err(span, format!("{what} takes a function, not {}", ty.name()), "like `x => x * 2`, or `it` for the value: `it * 2`");
    }

    /// `xs.filter(it > 0)`: an argument that names `it` is a function of it.
    fn implicit_it(&mut self, cx: &mut FnCx, arg: &Expr, param: &Ty, ret: Option<&Ty>, what: &str) -> Option<FnArg> {
        if self.lookup(cx, "it").is_some() {
            self.err(arg.span, "`it` already names an outer lambda's value", "name this one's parameter: `x => …`");
            return None;
        }
        let start = cx.locals.len();
        cx.scopes.push(Vec::new());
        let it = self.declare(cx, "it", arg.span, param.clone(), LocalKind::Param, false);
        let full = ret;
        let (ret, errs) = lambda_result(ret);
        cx.lambdas.push(start);
        cx.lambda_errs.push(errs);
        let loops = std::mem::replace(&mut cx.loops, 0);
        let body = self.expr(cx, arg, ret);
        cx.loops = loops;
        cx.lambdas.pop();
        cx.lambda_errs.pop();
        let used = cx.locals[it].used;
        self.pop_scope(cx);
        if !used {
            if let Ty::Fn(ps, r) = &body.ty {
                if ps.as_slice() == std::slice::from_ref(param) && full.is_none_or(|t| t == &**r) {
                    return Some(self.hoist(cx, body));
                }
            }
            if !body.ty.has_error() {
                self.not_a_function(arg.span, what, &body.ty);
            }
            return None;
        }
        let body = match ret {
            Some(t) => self.fit(body, t, arg.span, || "the function's result".into()),
            None => body,
        };
        Some(FnArg::Lambda(HLambda { params: vec![it], body, at: At { line: self.line(arg.span), home: cx.index } }))
    }

    /// A function value computed by an expression and passed to a function
    /// parameter: computed once, before the call, and called through.
    fn hoist(&mut self, cx: &mut FnCx, value: HExpr) -> FnArg {
        let ty = value.ty.clone();
        let tmp = self.hidden(cx, "fn", ty.clone());
        cx.hoisted.push((tmp, value));
        self.call_through(cx, tmp, &ty)
    }

    /// A function argument or receiver already checked as a value, because
    /// its type decides a type parameter (`ap(math.sqrt, 4.0)`), as the
    /// call takes it. `name` is what it's written as, when it has a name.
    pub(crate) fn fn_value_arg(&mut self, cx: &mut FnCx, v: HExpr, name: Option<&str>, span: Span, what: &str) -> HExpr {
        let ty = v.ty.clone();
        let Ty::Fn(_, r) = &ty else { return v };
        if ty.has_error() {
            return v;
        }
        if let Ty::Fail(_, errs) = &**r {
            let (it, call) = name.map_or(("this function".to_string(), "f"), |n| (format!("`{n}`"), n));
            self.err(span, format!("{it} can fail, so it can't be passed to {what}"),
                format!("pass a lambda that handles the error: `x => {call}(x) catch …`, or take a failing function type: `fn(…) -> … fails {}`", Ty::Errs(errs.clone()).name()));
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        // `x => f(x)` for a named function captures nothing.
        let plain = |l: &HLambda| matches!(&l.body.kind, HExprKind::Call(_, args) if args.len() == l.params.len()
            && args.iter().zip(&l.params).all(|(a, p)| matches!(a.kind, HExprKind::Local(id) if id == *p)));
        let arg = match v.kind {
            HExprKind::Local(id) if self.specialized_param(cx, id) => FnArg::Param(id),
            HExprKind::Local(id) => self.call_through(cx, id, &ty),
            HExprKind::MakeFn(l, _) if plain(&l) => FnArg::Lambda(*l),
            kind => self.hoist(cx, HExpr { kind, ty: ty.clone() }),
        };
        match arg {
            FnArg::Lambda(l) => HExpr { kind: HExprKind::Lambda(Box::new(l)), ty },
            FnArg::Param(f) => HExpr { kind: HExprKind::Local(f), ty },
        }
    }

    /// `x => f(x)`, where local `f` holds a function value.
    fn call_through(&mut self, cx: &mut FnCx, f: LocalId, ty: &Ty) -> FnArg {
        let Ty::Fn(ps, r) = ty else { unreachable!("a function value") };
        let ids: Vec<LocalId> = ps.iter().map(|t| self.hidden(cx, "arg", t.clone())).collect();
        let args = ids.iter().zip(ps).map(|(&id, t)| HExpr { kind: HExprKind::Local(id), ty: t.clone() }).collect();
        let callee = HExpr { kind: HExprKind::Local(f), ty: ty.clone() };
        FnArg::Lambda(HLambda { params: ids, body: HExpr { kind: HExprKind::CallFn(Box::new(callee), args), ty: (**r).clone() }, at: At::NONE })
    }

    fn lambda_body(&mut self, cx: &mut FnCx, start: LocalId, body: &Expr, ret: Option<&Ty>) -> HExpr {
        let (ret, errs) = lambda_result(ret);
        cx.lambdas.push(start);
        cx.lambda_errs.push(errs);
        let loops = std::mem::replace(&mut cx.loops, 0);
        let v = self.expr(cx, body, ret);
        let v = match ret {
            Some(t) => self.fit(v, t, body.span, || "the function's result".into()),
            None => v,
        };
        cx.loops = loops;
        cx.lambdas.pop();
        cx.lambda_errs.pop();
        v
    }

    /// `v`, a function value that fails with fewer errors than `want` or
    /// none, made into a `want`: computed once, and called through.
    pub(crate) fn widen_fn(&mut self, cx: &mut FnCx, v: HExpr, want: &Ty, span: Span) -> HExpr {
        let FnArg::Lambda(mut l) = self.hoist(cx, v) else { unreachable!("a call through a value") };
        l.body = passed_on(l.body);
        HExpr { kind: HExprKind::MakeFn(Box::new(l), FnSite { span, module: self.current_module }), ty: want.clone() }
    }

    /// A function value where `expected` is a function type: a lambda, a
    /// named function, or a specialized parameter (ADR 0008). None when
    /// `e` is none of these, and is checked as an ordinary expression.
    pub(crate) fn make_fn(&mut self, cx: &mut FnCx, e: &Expr, params: &[Ty], ret: &Ty) -> Option<HExpr> {
        let ty = Ty::Fn(params.to_vec(), Box::new(ret.clone()));
        let what = ty.name();
        let named = self.fn_named(cx, e);
        let lambda = match &e.kind {
            _ if named.is_some() => {
                let (idx, name) = named?;
                self.named_fn(cx, idx, &name, e.span, params, Some(ret), &what)
            }
            ExprKind::Lambda { .. } => self.fn_arg(cx, e, params, Some(ret), &what),
            ExprKind::Name(name) => match self.lookup(cx, name) {
                Some(id) if self.specialized_param(cx, id) => self.fn_arg(cx, e, params, Some(ret), &what),
                _ => return None,
            },
            _ => return None,
        };
        Some(match lambda {
            Some(l) => {
                let l = self.as_lambda(cx, l);
                HExpr { kind: HExprKind::MakeFn(Box::new(l), FnSite { span: e.span, module: self.current_module }), ty }
            }
            None => HExpr { kind: HExprKind::Int(0), ty: Ty::Error },
        })
    }

    /// The function `e` names: `area`, or `shapes.area` of an imported
    /// module (ADR 0133), with the name as written.
    pub(crate) fn fn_named(&self, cx: &FnCx, e: &Expr) -> Option<(usize, String)> {
        match &e.kind {
            ExprKind::Name(name) if self.lookup(cx, name).is_none() => self.fn_index.get(name).map(|&i| (i, name.clone())),
            ExprKind::Field { base, name, .. } => match &base.kind {
                ExprKind::Name(alias) if self.lookup(cx, alias).is_none() => {
                    self.modules.get(alias)?.fns.get(name).map(|&i| (i, format!("{alias}.{name}")))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// A generic function, or a name several functions share, isn't a
    /// function value: reports that, and says so.
    fn refuse_fn_value(&mut self, idx: usize, name: &str, span: Span) -> bool {
        // The compiler writes these calls from their arguments, so there is
        // no one function to give.
        let written = self.log_level(idx).is_some() || self.is_known(idx, crate::builtins::Known::OpenApi) || self.memory_fn(idx).is_some()
            || self.scratch_fn(idx).is_some() || self.task_fn(idx).is_some() || self.par_fn(idx).is_some();
        if written {
            self.err(span, format!("`{name}` is written by the compiler where it's called, so it can't be a function value"), format!("call `{name}` directly, in a lambda if one is needed"));
            return true;
        }
        if self.overloads.contains_key(&idx) {
            self.err(span, format!("`{name}` is a function for each of {}, so it can't be one function value", self.overload_types(idx, "and")),
                format!("wrap it in a lambda, which chooses by the argument: `x => {name}(x)`"));
            return true;
        }
        if !self.sigs[idx].generics.is_empty() {
            self.err(span, format!("`{name}` is generic, so it can't be a function value yet"), format!("wrap it in a lambda, which fixes its types: `x => {name}(x)`"));
            return true;
        }
        let ps = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
        let fn_ty = Ty::Fn(ps, Box::new(self.sigs[idx].ret.clone()));
        if let Some(verb) = block::block_in_fn_value(&fn_ty) {
            let verb = if verb == "take" { "takes" } else { "gives" };
            self.err(span, format!("`{name}` {verb} a block, so it can't be a function value: {}", block::FN_VALUE_BLOCK), format!("call `{name}` directly"));
            return true;
        }
        if self.sigs[idx].muts.contains(&true) {
            self.err(span, format!("`{name}` changes a `mut` parameter, so it can't be a function value"),
                format!("call `{name}` directly, with a `mut` variable"));
            return true;
        }
        false
    }

    /// A named function used as a value with no expected type: `f = double`.
    pub(crate) fn named_fn_value(&mut self, cx: &mut FnCx, idx: usize, name: &str, span: Span) -> HExpr {
        let err = HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        if self.refuse_fn_value(idx, name, span) {
            return err;
        }
        let params: Vec<Ty> = self.sigs[idx].params.iter().map(|(_, t)| t.clone()).collect();
        // A function that can fail gives a failing function type (ADR 0054).
        let ret = self.call_ty(idx);
        let ty = Ty::Fn(params.clone(), Box::new(ret.clone()));
        let Some(l) = self.named_fn(cx, idx, name, span, &params, Some(&ret), &ty.name()) else { return err };
        let l = self.as_lambda(cx, l);
        HExpr { kind: HExprKind::MakeFn(Box::new(l), FnSite { span, module: self.current_module }), ty }
    }

    /// A named function passed as an argument: `p => f(p)`.
    #[allow(clippy::too_many_arguments)]
    fn named_fn(&mut self, cx: &mut FnCx, idx: usize, name: &str, span: Span, params: &[Ty], ret: Option<&Ty>, what: &str) -> Option<FnArg> {
        if self.refuse_fn_value(idx, name, span) {
            return None;
        }
        let sig = &self.sigs[idx];
        let ps: Vec<Ty> = sig.params.iter().map(|(_, t)| t.clone()).collect();
        let errs = sig.errs.clone();
        let full = self.call_ty(idx);
        let (want_ok, want_errs) = lambda_result(ret);
        if let Some(errs) = &errs {
            match &want_errs {
                None => {
                    self.err(span, format!("`{name}` can fail, so it can't be passed to {what}"),
                        format!("pass a lambda that handles the error: `x => {name}(x) catch …`, or take a failing function type: `fn(…) -> … fails {}`", Ty::Errs(errs.clone()).name()));
                    return None;
                }
                Some(listed) if !errs.iter().all(|e| listed.errs.contains(e)) => {
                    let extra: Vec<Ty> = errs.iter().filter(|e| !listed.errs.contains(e)).cloned().collect();
                    self.err(span, format!("`{name}` can fail with {}, which {what} doesn't list", Ty::Errs(extra).name()), "");
                    return None;
                }
                Some(_) => {}
            }
        }
        if ps.iter().any(|t| matches!(t, Ty::Fn(..))) {
            self.err(span, format!("`{name}` takes a function, so it can't be passed as one"), "");
            return None;
        }
        if ps != params || want_ok.is_some_and(|t| *t != self.sigs[idx].ret) {
            let want = Ty::Fn(params.to_vec(), Box::new(ret.cloned().unwrap_or_else(|| full.clone())));
            self.err(span, format!("expected {}, found `{name}`: {}", want.name(), Ty::Fn(ps, Box::new(full)).name()), "");
            return None;
        }
        let ids: Vec<LocalId> = params.iter().map(|t| self.hidden(cx, "arg", t.clone())).collect();
        let args = ids.iter().zip(params).map(|(&id, t)| HExpr { kind: HExprKind::Local(id), ty: t.clone() }).collect();
        let body = passed_on(HExpr { kind: HExprKind::Call(idx, args), ty: full });
        Some(FnArg::Lambda(HLambda { params: ids, body, at: At::NONE }))
    }

    /// A function argument as a lambda: a parameter passed on becomes
    /// `p => f(p)`.
    fn as_lambda(&mut self, cx: &mut FnCx, a: FnArg) -> HLambda {
        match a {
            FnArg::Lambda(l) => l,
            FnArg::Param(f) => {
                let Ty::Fn(ps, r) = cx.locals[f].ty.clone() else { unreachable!() };
                let ids: Vec<LocalId> = ps.iter().map(|t| self.hidden(cx, "arg", t.clone())).collect();
                let args = ids.iter().zip(&ps).map(|(&id, t)| HExpr { kind: HExprKind::Local(id), ty: t.clone() }).collect();
                HLambda { params: ids, body: HExpr { kind: HExprKind::CallParam(f, args), ty: *r }, at: At::NONE }
            }
        }
    }

    /// An argument for parameter type `p` of a user function.
    pub(crate) fn arg_for(&mut self, cx: &mut FnCx, a: &Expr, p: &Ty, what: impl Fn() -> String) -> HExpr {
        // A failing function type is passed as a value (ADR 0054).
        let (ps, r) = match p {
            Ty::Fn(ps, r) if p.is_specialized_fn() => (ps, r),
            _ => {
                let v = self.expr(cx, a, Some(p));
                return self.fit(v, p, a.span, what);
            }
        };
        match self.fn_arg(cx, a, ps, Some(r), &what()) {
            Some(FnArg::Lambda(l)) => HExpr { kind: HExprKind::Lambda(Box::new(l)), ty: p.clone() },
            Some(FnArg::Param(f)) => HExpr { kind: HExprKind::Local(f), ty: p.clone() },
            None => HExpr { kind: HExprKind::Int(0), ty: Ty::Error },
        }
    }

    /// `f(args)` where `f` is a parameter of function type.
    pub(crate) fn call_param(&mut self, cx: &mut FnCx, f: LocalId, args: &[&Expr], span: Span) -> (HExprKind, Ty) {
        cx.locals[f].used = true;
        let name = cx.locals[f].name.clone();
        let Ty::Fn(ps, r) = cx.locals[f].ty.clone() else { unreachable!() };
        if args.len() != ps.len() {
            self.err(span, format!("`{name}` takes {} argument(s), but {} were given", ps.len(), args.len()), "");
            return (HExprKind::Int(0), Ty::Error);
        }
        let mut hargs = Vec::new();
        for (i, (a, p)) in args.iter().zip(&ps).enumerate() {
            let v = self.expr(cx, a, Some(p));
            hargs.push(self.fit(v, p, a.span, || format!("argument {} of `{name}`", i + 1)));
        }
        (HExprKind::CallParam(f, hargs), *r)
    }

    /// Is `id` a function-typed parameter of the function being checked,
    /// whose calls are specialized (ADR 0007)? Its parameters are its first
    /// locals. Every other function-typed local holds a function value
    /// (ADR 0008).
    pub(crate) fn specialized_param(&self, cx: &FnCx, id: LocalId) -> bool {
        id < self.sigs[cx.index].params.len() && cx.locals[id].ty.is_specialized_fn()
    }

    /// `f(args)` where `f` is a function value; `what` names it for errors.
    pub(crate) fn call_value(&mut self, cx: &mut FnCx, f: HExpr, what: &str, args: &[&Expr], span: Span) -> (HExprKind, Ty) {
        let Ty::Fn(ps, r) = f.ty.clone() else { unreachable!("a function value") };
        if args.len() != ps.len() {
            self.err(span, format!("{what} takes {} argument(s), but {} were given", ps.len(), args.len()), "");
            return (HExprKind::Int(0), Ty::Error);
        }
        let mut hargs = Vec::new();
        // Arguments are values, functions included: a call through a value
        // isn't specialized.
        for (i, (a, p)) in args.iter().zip(&ps).enumerate() {
            let v = self.expr(cx, a, Some(p));
            hargs.push(self.fit(v, p, a.span, || format!("argument {} of {what}", i + 1)));
        }
        (HExprKind::CallFn(Box::new(f), hargs), *r)
    }

    /// Is `id` a variable from outside the lambda being checked?
    pub(crate) fn captured(&self, cx: &FnCx, id: LocalId) -> bool {
        cx.lambdas.last().is_some_and(|&start| id < start)
    }

    pub(crate) fn captured_err(&mut self, cx: &FnCx, id: LocalId, span: Span, name: &str) {
        // A std.par worker's captures (ADR 0117 section 4.2).
        if cx.par_lambdas.iter().any(|&s| id < s) {
            self.err(span, format!("a `par` worker can't change `{name}`: workers run at once"),
                "return the values and combine them with `par.reduce`");
            return;
        }
        self.err(span, format!("a lambda can't change `{name}`"), "a lambda only reads the variables around it; use a loop to change one");
    }

    /// The array builtins that take a function: `xs.map(…)` and the rest.
    pub(crate) fn each(&mut self, cx: &mut FnCx, mut arr: HExpr, elem: &Ty, name: &str, args: &[Expr], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let (op, takes) = each_operation(name).expect("registered array method");
        if args.len() != takes {
            let help = match op {
                Each::Reduce => "`xs.reduce(start, (acc, x) => …)`",
                _ => "",
            };
            self.err(span, format!("`.{name}()` takes {}", if takes == 1 { "a function" } else { "a starting value and a function" }), help);
            return err;
        }
        let what = format!("`.{name}()`");
        let mut init = if op == Each::Reduce { Some(self.expr(cx, &args[0], None)) } else { None };
        if init.as_ref().is_some_and(|i| i.ty.has_error()) {
            return err;
        }
        let (params, ret) = match (&op, &init) {
            (Each::Reduce, Some(i)) => (vec![i.ty.clone(), elem.clone()], Some(i.ty.clone())),
            (Each::Map | Each::SortBy, _) => (vec![elem.clone()], None),
            _ => (vec![elem.clone()], Some(Ty::Bool)),
        };
        let mark = cx.hoisted.len();
        let Some(f) = self.fn_arg(cx, &args[takes - 1], &params, ret.as_ref(), &what) else { return err };
        if cx.hoisted.len() > mark {
            // A computed function is bound before the loop, so the array
            // and the starting value, written before it, are too.
            let computed = cx.hoisted.split_off(mark);
            for v in std::iter::once(&mut arr).chain(init.as_mut()) {
                if args::steady(cx, v) {
                    continue;
                }
                let local = self.hidden(cx, "arg", v.ty.clone());
                let bound = HExpr { kind: HExprKind::Local(local), ty: v.ty.clone() };
                cx.hoisted.push((local, std::mem::replace(v, bound)));
            }
            cx.hoisted.extend(computed);
        }
        let lambda = self.as_lambda(cx, f);
        let got = lambda.body.ty.clone();
        if got.has_error() {
            return err;
        }
        let ty = match op {
            Each::Map if got == Ty::Unit => {
                self.err(args[0].span, "`.map()` needs a value from its function", "for a side effect on each element, use a `for` loop");
                return err;
            }
            Each::Map => Ty::Array(Box::new(got)),
            Each::SortBy if !got.ordered_in(&self.types) => {
                self.err(args[0].span, format!("`.sort_by()` needs a key that can be compared with `<`, not {}", got.name()), "ints, floats, decimals, strs and tuples of them can be compared");
                return err;
            }
            Each::Filter | Each::SortBy => arr.ty.clone(),
            Each::Reduce => got,
            Each::Any | Each::All => Ty::Bool,
            Each::Find => Ty::Opt(Box::new(elem.clone())),
        };
        (HExprKind::Each { op, arr: Box::new(arr), init: init.map(Box::new), lambda: Box::new(lambda) }, ty)
    }
}

/// For a lambda made for function type result `ret`: the value its body
/// gives, and the errors it may fail with when `ret` is a failing result.
fn lambda_result(ret: Option<&Ty>) -> (Option<&Ty>, Option<LambdaErrs>) {
    match ret {
        Some(Ty::Fail(ok, errs)) => (Some(&**ok), Some(LambdaErrs { errs: errs.clone(), open: false })),
        other => (other, None),
    }
}

/// A call's result as a failing lambda's body: its errors are passed on,
/// as `?` does, to the dispatch function the lambda becomes part of.
pub(crate) fn passed_on(body: HExpr) -> HExpr {
    match &body.ty {
        Ty::Fail(ok, _) => HExpr { ty: (**ok).clone(), kind: HExprKind::Try(Box::new(body)) },
        _ => body,
    }
}

/// The array methods that take a function.
pub(crate) const EACH_METHODS: [&str; 7] = ["all", "any", "filter", "find", "map", "reduce", "sort_by"];

fn each_operation(name: &str) -> Option<(Each, usize)> {
    Some(match name {
        "map" => (Each::Map, 1),
        "filter" => (Each::Filter, 1),
        "reduce" => (Each::Reduce, 2),
        "any" => (Each::Any, 1),
        "all" => (Each::All, 1),
        "find" => (Each::Find, 1),
        "sort_by" => (Each::SortBy, 1),
        _ => return None,
    })
}

/// Symbolic signatures: U and A are inferred, K must be orderable.
pub fn each_signature(name: &str, elem: &Ty) -> Option<(String, String, &'static str)> {
    let (op, _) = each_operation(name)?;
    let t = elem.name();
    let array = format!("[{t}]");
    Some(match op {
        Each::Map => (format!("transform: fn({t}) -> U"), "[U]".into(), "it"),
        Each::Reduce => (format!("start: A, combine: fn(A, {t}) -> A"), "A".into(), "0, (acc, item) => acc + 1"),
        Each::SortBy => (format!("key: fn({t}) -> K"), array, "if it == it then 0 else 1"),
        Each::Filter => (format!("predicate: fn({t}) -> bool"), array, "it == it"),
        Each::Any | Each::All => (format!("predicate: fn({t}) -> bool"), "bool".into(), "it == it"),
        Each::Find => (format!("predicate: fn({t}) -> bool"), format!("{t}?"), "it == it"),
    })
}
