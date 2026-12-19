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
        let reduction = matches!(op, ParOp::Reduce | ParOp::MapReduce);
        let usage = match op {
            ParOp::Map => "`par.map(xs, x => …)`",
            ParOp::MapIndexed => "`par.map_indexed(xs, (i, x) => …)`",
            ParOp::Tabulate => "`par.tabulate(n, i => …)`",
            ParOp::Sum => "`par.sum(xs)`",
            ParOp::Reduce => "`par.reduce(xs, identity, (a, b) => …)`, with `chunk: n` to set the leaf size",
            ParOp::MapReduce => "`par.map_reduce(xs, identity, x => …, (a, b) => …)`, with `chunk: n` to set the leaf size",
        };
        let mut positional: Vec<&Expr> = given.positional.clone();
        if recv.is_some() {
            self.err(span, format!("`{name}` isn't a method"), format!("call it as {usage}"));
            return err;
        }
        let mut chunk: Option<&Expr> = None;
        for n in &given.named {
            if reduction && n.label == "chunk" && chunk.is_none() {
                chunk = Some(n.value);
            } else {
                self.err(n.span, format!("`{name}` takes no `{}:` argument", n.label), format!("call it as {usage}"));
                return err;
            }
        }
        let takes = match op {
            ParOp::Sum => 1,
            ParOp::Map | ParOp::MapIndexed | ParOp::Tabulate => 2,
            ParOp::Reduce => 3,
            ParOp::MapReduce => 4,
        };
        if reduction && chunk.is_none() && positional.len() == takes + 1 {
            chunk = positional.pop();
        }
        if positional.len() != takes {
            for a in &positional {
                self.expr(cx, a, None);
            }
            self.err(span, format!("`{name}` takes {takes} argument{}, but {} were given", if takes == 1 { "" } else { "s" }, positional.len()),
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
        if reduction {
            let opt = Ty::Opt(Box::new(Ty::Int));
            args.push(match chunk {
                Some(c) => {
                    let v = self.expr(cx, c, Some(&Ty::Int));
                    let v = self.fit(v, &Ty::Int, c.span, || format!("`{name}`'s `chunk:`"));
                    HExpr { kind: HExprKind::Some(Box::new(v)), ty: opt }
                }
                None => HExpr { kind: HExprKind::None, ty: opt },
            });
        }
        if args.iter().any(|a| a.ty.has_error()) || ty.has_error() {
            return err;
        }
        let ty = if errs.is_empty() { ty } else { Ty::Fail(Box::new(ty), errs) };
        (HExprKind::Builtin(Builtin::Par(op), args), ty)
    }

    /// A work function taking `params`: a lambda, or a function's name
    /// made into one, as a `MakeFn`, with its ok type; its errors are added
    /// to `errs`. A function value is refused (section 4.1).
    fn par_work(&mut self, cx: &mut FnCx, arg: &Expr, params: &[Ty], name: &str, errs: &mut Vec<Ty>) -> Option<(HExpr, Ty)> {
        let f = match &arg.kind {
            ExprKind::Lambda { .. } => {
                cx.par_lambdas.push(cx.locals.len());
                let f = self.open_lambda(cx, arg, params);
                cx.par_lambdas.pop();
                f?
            }
            ExprKind::Name(n) if self.lookup(cx, n).is_none() && self.fn_index.contains_key(n) => self.named_fn_value(cx, n, arg.span),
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
