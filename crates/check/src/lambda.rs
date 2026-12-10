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
        match &arg.kind {
            ExprKind::Lambda { params: names, body } => {
                if names.len() != n {
                    self.err(arg.span, format!("{what} takes a function of {n} parameter{s}, but this one has {}", names.len()), "");
                    return None;
                }
                Some(FnArg::Lambda(self.lambda(cx, names, params, body, ret)))
            }
            ExprKind::Name(name) if self.lookup(cx, name).is_some_and(|id| matches!(cx.locals[id].ty, Ty::Fn(..))) => {
                let id = self.lookup(cx, name).unwrap();
                cx.locals[id].used = true;
                let Ty::Fn(ps, r) = cx.locals[id].ty.clone() else { unreachable!() };
                if ps != params || ret.is_some_and(|t| *t != *r) {
                    let want = Ty::Fn(params.to_vec(), Box::new(ret.cloned().unwrap_or(*r)));
                    self.err(arg.span, format!("expected {}, found {}", want.name(), cx.locals[id].ty.name()), "");
                    return None;
                }
                Some(FnArg::Param(id))
            }
            ExprKind::Name(name) if self.lookup(cx, name).is_none() && self.fn_index.contains_key(name) => self.named_fn(cx, name, arg.span, params, ret, what),
            _ if n == 1 => self.implicit_it(cx, arg, &params[0], ret, what),
            _ => {
                self.err(arg.span, format!("{what} takes a function of {n} parameters"), "name them: `(a, b) => …`");
                None
            }
        }
    }

    fn lambda(&mut self, cx: &mut FnCx, names: &[(String, Span)], params: &[Ty], body: &Expr, ret: Option<&Ty>) -> HLambda {
        let start = cx.locals.len();
        cx.scopes.push(Vec::new());
        let mut ids = Vec::new();
        for ((name, span), ty) in names.iter().zip(params) {
            if self.lookup(cx, name).is_some() {
                self.err(*span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
            }
            ids.push(self.declare(cx, name, *span, ty.clone(), LocalKind::Param, false));
        }
        let body = self.lambda_body(cx, start, body, ret);
        self.pop_scope(cx);
        HLambda { params: ids, body }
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
        let body = self.lambda_body(cx, start, arg, ret);
        let used = cx.locals[it].used;
        self.pop_scope(cx);
        if !used {
            if !body.ty.has_error() {
                self.err(arg.span, format!("{what} takes a function, not {}", body.ty.name()), "like `x => x * 2`, or `it` for the value: `it * 2`");
            }
            return None;
        }
        Some(FnArg::Lambda(HLambda { params: vec![it], body }))
    }

    fn lambda_body(&mut self, cx: &mut FnCx, start: LocalId, body: &Expr, ret: Option<&Ty>) -> HExpr {
        cx.lambdas.push(start);
        let loops = std::mem::replace(&mut cx.loops, 0);
        let v = self.expr(cx, body, ret);
        let v = match ret {
            Some(t) => self.fit(v, t, body.span, || "the function's result".into()),
            None => v,
        };
        cx.loops = loops;
        cx.lambdas.pop();
        v
    }

    /// A named function passed as an argument: `p => f(p)`.
    fn named_fn(&mut self, cx: &mut FnCx, name: &str, span: Span, params: &[Ty], ret: Option<&Ty>, what: &str) -> Option<FnArg> {
        let idx = self.fn_index[name];
        let sig = &self.sigs[idx];
        let ps: Vec<Ty> = sig.params.iter().map(|(_, t)| t.clone()).collect();
        let r = sig.ret.clone();
        if sig.errs.is_some() {
            self.err(span, format!("`{name}` can fail, so it can't be passed to {what}"), "pass a lambda that handles the error: `x => f(x) catch …`");
            return None;
        }
        if ps.iter().any(|t| matches!(t, Ty::Fn(..))) {
            self.err(span, format!("`{name}` takes a function, so it can't be passed as one"), "");
            return None;
        }
        if ps != params || ret.is_some_and(|t| *t != r) {
            let want = Ty::Fn(params.to_vec(), Box::new(ret.cloned().unwrap_or_else(|| r.clone())));
            self.err(span, format!("expected {}, found `{name}`: {}", want.name(), Ty::Fn(ps, Box::new(r)).name()), "");
            return None;
        }
        let ids: Vec<LocalId> = params.iter().map(|t| self.hidden(cx, "arg", t.clone())).collect();
        let args = ids.iter().zip(params).map(|(&id, t)| HExpr { kind: HExprKind::Local(id), ty: t.clone() }).collect();
        let body = HExpr { kind: HExprKind::Call(idx, args), ty: r };
        Some(FnArg::Lambda(HLambda { params: ids, body }))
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
                HLambda { params: ids, body: HExpr { kind: HExprKind::CallParam(f, args), ty: *r } }
            }
        }
    }

    /// An argument for parameter type `p` of a user function.
    pub(crate) fn arg_for(&mut self, cx: &mut FnCx, a: &Expr, p: &Ty, what: impl Fn() -> String) -> HExpr {
        let Ty::Fn(ps, r) = p else {
            let v = self.expr(cx, a, Some(p));
            return self.fit(v, p, a.span, what);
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

    /// Is `id` a variable from outside the lambda being checked?
    pub(crate) fn captured(&self, cx: &FnCx, id: LocalId) -> bool {
        cx.lambdas.last().is_some_and(|&start| id < start)
    }

    pub(crate) fn captured_err(&mut self, span: Span, name: &str) {
        self.err(span, format!("a lambda can't change `{name}`"), "a lambda only reads the variables around it; use a loop to change one");
    }

    /// The array builtins that take a function: `xs.map(…)` and the rest.
    pub(crate) fn each(&mut self, cx: &mut FnCx, arr: HExpr, elem: &Ty, name: &str, args: &[Expr], span: Span) -> (HExprKind, Ty) {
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
        let init = if op == Each::Reduce { Some(self.expr(cx, &args[0], None)) } else { None };
        if init.as_ref().is_some_and(|i| i.ty.has_error()) {
            return err;
        }
        let (params, ret) = match (&op, &init) {
            (Each::Reduce, Some(i)) => (vec![i.ty.clone(), elem.clone()], Some(i.ty.clone())),
            (Each::Map | Each::SortBy, _) => (vec![elem.clone()], None),
            _ => (vec![elem.clone()], Some(Ty::Bool)),
        };
        let Some(f) = self.fn_arg(cx, &args[takes - 1], &params, ret.as_ref(), &what) else { return err };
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
            Each::SortBy if !got.ordered() => {
                self.err(args[0].span, format!("`.sort_by()` needs a key that can be compared with `<`, not {}", got.name()), "ints, floats, strs and tuples of them can be compared");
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
