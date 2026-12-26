//! Arguments by position and by name, and defaults (ADR 0055).

use super::*;
use crate::builtins::{Known, KnownType};
use crate::lambda::FnArg;

/// `label: value` in a call.
pub(crate) struct Named<'e> {
    pub label: &'e str,
    pub span: Span,
    pub value: &'e Expr,
}

/// A call's arguments: by position, then by name; and the type its
/// result is expected to have, which can bind type parameters.
pub(crate) struct Args<'e> {
    pub positional: Vec<&'e Expr>,
    pub named: Vec<Named<'e>>,
    pub expected: Option<Ty>,
    /// Explicit type arguments, `f[int](…)` (ADR 0058), and where they're
    /// written.
    pub targs: Option<(Vec<Ty>, Span)>,
    /// The receiver is the call's first argument, written by position,
    /// as a call of functions sharing a name gives it (ADR 0058), not a
    /// value before a dot: messages count it as an argument.
    pub first: bool,
}

impl Checker<'_> {
    /// Calls function `idx`. `recv`, already checked, is the first
    /// argument of a method call (`x.f(a)`). Arguments are evaluated in the
    /// order written; a parameter left out takes its default.
    pub(crate) fn call_resolved(&mut self, cx: &mut FnCx, idx: usize, name: &str, recv: Option<HExpr>,
        given: &Args, span: Span) -> (HExprKind, Ty) {
        if self.is_known(idx, Known::OpenApi) {
            return self.openapi_call(cx, recv, given, span);
        }
        if let Some(level) = self.log_level(idx) {
            return self.log_call(cx, level, recv, given, span);
        }
        if let Some(k) = self.memory_fn(idx) {
            return self.memory_call(cx, k, recv, given, span);
        }
        if let Some(k) = self.scratch_fn(idx) {
            return self.scratch_call(cx, k, recv, given, span);
        }
        if let Some(k) = self.task_fn(idx) {
            return self.task_call(cx, k, recv, given, span);
        }
        if let Some(k) = self.par_fn(idx) {
            return self.par_call(cx, k, recv, given, span);
        }
        let mut recv = recv;
        if self.is_known(idx, Known::Reveal) {
            if let Some(read) = self.reveal_call(cx, idx, name, &mut recv, given, span) {
                return read;
            }
        }
        let (args, named) = (given.positional.as_slice(), given.named.as_slice());
        if let Some(copy) = self.viewer_copy(idx, given) {
            return self.call_resolved(cx, copy, name, recv, given, span);
        }
        if self.is_known(idx, Known::Through) {
            if let Some(checked) = self.through_call(cx, recv.as_ref(), given, span) {
                return checked;
            }
        }
        if self.is_known(idx, Known::SqlRows) && !std::mem::take(&mut self.rows_for) {
            self.err(span, "`rows` is only the iterable of a `for`",
                "write `for x in db.rows[Row](sql { … })? { … }`, or read every row at once with `all`");
        }
        self.check_http_literals(idx, given, recv.is_some(), span);
        let params = self.sigs[idx].params.clone();
        let generics = self.sigs[idx].generics.clone();
        let mut binding: Vec<Option<Ty>> = vec![None; generics.len()];
        if let Some((targs, at)) = &given.targs {
            if targs.len() != generics.len() {
                let help = if generics.is_empty() {
                    format!("`{name}` has no type parameters: remove the brackets")
                } else {
                    format!("its type parameters are {}", generics.iter().map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", "))
                };
                let wanted = match generics.len() { 0 => "no type arguments".to_string(), 1 => "1 type argument".to_string(), n => format!("{n} type arguments") };
                self.err(*at, format!("`{name}` takes {wanted}, not {}", targs.len()), help);
                for a in given.positional.iter() {
                    self.expr(cx, a, None);
                }
                for a in given.named.iter() {
                    self.expr(cx, a.value, None);
                }
                return (HExprKind::Int(0), Ty::Error);
            }
            // A parameter standing for errors takes only errors (ADR 0058
            // slice 4), as in a `fails` clause.
            let sig = &self.sigs[idx];
            let wrong = targs.iter().enumerate().find(|(i, t)| !crate::types::is_error_set(t)
                && (params.iter().any(|(_, p)| self.errors_param(p, *i)) || self.errors_param(&sig.ret, *i)
                    || sig.errs.iter().flatten().any(|e| matches!(e, Ty::Param(p) if p.index == *i))));
            if let Some((_, t)) = wrong {
                let t = t.clone();
                self.not_an_error(&t, *at);
                for a in given.positional.iter() {
                    self.expr(cx, a, None);
                }
                for a in given.named.iter() {
                    self.expr(cx, a.value, None);
                }
                return (HExprKind::Int(0), Ty::Error);
            }
            for (slot, t) in binding.iter_mut().zip(targs) {
                *slot = Some(t.clone());
            }
        }
        if let (Some(r), Some((_, p))) = (&recv, params.first()) {
            generic::unify(p, &r.ty, &mut binding);
        }
        let mut expected_used = generics.is_empty();
        let skip = usize::from(recv.is_some());
        // What messages count: the receiver too, when it was written as
        // the first argument.
        let (shown, method) = (usize::from(given.first), skip == 1 && !given.first);
        let mut slots: Vec<Option<usize>> = vec![None; params.len()];
        let mut ok = true;
        // Functions computed for a parameter of function type are bound
        // before the call: where each argument's start, and whose they are
        // (0 the receiver's, `k + 1` argument `k`'s).
        let mut computed: Vec<(usize, usize)> = vec![(cx.hoisted.len(), 0)];
        if let Some(r) = recv.take_if(|_| params.first().is_some_and(|(_, p)| p.is_specialized_fn())) {
            let v = self.fn_value_arg(cx, r, None, span, &format!("argument 1 of `{name}`"));
            ok = !v.ty.has_error();
            recv = Some(v);
        }
        if skip + args.len() > params.len() {
            self.err(span, count_message(name, params.len() - skip + shown, args.len() + shown, method), "");
            ok = false;
        } else {
            for k in 0..args.len() {
                slots[skip + k] = Some(k);
            }
        }
        for (n, a) in named.iter().enumerate() {
            match params.iter().position(|(p, _)| p == a.label) {
                Some(j) if j < skip && !given.first => {
                    self.err(a.span, format!("`{}` is the value before the dot", a.label), "");
                    ok = false;
                }
                Some(j) if j < skip || slots[j].is_some() => {
                    self.err(a.span, format!("`{}` is given twice", a.label), "give each argument once");
                    ok = false;
                }
                Some(j) => slots[j] = Some(args.len() + n),
                None => {
                    let names = params[skip - shown..].iter().map(|(p, _)| p.as_str());
                    let help = near_match(a.label, names.clone()).map(|m| format!("did you mean `{m}`?"))
                        .unwrap_or_else(|| format!("its parameters are {}", names.map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ")));
                    self.err(a.span, format!("`{name}` has no parameter `{}`", a.label), help);
                    ok = false;
                }
            }
        }
        let missing: Vec<usize> = (skip..params.len())
            .filter(|&j| slots[j].is_none() && !self.param_defaults.contains_key(&(idx, j))).collect();
        if ok && !missing.is_empty() {
            let has_defaults = (0..params.len()).any(|j| self.param_defaults.contains_key(&(idx, j)));
            if named.is_empty() && !has_defaults {
                self.err(span, count_message(name, params.len() - skip + shown, args.len() + shown, method), "");
            } else {
                let list = missing.iter().map(|&j| format!("`{}`", params[j].0)).collect::<Vec<_>>().join(", ");
                let add = missing.iter().map(|&j| format!("{}: …", params[j].0)).collect::<Vec<_>>().join(", ");
                self.err(span, format!("`{name}` needs {list}"), format!("add `{add}`"));
            }
            ok = false;
        }
        if !ok {
            for a in args {
                self.expr(cx, a, None);
            }
            for a in named {
                self.expr(cx, a.value, None);
            }
            return (HExprKind::Int(0), Ty::Error);
        }
        let sources: Vec<&Expr> = args.iter().copied().chain(named.iter().map(|a| a.value)).collect();
        let slot_of: Vec<usize> = (0..sources.len())
            .map(|k| slots.iter().position(|s| *s == Some(k)).expect("every argument has a slot")).collect();
        let mut checked: Vec<Option<HExpr>> = vec![None; sources.len()];
        let mut widened: Vec<usize> = Vec::new();
        for k in check_order(&sources, !generics.is_empty()) {
            let a = sources[k];
            let j = slot_of[k];
            computed.push((cx.hoisted.len(), k + 1));
            let (pname, pty) = &params[j];
            let what = if k < args.len() { format!("argument {} of `{name}`", j + 1) } else { format!("argument `{pname}` of `{name}`") };
            // A function value adds its errors to the set; a lambda is
            // checked against what the set already is.
            let lambda = matches!(a.kind, ExprKind::Lambda { .. });
            let open = match pty {
                Ty::Fn(ps, _) if generic::takes_error_set(pty) => !lambda || !ps.iter().any(|p| generic::unbound(p, &binding)),
                _ => false,
            };
            if open {
                // A lambda of another number of parameters can't be one.
                if let (ExprKind::Lambda { params: names, .. }, Ty::Fn(ps, _)) = (&a.kind, pty) {
                    if names.len() != ps.len() {
                        let n = ps.len();
                        let s = if n == 1 { "" } else { "s" };
                        self.err(a.span, format!("{what} takes a function of {n} parameter{s}, but this one has {}", names.len()), "");
                        ok = false;
                        checked[k] = Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
                        continue;
                    }
                }
                let v = match pty {
                    Ty::Fn(ps, _) if lambda => {
                        let ps: Vec<Ty> = ps.iter().map(|p| generic::subst(p, &binding)).collect();
                        self.open_lambda(cx, a, &ps)
                    }
                    _ => None,
                };
                let v = v.unwrap_or_else(|| self.expr(cx, a, None));
                if !generic::unify(pty, &v.ty, &mut binding) {
                    self.err(a.span, format!("{what} is {}, but it must be {}", v.ty.name(), generic::subst(pty, &binding).name()), "");
                    ok = false;
                }
                widened.push(k);
                checked[k] = Some(v);
                continue;
            }
            if generic::unbound(pty, &binding) && !expected_used {
                // The result's expected type can say what an argument can't.
                expected_used = true;
                self.bind_expected(idx, given.expected.as_ref(), &mut binding);
            }
            if !generic::unbound(pty, &binding) {
                let want = generic::subst(pty, &binding);
                checked[k] = Some(match pty {
                    // `x: T` holds a function as a value, whatever `T` is.
                    Ty::Param(_) => {
                        let v = self.expr(cx, a, Some(&want));
                        self.fit(v, &want, a.span, || what.clone())
                    }
                    _ => self.arg_for(cx, a, &want, || what.clone()),
                });
                continue;
            }
            if let Some(v) = self.lambda_binding(cx, a, pty, &mut binding, &what) {
                checked[k] = Some(v);
                continue;
            }
            let v = self.expr(cx, a, None);
            if !generic::unify(pty, &v.ty, &mut binding) {
                // Said once: the call is refused, so nothing more is
                // checked against it. The value fits the parameter alone
                // when what it disagrees with is another argument.
                let shared = generic::unify(pty, &v.ty, &mut vec![None; generics.len()]);
                let help = if shared { "the arguments that share a type parameter must have the same type" } else { "" };
                self.err(a.span, format!("{what} is {}, but it must be {}", v.ty.name(), generic::subst(pty, &binding).name()), help);
                ok = false;
                checked[k] = Some(v);
                continue;
            }
            let want = generic::subst(pty, &binding);
            let v = self.fit(v, &want, a.span, || what.clone());
            if pty.is_specialized_fn() {
                let named = match &a.kind {
                    ExprKind::Name(n) => Some(n.clone()),
                    _ => self.fn_named(cx, a).map(|(_, n)| n),
                };
                let v = self.fn_value_arg(cx, v, named.as_deref(), a.span, &what);
                ok &= !v.ty.has_error();
                checked[k] = Some(v);
            } else {
                checked[k] = Some(v);
            }
        }
        if !expected_used {
            self.bind_expected(idx, given.expected.as_ref(), &mut binding);
        }
        for k in widened {
            computed.push((cx.hoisted.len(), k + 1));
            let want = generic::subst(&params[slot_of[k]].1, &binding);
            let v = checked[k].take().expect("checked");
            checked[k] = Some(if v.ty != want && v.ty.fn_fits(&want) { self.widen_fn(cx, v, &want, sources[k].span) } else { v });
        }
        if let (Some(r), Some((_, p))) = (recv.take_if(|r| matches!(r.ty, Ty::Fn(..))), params.first()) {
            let want = generic::subst(p, &binding);
            computed.push((cx.hoisted.len(), 0));
            recv = Some(if r.ty != want && r.ty.fn_fits(&want) { self.widen_fn(cx, r, &want, span) } else { r });
        }
        // Generic code may copy a value of its type parameter, which a block
        // can't be (ADR 0067 O6).
        if let Some((p, t)) = generics.iter().zip(&binding).find_map(|(p, t)| t.as_ref().filter(|t| matches!(t, Ty::Block(_)) || block::holds_block(t)).map(|t| (p, t))) {
            self.err(span, format!("a block can't be given to `{name}`'s type parameter `{}`: generic code may copy a `{}`", p.name, t.name()),
                "write the function for blocks, taking `Block[…]` or `borrow Block[…]`");
            return (HExprKind::Int(0), Ty::Error);
        }
        if !ok {
            return (HExprKind::Int(0), Ty::Error);
        }
        let Some(target) = self.instance_for(idx, name, &binding, span) else {
            return (HExprKind::Int(0), Ty::Error);
        };
        // `x: T` and a failing function type take a function as a value,
        // computed like any other.
        let specialized: Vec<bool> = params.iter().map(|(_, t)| t.is_specialized_fn()).collect();
        let params: Vec<(String, Ty)> = params.iter().map(|(n, t)| (n.clone(), generic::subst(t, &binding))).collect();
        let muts = self.sigs[idx].muts.clone();
        let is_mut = |j: usize| muts.get(j).copied().unwrap_or(false);
        // Arguments run as they are written. Reordered named ones are bound
        // first; so are those before a function computed for a parameter of
        // function type, which is bound before the call.
        let reordered = slot_of.windows(2).any(|w| w[0] > w[1]);
        let mut fns: Vec<Vec<(LocalId, HExpr)>> = vec![Vec::new(); sources.len() + 2];
        let (mut in_order, mut next) = (true, usize::MAX);
        for &(from, whose) in computed.iter().rev() {
            let own = cx.hoisted.split_off(from);
            if !own.is_empty() {
                in_order &= whose <= next;
                next = whose;
                fns[whose].splice(0..0, own);
            }
        }
        // A default for a parameter of function type is computed after the
        // arguments given.
        let mut defaults: HashMap<usize, HExpr> = HashMap::new();
        for j in (skip..params.len()).filter(|&j| slots[j].is_none() && specialized[j]) {
            let at = cx.hoisted.len();
            let v = self.default_arg(idx, j, &params[j].1, &binding);
            let v = self.fn_value_arg(cx, v, None, span, &format!("argument `{}` of `{name}`", params[j].0));
            defaults.insert(j, v);
            fns.last_mut().expect("one for the defaults").extend(cx.hoisted.split_off(at));
        }
        let last = fns.iter().rposition(|f| !f.is_empty()).unwrap_or(0);
        let late = |cx: &FnCx, v: &HExpr| !matches!(v.kind, HExprKind::Lambda(_)) && !steady(cx, v);
        let moved = reordered || last > 0 && (!in_order || recv.as_ref().is_some_and(|r| !is_mut(0) && late(cx, r))
            || checked[..(last - 1).min(checked.len())].iter().enumerate().any(|(k, v)| !is_mut(slot_of[k]) && v.as_ref().is_some_and(|v| late(cx, v))));
        let mut binds = Vec::new();
        if moved {
            binds.append(&mut fns[0]);
            // The receiver is written first, so it is read first, unless it
            // is the caller's variable itself (a `mut` receiver).
            if let Some(r) = recv.take_if(|r| r.ty != Ty::Unit && !specialized[0] && !is_mut(0) && (reordered || late(cx, r))) {
                let ty = r.ty.clone();
                let local = self.declare(cx, "_receiver", span, ty.clone(), LocalKind::Var, false);
                cx.locals[local].used = true;
                cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
                binds.push((local, r));
                recv = Some(HExpr { kind: HExprKind::Local(local), ty });
            }
            for (k, v) in checked.iter_mut().enumerate() {
                binds.append(&mut fns[k + 1]);
                let ty = params[slot_of[k]].1.clone();
                // A `mut` argument is the caller's variable itself (ADR 0073);
                // reading a variable has no effect to order.
                if specialized[slot_of[k]] || is_mut(slot_of[k]) || !reordered && (k + 1 >= last || !late(cx, v.as_ref().expect("checked"))) {
                    continue;
                }
                let value = v.take().expect("checked once");
                let local = self.declare(cx, "_argument", sources[k].span, ty.clone(), LocalKind::Var, false);
                cx.locals[local].used = true;
                // Bound for this call only: no source name refers to it.
                cx.scopes.last_mut().expect("a scope").retain(|&id| id != local);
                binds.push((local, value));
                *v = Some(HExpr { kind: HExprKind::Local(local), ty });
            }
            binds.append(fns.last_mut().expect("one for the defaults"));
        } else {
            cx.hoisted.extend(fns.into_iter().flatten());
        }
        let mut hargs: Vec<HExpr> = recv.into_iter().collect();
        for (j, slot) in slots.iter().enumerate().skip(skip) {
            hargs.push(match slot {
                Some(k) => checked[*k].take().expect("each argument used once"),
                None => {
                    defaults.remove(&j).unwrap_or_else(|| self.default_arg(idx, j, &params[j].1, &binding))
                }
            });
        }
        // The aliasing check sees through the bindings to what was written.
        let written: Vec<HExpr> = hargs.iter().map(|a| match &a.kind {
            HExprKind::Local(l) => binds.iter().find(|(b, _)| b == l).map_or_else(|| a.clone(), |(_, v)| v.clone()),
            _ => a.clone(),
        }).collect();
        if !self.check_mut_args(cx, idx, name, &written, span) {
            return (HExprKind::Int(0), Ty::Error);
        }
        let ty = generic::subst(&self.call_ty(idx), &binding);
        self.check_viewer(idx, &binding, span);
        let block = sources.iter().find(|e| matches!(e.kind, ExprKind::Sql { .. })).map(|e| e.span);
        self.check_row_type(idx, &binding, span, block);
        if self.is_known(idx, crate::builtins::Known::SqlOpen) {
            let database = (0..sources.len()).find(|&k| slot_of[k] == 1).map(|k| sources[k]);
            self.check_open_database(idx, database, span);
        }
        if self.known_type(KnownType::AuthError).is_some() {
            self.check_value_guard(idx, &binding, span);
        }
        if binds.is_empty() && self.is_known(idx, Known::PlainEnd) {
            // std.json's scan for bytes a string escapes: the runtime's.
            return (HExprKind::Builtin(Builtin::Text(TextOp::JsonPlainEnd), hargs), Ty::Int);
        }
        if binds.is_empty() {
            return self.only_floats_fail(idx, &binding, HExprKind::Call(target, hargs), ty);
        }
        let call = HExpr { kind: HExprKind::Call(target, hargs), ty: ty.clone() };
        (HExprKind::Inline { binds, body: Box::new(call), at: At::NONE }, ty)
    }

    /// Each argument for a `mut` parameter (ADR 0073) is a `mut` variable
    /// of this function, not one a lambda captured, and no other argument
    /// of the call reads it: the callee changes it in place.
    fn check_mut_args(&mut self, cx: &mut FnCx, idx: usize, name: &str, hargs: &[HExpr], span: Span) -> bool {
        let muts = self.sigs[idx].muts.clone();
        let mut ok = true;
        for (j, a) in hargs.iter().enumerate() {
            if !muts.get(j).copied().unwrap_or(false) || a.ty.has_error() {
                continue;
            }
            let pname = self.sigs[idx].params[j].0.clone();
            let HExprKind::Local(id) = a.kind else {
                self.err(span, format!("`{name}` changes its `mut` parameter `{pname}`, so it must be given a `mut` variable"),
                    "put the value in a variable first, `mut x = …`, and pass `x`");
                ok = false;
                continue;
            };
            let var = cx.locals[id].name.clone();
            if !cx.locals[id].mutable {
                self.err(span, format!("`{name}` changes `{var}`, but `{var}` isn't `mut`"),
                    format!("declare it `mut {var} = …`"));
                ok = false;
            } else if self.captured(cx, id) && cx.par_lambdas.iter().any(|&s| id < s) {
                self.err(span, format!("`{var}` is passed as `mut` inside a `par` worker: workers run at once and can't change the variables around them"),
                    "return the values from the worker and combine them after the call");
                ok = false;
            } else if self.captured(cx, id) {
                self.captured_err(cx, id, span, &var);
                ok = false;
            } else if hargs.iter().enumerate().any(|(k, other)| k != j && may_share(other) && mentions_local(other, id)) {
                self.err(span, format!("`{var}` is given to `{name}`'s `mut` parameter `{pname}` and to another of its parameters"),
                    format!("a call that changes `{var}` can't also read it; copy what the other argument needs into a variable of its own first"));
                ok = false;
            }
        }
        ok
    }

    /// A function argument whose parameter types are known but whose result
    /// mentions an unbound type parameter, as `K` in `key: fn(T) -> K`
    /// with `T` known: the lambda's body says what the result is. None
    /// when that isn't the case, to check the argument another way.
    fn lambda_binding(&mut self, cx: &mut FnCx, a: &Expr, pty: &Ty, binding: &mut [Option<Ty>], what: &str) -> Option<HExpr> {
        let Ty::Fn(ps, _) = pty else { return None };
        // A lambda's typed parameters (ADR 0116) bind the type parameters
        // they stand for; one that disagrees is reported by `fn_arg`.
        if let ExprKind::Lambda { types, .. } = &a.kind {
            if pty.is_specialized_fn() && types.len() == ps.len() {
                for (p, t) in ps.iter().zip(self.lambda_types(types)) {
                    let mut tried = binding.to_vec();
                    if t.is_some_and(|t| !t.has_error() && generic::unify(p, &t, &mut tried)) {
                        binding.clone_from_slice(&tried);
                    }
                }
            }
        }
        if !pty.is_specialized_fn() || ps.iter().any(|p| generic::unbound(p, binding)) {
            return None;
        }
        let ps: Vec<Ty> = ps.iter().map(|p| generic::subst(p, binding)).collect();
        let (kind, found) = match self.fn_arg(cx, a, &ps, None, what)? {
            FnArg::Lambda(l) => {
                let ret = l.body.ty.clone();
                (HExprKind::Lambda(Box::new(l)), Ty::Fn(ps, Box::new(ret)))
            }
            FnArg::Param(f) => (HExprKind::Local(f), cx.locals[f].ty.clone()),
        };
        if found.has_error() || !generic::unify(pty, &found, binding) {
            if !found.has_error() {
                self.err(a.span, format!("{what} is {}, but it must be {}", found.name(), generic::subst(pty, binding).name()), "");
            }
            return Some(HExpr { kind: HExprKind::Int(0), ty: Ty::Error });
        }
        Some(HExpr { kind, ty: generic::subst(pty, binding) })
    }

    /// Binds the type parameters of function `idx`'s result that are still
    /// unbound, from the type its call is expected to have. A call that can
    /// fail is handled by `?` or `catch`, and `catch` expects `T?`, since
    /// it handles optionals too: the call itself gives T.
    fn bind_expected(&self, idx: usize, expected: Option<&Ty>, binding: &mut [Option<Ty>]) {
        let Some(mut expected) = expected else { return };
        if let (Some(_), Ty::Opt(inner)) = (&self.sigs[idx].errs, expected) {
            expected = inner;
        }
        let mut tried = binding.to_vec();
        if generic::unify(&self.sigs[idx].ret, expected, &mut tried) {
            binding.clone_from_slice(&tried);
        }
    }

    /// The function a call to `idx` runs: itself, or for a generic function
    /// the copy for these type arguments, once each is known and meets its
    /// constraints. None after reporting why not.
    fn instance_for(&mut self, idx: usize, name: &str, binding: &[Option<Ty>], span: Span) -> Option<usize> {
        let generics = self.sigs[idx].generics.clone();
        if generics.is_empty() {
            return Some(idx);
        }
        let mut args = Vec::new();
        for (p, b) in generics.iter().zip(binding) {
            let Some(t) = b else {
                if self.sigs[idx].params.iter().any(|(_, t)| generic::mentions(t, p.index)) {
                    self.err(span, format!("can't tell what `{}` is in this call to `{name}`", p.name),
                        format!("give the argument a type first, like `xs: [int] = []`, or name it: `{name}[int](…)`"));
                } else if generic::mentions(&self.sigs[idx].ret, p.index) {
                    self.err(span, format!("say what `{name}` produces"),
                        format!("give the result a type where it goes, like `todo: Todo = {name}(…)?`, or name it: `{name}[Todo](…)`"));
                } else {
                    self.err(span, format!("say which type `{}` is in this call to `{name}`", p.name),
                        format!("`{}` is used by neither its arguments nor its result, so it is written in the call: `{name}[int](…)`", p.name));
                }
                return None;
            };
            if t.has_error() {
                return None;
            }
            if *t == Ty::Errs(Vec::new()) {
                self.err(span, format!("`{}` stands for the errors of what's given to `{name}`, and none of it can fail", p.name),
                    "call the function directly: an empty set of errors isn't supported yet");
                return None;
            }
            if let Some(missing) = self.missing_bounds(t, p.bounds) {
                self.err(span, format!("`{name}` needs `{}` to be {}, and {} isn't", p.name, bound::names(missing).join(" and "), t.name()),
                    self.missing_help(t, missing));
                return None;
            }
            if !self.satisfies_all(t, p, name, span) {
                return None;
            }
            args.push(t.clone());
        }
        let base = self.sigs.len();
        let id = self.instances.id(base, generic::Target::Fn(idx), args.clone());
        let params: Vec<String> = generics.iter().zip(&args).filter(|(_, t)| **t == Ty::Unit).map(|(p, _)| p.name.clone()).collect();
        if !params.is_empty() {
            self.unit_calls.push(crate::unit_args::UnitCall { id, span, module: self.current_module, name: name.to_string(), params });
        }
        Some(id)
    }

    /// The constraints in `bits` that type `t` doesn't meet, if any.
    pub(crate) fn missing_bounds(&self, t: &Ty, bits: u8) -> Option<u8> {
        let mut missing = 0;
        if bits & bound::EQ != 0 && (*t == Ty::Unit || self.holds_fn(t) || self.holds_handle(t) || self.gives_up(t, bound::EQ).is_some() || lacks(t, bound::EQ)) {
            missing |= bound::EQ;
        }
        if bits & bound::ORDERED != 0 && !t.ordered_in(&self.types) {
            missing |= bound::ORDERED;
        }
        if bits & bound::HASH != 0 && self.key_problem(t).is_some() {
            missing |= bound::HASH;
        }
        if bits & bound::SHOW != 0 && (*t == Ty::Unit || lacks(t, bound::SHOW) || self.gives_up(t, bound::SHOW).is_some()) {
            missing |= bound::SHOW;
        }
        for half in [bound::ENCODE, bound::DECODE, bound::LOG] {
            if bits & half != 0 && (*t == Ty::Unit || self.holds_non_data(t) || lacks(t, half) || self.gives_up(t, half).is_some()) {
                missing |= half;
            }
        }
        (missing != 0).then_some(missing)
    }

    /// The default of function `idx`'s parameter `j`, of type `ty`, as a
    /// call. A generic function's takes its type parameters, all known
    /// once the call is.
    fn default_arg(&mut self, idx: usize, j: usize, ty: &Ty, binding: &[Option<Ty>]) -> HExpr {
        let d = self.param_defaults[&(idx, j)];
        let d = if binding.is_empty() { d } else {
            let args = binding.iter().map(|t| t.clone().expect("bound once the copy is known")).collect();
            self.instances.id(self.sigs.len(), generic::Target::Fn(d), args)
        };
        HExpr { kind: HExprKind::Call(d, Vec::new()), ty: ty.clone() }
    }

    /// The default for field `fi` of a constructor, as a call.
    /// The default of a generic type's field is a copy for the value's type
    /// arguments, `args`.
    pub(crate) fn field_default(&mut self, id: usize, tag: usize, fi: usize, ty: &Ty, args: &[Ty]) -> Option<HExpr> {
        let &d = self.field_defaults.get(&(id, tag, fi))?;
        let target = if self.sigs[d].generics.is_empty() {
            d
        } else {
            let base = self.sigs.len();
            self.instances.id(base, generic::Target::Fn(d), args.to_vec())
        };
        Some(HExpr { kind: HExprKind::Call(target, Vec::new()), ty: ty.clone() })
    }

    /// Links each parameter and field with a default to its hidden function,
    /// found by `lookup` in the declaring module.
    pub(crate) fn link_defaults<'a>(&mut self, fns: impl Iterator<Item = (usize, &'a ast::FnDecl, usize)>,
        types: impl Iterator<Item = (usize, &'a ast::TypeDecl, usize)>, lookup: impl Fn(usize, &str) -> Option<usize>) {
        use fastc_syntax::defaults::default_function;
        let mut nth: HashMap<(usize, &str), usize> = HashMap::new();
        for (idx, f, module) in fns {
            let k = nth.entry((module, f.name.as_str())).or_insert(0);
            let n = *k;
            *k += 1;
            for (j, _) in f.params.iter().enumerate().filter(|(_, p)| p.default.is_some()) {
                if let Some(d) = lookup(module, &default_function(&f.name, n, j)) {
                    self.param_defaults.insert((idx, j), d);
                }
            }
        }
        for (id, t, module) in types {
            let variants: Vec<(&str, &[ast::Param])> = match &t.body {
                ast::TypeBody::Record(fields) => vec![(t.name.as_str(), fields.as_slice())],
                ast::TypeBody::Sum(vs) => vs.iter().map(|v| (v.name.as_str(), v.fields.as_slice())).collect(),
                ast::TypeBody::Interface(_) => Vec::new(),
            };
            for (tag, (owner, fields)) in variants.into_iter().enumerate() {
                for (fi, _) in fields.iter().enumerate().filter(|(_, p)| p.default.is_some()) {
                    if let Some(d) = lookup(module, &default_function(owner, 0, fi)) {
                        self.field_defaults.insert((id, tag, fi), d);
                    }
                }
            }
            self.declare_without(id, t, module);
            self.json_shape(id, t, module, &lookup);
        }
    }
}

fn count_message(name: &str, want: usize, given: usize, method: bool) -> String {
    let s = if want == 1 { "" } else { "s" };
    let were = if given == 1 { "was" } else { "were" };
    if method {
        format!("`{name}` takes {want} argument{s} after the receiver, but {given} {were} given")
    } else {
        format!("`{name}` takes {want} argument{s}, but {given} {were} given")
    }
}

/// Whether `t` holds a type parameter without the constraints in `bits`.
pub(crate) fn lacks(t: &Ty, bits: u8) -> bool {
    match t {
        Ty::Param(p) => p.bounds & bits != bits,
        Ty::Array(x) | Ty::Opt(x) => lacks(x, bits),
        Ty::Map(k, v) => lacks(k, bits) || lacks(v, bits),
        Ty::Tuple(ts) | Ty::Errs(ts) => ts.iter().any(|t| lacks(t, bits)),
        Ty::Record(r) | Ty::Sum(r) => r.args.iter().any(|t| lacks(t, bits)),
        _ => false,
    }
}

/// How to meet the constraints in `missing`, for a message.
pub(crate) fn bound_help(missing: u8) -> &'static str {
    if missing & bound::ORDERED != 0 {
        "ints, floats, decimals, strs and tuples of them have an order"
    } else if missing & bound::HASH != 0 {
        "keys are integers, decimals, `str`, `bool`, and tuples and records of those"
    } else if missing & bound::EQ != 0 {
        "functions and handles can't be compared"
    } else if missing & bound::DATA != 0 {
        "data is numbers, `bool`, `str`, and arrays, optionals, tuples, records, sum types and maps with `str` keys of those; not functions or handles"
    } else if missing & bound::LOG != 0 {
        "logs take numbers, `bool`, `str`, and arrays, optionals, tuples, records, sum types and maps of those; not functions or handles; a type parameter needs the constraint, like `[T: Show + Log]`"
    } else {
        "`nothing` can't be shown"
    }
}

/// The order to check arguments in: as written, except that lambdas,
/// whose parameters' types the others may say, come after them, and
/// values only the expected type can type, like `[]`, `none` and
/// `Leaf`, come last. These values are pure, so checking them later
/// changes nothing when the program runs.
pub(crate) fn check_order(values: &[&Expr], generic: bool) -> Vec<usize> {
    if !generic {
        return (0..values.len()).collect();
    }
    let outside = |e: &Expr| match &e.kind {
        ExprKind::Array(items) => items.is_empty(),
        ExprKind::Map(entries) => entries.is_empty(),
        ExprKind::None => true,
        ExprKind::Name(n) => n.starts_with(|c: char| c.is_ascii_uppercase()),
        _ => false,
    };
    let rank = |e: &Expr| if outside(e) { 2 } else if matches!(e.kind, ExprKind::Lambda { .. }) { 1 } else { 0 };
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by_key(|&k| rank(values[k]));
    order
}

/// Whether an argument's value may share storage with a variable it
/// reads. A scalar (`p.pos`, `count(p)`, a field-free sum) is computed
/// before the call and shares nothing, so it may read the variable a
/// `mut` parameter changes (ADR 0073).
fn may_share(e: &HExpr) -> bool {
    e.ty.needs_drop() || e.ty.mentions_type_param() || matches!(e.ty, Ty::Block(_))
}

/// Whether `e` reads the local `id` anywhere.
fn mentions_local(e: &HExpr, id: LocalId) -> bool {
    let mut found = false;
    crate::visit::by_ref::walk_expr(e, &mut |n| {
        if let crate::visit::by_ref::Node::Expr(HExpr { kind: HExprKind::Local(l), .. }) = n {
            found |= *l == id;
        }
    });
    found
}

/// Whether `v` is the same value, with nothing seen to happen, wherever
/// it is read in a call: a constant, or a variable that can't change.
pub(crate) fn steady(cx: &FnCx, v: &HExpr) -> bool {
    match &v.kind {
        HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) => true,
        HExprKind::Local(id) => !cx.locals[*id].mutable || matches!(v.ty, Ty::Block(_)),
        HExprKind::Field(base, _) => steady(cx, base),
        _ => false,
    }
}
