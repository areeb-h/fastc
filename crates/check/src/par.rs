//! Calls to std.par (ADR 0117, slices P0 and P1): `par.map`,
//! `par.map_indexed`, `par.tabulate`, `par.sum`, `par.reduce` and
//! `par.map_reduce`, checked into `Builtin::Par`.
//!
//! What is checked here: the arguments' shapes and types, and that each
//! work function is a lambda or a function's name (section 4.1), made
//! into a `MakeFn` whose errors become the call's. What a worker may do
//! (plain types, no effects, no allocation, transitively; section 4) is
//! checked on concrete types after specialization, by `par_lift`, which
//! also lifts each work function out of its caller.
use super::*;
use crate::builtins::Known;
use crate::generic::canonical_errors;
use crate::hir::ParOp;

impl Checker<'_> {
    /// The std.par function `idx` is, if it is one.
    pub(crate) fn par_fn(&self, idx: usize) -> Option<Known> {
        self.known_as(idx).filter(|k| matches!(k, Known::ParMap | Known::ParMapIndexed | Known::ParTabulate
            | Known::ParSum | Known::ParReduce | Known::ParMapReduce))
    }

    pub(crate) fn par_call(&mut self, cx: &mut FnCx, k: Known, recv: Option<HExpr>, given: &args::Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let op = match k {
            Known::ParMap => ParOp::Map,
            Known::ParMapIndexed => ParOp::MapIndexed,
            Known::ParTabulate => ParOp::Tabulate,
            Known::ParSum => ParOp::Sum,
            Known::ParReduce => ParOp::Reduce,
            _ => ParOp::MapReduce,
        };
        let name = op.name();
        let usage = match op {
            ParOp::Map => "`par.map(xs, x => …)`, with `chunk: n` for at least n elements per piece and `threads: t` for at most t threads",
            ParOp::MapIndexed => "`par.map_indexed(xs, (i, x) => …)`, with `chunk: n` for at least n elements per piece and `threads: t` for at most t threads",
            ParOp::Tabulate => "`par.tabulate(n, i => …)`, with `chunk: c` for at least c indexes per piece and `threads: t` for at most t threads",
            ParOp::Sum => "`par.sum(xs)`, with `threads: t` for at most t threads",
            ParOp::Reduce => "`par.reduce(xs, identity, (a, b) => …)`, with `chunk: n` to set the leaf size and `threads: t` for at most t threads",
            ParOp::MapReduce => "`par.map_reduce(xs, identity, x => …, (a, b) => …)`, with `chunk: n` to set the leaf size and `threads: t` for at most t threads",
        };
        let mut positional: Vec<&Expr> = given.positional.clone();
        if recv.is_some() {
            self.err(span, format!("`{name}` isn't a method"), format!("call it as {usage}"));
            return err;
        }
        // `chunk:` (every function but `par.sum`) and `threads:`, named or
        // after the positional arguments, in that order.
        let chunked = op != ParOp::Sum;
        let mut chunk: Option<&Expr> = None;
        let mut threads: Option<&Expr> = None;
        for n in &given.named {
            if chunked && n.label == "chunk" && chunk.is_none() {
                chunk = Some(n.value);
            } else if n.label == "threads" && threads.is_none() {
                threads = Some(n.value);
            } else if (chunked && n.label == "chunk") || n.label == "threads" {
                self.err(n.span, format!("`{name}`'s `{}:` is given twice", n.label), format!("call it as {usage}"));
                self.par_unchecked(cx, &positional, given);
                return err;
            } else {
                self.err(n.span, format!("`{name}` takes no `{}:` argument", n.label), format!("call it as {usage}"));
                self.par_unchecked(cx, &positional, given);
                return err;
            }
        }
        let takes = match op {
            ParOp::Sum => 1,
            ParOp::Map | ParOp::MapIndexed | ParOp::Tabulate => 2,
            ParOp::Reduce => 3,
            ParOp::MapReduce => 4,
        };
        let extra = positional.len().saturating_sub(takes);
        let optional = if chunked { 2 } else { 1 };
        if extra > 0 && extra <= optional {
            let rest = positional.split_off(takes);
            for (k, e) in rest.into_iter().enumerate() {
                let (slot, what) = if chunked && k == 0 { (&mut chunk, "chunk") } else { (&mut threads, "threads") };
                if slot.is_some() {
                    self.err(e.span, format!("`{name}`'s `{what}:` is given twice"), format!("call it as {usage}"));
                    self.par_unchecked(cx, &positional, given);
                    return err;
                }
                *slot = Some(e);
            }
        }
        if positional.len() != takes {
            for a in &positional {
                self.expr(cx, a, None);
            }
            let then = if chunked { ", `chunk:` and `threads:`" } else { " and `threads:`" };
            self.err(span, format!("`{name}` takes {takes} argument{}{then}, but {} were given", if takes == 1 { "" } else { "s" }, positional.len()),
                format!("call it as {usage}"));
            return err;
        }
        let mut args = Vec::new();
        let mut errs: Vec<Ty> = Vec::new();
        // The input: an array, or `tabulate`'s count.
        let elem = if op == ParOp::Tabulate {
            let n = self.expr(cx, positional[0], Some(&Ty::Int));
            let n = self.fit(n, &Ty::Int, positional[0].span, || format!("`{name}`'s count"));
            args.push(n);
            Ty::Int
        } else {
            let xs = self.expr(cx, positional[0], None);
            let elem = match &xs.ty {
                Ty::Array(t) => (**t).clone(),
                t if t.has_error() => return err,
                t => {
                    self.err(positional[0].span, format!("`{name}` takes an array, not {}", t.name()), format!("call it as {usage}"));
                    return err;
                }
            };
            args.push(xs);
            elem
        };
        let ty = match op {
            ParOp::Sum => {
                if !matches!(elem, Ty::Float | Ty::Int | Ty::Fixed(_)) {
                    self.err(positional[0].span, format!("`par.sum` adds `[float]` or an array of integers, not [{}]", elem.name()),
                        "for other values use `par.reduce(xs, identity, (a, b) => …)`");
                    return err;
                }
                elem
            }
            ParOp::Map | ParOp::MapIndexed | ParOp::Tabulate => {
                let params = match op {
                    ParOp::Map => vec![elem],
                    ParOp::MapIndexed => vec![Ty::Int, elem],
                    _ => vec![Ty::Int],
                };
                let Some((f, ok)) = self.par_work(cx, positional[1], &params, name, &mut errs) else { return err };
                args.push(f);
                Ty::Array(Box::new(ok))
            }
            ParOp::Reduce => {
                let identity = self.expr(cx, positional[1], Some(&elem));
                let identity = self.fit(identity, &elem, positional[1].span, || format!("`{name}`'s identity"));
                args.push(identity);
                let Some((combine, ok)) = self.par_work(cx, positional[2], &[elem.clone(), elem.clone()], name, &mut errs) else { return err };
                if !self.par_gives(&ok, &elem, positional[2].span, name) {
                    return err;
                }
                args.push(combine);
                elem
            }
            ParOp::MapReduce => {
                let Some((f, acc)) = self.par_work(cx, positional[2], &[elem], name, &mut errs) else { return err };
                let identity = self.expr(cx, positional[1], Some(&acc));
                let identity = self.fit(identity, &acc, positional[1].span, || format!("`{name}`'s identity"));
                args.push(identity);
                args.push(f);
                let Some((combine, ok)) = self.par_work(cx, positional[3], &[acc.clone(), acc.clone()], name, &mut errs) else { return err };
                if !self.par_gives(&ok, &acc, positional[3].span, name) {
                    return err;
                }
                args.push(combine);
                acc
            }
        };
        let opt = Ty::Opt(Box::new(Ty::Int));
        for (given, what) in [(chunk, "chunk"), (threads, "threads")] {
            args.push(match given {
                // An `int?` passes as it is: `none` is the default.
                Some(c) => {
                    let v = self.expr(cx, c, Some(&Ty::Int));
                    if v.ty == opt {
                        v
                    } else {
                        let v = self.fit(v, &Ty::Int, c.span, || format!("`{name}`'s `{what}:`"));
                        HExpr { kind: HExprKind::Some(Box::new(v)), ty: opt.clone() }
                    }
                }
                None => HExpr { kind: HExprKind::None, ty: opt.clone() },
            });
        }
        if args.iter().any(|a| a.ty.has_error()) || ty.has_error() {
            return err;
        }
        let ty = if errs.is_empty() { ty } else { Ty::Fail(Box::new(ty), errs) };
        (HExprKind::Builtin(Builtin::Par(op), args), ty)
    }

    /// After a refused argument: the call's other arguments checked, so
    /// the variables they read aren't reported unused as well.
    fn par_unchecked(&mut self, cx: &mut FnCx, positional: &[&Expr], given: &args::Args) {
        // A lambda's type comes from the call, refused here.
        for a in positional.iter().filter(|a| !matches!(a.kind, ExprKind::Lambda { .. })) {
            self.expr(cx, a, None);
        }
        for n in &given.named {
            self.expr(cx, n.value, None);
        }
    }

    /// A work function taking `params`: a lambda, or a function's name
    /// made into one, as a `MakeFn`, with its ok type; its errors are added
    /// to `errs`. A function value is refused (section 4.1).
    fn par_work(&mut self, cx: &mut FnCx, arg: &Expr, params: &[Ty], name: &str, errs: &mut Vec<Ty>) -> Option<(HExpr, Ty)> {
        let named = self.fn_named(cx, arg);
        let f = match &arg.kind {
            ExprKind::Lambda { params: names, .. } => {
                let given = names.len();
                let fits = given == params.len();
                if !fits {
                    let n = params.len();
                    let s = if n == 1 { "" } else { "s" };
                    self.err(arg.span, format!("`{name}` takes a function of {n} parameter{s}, but this one has {given}"), "");
                }
                // A lambda of the wrong size is still checked, its
                // parameters of no known type.
                let unknown = vec![Ty::Error; given];
                cx.par_lambdas.push(cx.locals.len());
                let f = self.open_lambda(cx, arg, if fits { params } else { &unknown });
                cx.par_lambdas.pop();
                if !fits {
                    return None;
                }
                f?
            }
            _ if named.is_some() => {
                let (idx, n) = named?;
                self.named_fn_value(cx, idx, &n, arg.span)
            }
            _ => {
                let what = match &arg.kind {
                    ExprKind::Name(n) => format!("`{n}` is a function value"),
                    _ => "this is a function value".to_string(),
                };
                self.expr(cx, arg, None);
                self.err(arg.span, format!("`{name}` needs a lambda or a function name here: {what}, and the checker must see what the function does on other threads"),
                    "write the lambda in the call, `x => …`, or pass a function declared with `fn` by its name");
                return None;
            }
        };
        let Ty::Fn(ps, ret) = &f.ty else { return None };
        if ps.as_slice() != params {
            let takes: Vec<String> = params.iter().map(Ty::name).collect();
            self.err(arg.span, format!("`{name}` needs a function taking ({}), not {}", takes.join(", "), f.ty.name()), "");
            return None;
        }
        let (ok, fails) = match &**ret {
            Ty::Fail(ok, e) => ((**ok).clone(), e.clone()),
            r => (r.clone(), Vec::new()),
        };
        if ok == Ty::Unit {
            self.err(arg.span, format!("`{name}`'s function must give a value"), "workers can't change anything, so a function giving nothing does nothing");
            return None;
        }
        for e in fails {
            if !errs.contains(&e) {
                errs.push(e);
            }
        }
        canonical_errors(errs);
        Some((f, ok))
    }

    /// Whether a combine gives the type it combines.
    fn par_gives(&mut self, got: &Ty, want: &Ty, span: Span, name: &str) -> bool {
        if got == want {
            return true;
        }
        self.err(span, format!("`{name}`'s combine must give {}, the type it combines, not {}", want.name(), got.name()), "");
        false
    }
}
