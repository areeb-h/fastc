//! Calling the value of an expression (ADR 0133): `ops["add"](2, 3)`,
//! `fs[i](x)`, `multiplier(10)(5)`. The function is found first, then the
//! arguments run left to right, then it is called.

use super::*;

impl Checker<'_> {
    /// `f(args)` where `f` is an expression, not a name or a field.
    pub(crate) fn call_expr(&mut self, cx: &mut FnCx, f: &Expr, args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let callee = self.expr(cx, f, None);
        self.call_found(cx, callee, f.span, args, span)
    }

    /// `base[i](args)`, which the parser reads as type arguments when `i`
    /// could name a type: `base` is no function, so it is indexed.
    pub(crate) fn call_indexed(&mut self, cx: &mut FnCx, base: HExpr, start: usize, index: &[TypeExpr], args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let at = Span::new(start, index.last().map_or(span.end, |t| t.span().end + 1) as usize);
        let callee = match index {
            [t] if as_expr(t).is_some() => {
                let i = as_expr(t).expect("just read");
                let (kind, ty) = self.index_into(cx, base, &i, at);
                HExpr { kind, ty }
            }
            _ => {
                self.err(at, format!("{} takes no type arguments", base.ty.name()), "only a function declared with `fn` and type parameters takes them");
                HExpr { kind: HExprKind::Int(0), ty: Ty::Error }
            }
        };
        self.call_found(cx, callee, at, args, span)
    }

    /// `a[idx]`, written at `span`: an element, or a key's value.
    pub(crate) fn index_into(&mut self, cx: &mut FnCx, a: HExpr, idx: &Expr, span: Span) -> (HExprKind, Ty) {
        if let Some((k, v)) = a.ty.map_parts().map(|(k, v)| (k.clone(), v.clone())) {
            let key = self.expr(cx, idx, Some(&k));
            let key = self.fit(key, &k, idx.span, || "map key".into());
            return (HExprKind::Key { map: Box::new(a), key: Box::new(key) }, v);
        }
        let (i, from_end) = self.index_expr(cx, idx);
        match &a.ty {
            Ty::Array(t) | Ty::Block(t) => {
                let t = (**t).clone();
                (HExprKind::Index { arr: Box::new(a), index: Box::new(i), from_end }, t)
            }
            Ty::Error => (HExprKind::Int(0), Ty::Error),
            Ty::Str => {
                self.err(span, "strings can't be indexed by position", "for a byte, use `s.byte_at(i)`; for characters, `s.chars()`; for text, a slice: `s[a..b]`");
                (HExprKind::Int(0), Ty::Error)
            }
            other => {
                self.err(span, format!("{} can't be indexed", other.name()), "");
                (HExprKind::Int(0), Ty::Error)
            }
        }
    }

    /// Calls `callee`, written at `at`.
    fn call_found(&mut self, cx: &mut FnCx, callee: HExpr, at: Span, args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let labeled = args.iter().find(|a| a.spread || a.label.is_some());
        if let (Ty::Fn(..), None) = (&callee.ty, labeled) {
            let args: Vec<&Expr> = args.iter().map(|a| &a.value).collect();
            return self.call_value(cx, callee, "this function", &args, span);
        }
        match (&callee.ty, labeled) {
            (t, _) if t.has_error() => {}
            (Ty::Fn(..), Some(a)) => {
                let (at, why) = match &a.label {
                    Some((_, at)) => (*at, "a function value takes its arguments by position"),
                    None => (a.value.span, "`...` is for building records"),
                };
                self.err(at, "this function takes its arguments by position", why);
            }
            (t, _) => {
                let help = match t {
                    Ty::Opt(f) if matches!(**f, Ty::Fn(..)) => "it may be `none`: take the function out first, with `if let f = …`",
                    _ => "only a function can be called",
                };
                self.err(at, format!("this is {}, not a function", t.name()), help);
            }
        }
        for a in args {
            self.expr(cx, &a.value, None);
        }
        (HExprKind::Int(0), Ty::Error)
    }
}

/// What was read as a type, as the expression it is also written as: a
/// name, `module.name`, or an array, tuple or map of those.
fn as_expr(t: &TypeExpr) -> Option<Expr> {
    let span = t.span();
    let kind = match t {
        TypeExpr::Name(n, _) => match n.split_once('.') {
            Some((module, name)) => {
                let (start, end) = (span.start as usize, span.end as usize);
                let dot = start + module.len();
                ExprKind::Field {
                    base: Box::new(Expr { kind: ExprKind::Name(module.to_string()), span: Span::new(start, dot) }),
                    name: name.to_string(),
                    name_span: Span::new(dot + 1, end),
                }
            }
            None => ExprKind::Name(n.clone()),
        },
        TypeExpr::Array(x, _) => ExprKind::Array(vec![as_expr(x)?]),
        TypeExpr::Tuple(xs, _) => ExprKind::Tuple(xs.iter().map(as_expr).collect::<Option<_>>()?),
        TypeExpr::Map(k, v, _) => ExprKind::Map(vec![(as_expr(k)?, as_expr(v)?)]),
        TypeExpr::Opt(x, _) => ExprKind::Try(Box::new(as_expr(x)?)),
        TypeExpr::Applied(n, xs, _) => match xs.as_slice() {
            [x] => {
                let base = Expr { kind: ExprKind::Name(n.clone()), span: Span::new(span.start as usize, span.start as usize + n.len()) };
                ExprKind::Index(Box::new(base), Box::new(as_expr(x)?))
            }
            _ => return None,
        },
        TypeExpr::Size(n, _) => ExprKind::Int(*n),
        TypeExpr::Fn(..) | TypeExpr::Union(..) => return None,
    };
    Some(Expr { kind, span })
}
