//! Expressions and operators.

use super::*;

impl Checker<'_> {

    /// Why values of type `t` can't be compared with `op` (`==` or `!=`):
    /// a message and its help, or None when they can. `.contains()` on an
    /// array uses it too (ADR 0090).
    pub(crate) fn eq_refusal(&self, t: &Ty, op: &str) -> Option<(String, String)> {
        if self.holds_fn(t) {
            return Some((format!("{} values can't be compared", t.name()), "two functions have no meaningful equality (ADR 0008)".into()));
        }
        if self.holds_handle(t) {
            return Some((format!("{} values can't be compared", t.name()), "a handle owns a C resource; two handles have no meaningful equality".into()));
        }
        if self.gives_up(t, bound::EQ).is_some() {
            return Some((format!("{} values can't be compared with `{op}`", t.name()), self.missing_help(t, bound::EQ)));
        }
        if crate::args::lacks(t, bound::EQ) {
            return Some((format!("{} values can't be compared: a type parameter here has no `Eq`", t.name()), "add the constraint: `[T: Eq]`".into()));
        }
        None
    }
    pub(crate) fn expect_ty(&mut self, found: &Ty, expected: &Ty, span: Span, ctx: impl FnOnce() -> String) {
        if found == expected || found.has_error() || expected.has_error() {
            return;
        }
        let help = self.literal_help(found, expected)
            .or_else(|| self.secret_help(found, expected))
            .unwrap_or_else(|| conversion_help(found, expected));
        self.err(span, format!("expected {}, found {} ({})", expected.name(), found.name(), ctx()), help);
    }

    /// A value. A call that can fail must be handled right where it is
    /// made, with `?` or `catch`; this is the one place that's enforced.
    pub(crate) fn expr(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> HExpr {
        let v = self.expr_any(cx, e, expected);
        if let (ExprKind::Transaction { .. }, Ty::Fail(..)) = (&e.kind, &v.ty) {
            return self.passed_on_transaction(cx, v, e.span);
        }
        if let Ty::Fail(..) = v.ty {
            self.err(e.span, "this can fail, so its result must be handled", "add `?` to pass the error up, or `catch` to handle it here");
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        v
    }

    /// A value, or the result of a call that can fail (for `?` and `catch`).
    pub(crate) fn expr_any(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> HExpr {
        // Past the round's budget for types, nothing more is checked: one
        // refusal was reported.
        if types::past_program_parts() {
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        let mark = cx.hoisted.len();
        let v = self.expr_unhoisted(cx, e, expected);
        let parts = types::type_parts(&v.ty, types::TYPE_PARTS_LIMIT);
        if types::take_too_large() || parts > types::TYPE_PARTS_LIMIT {
            cx.hoisted.truncate(mark);
            self.err(e.span, format!("this value's type is too large: it has more than {} parts", types::TYPE_PARTS_LIMIT),
                "name the parts with a record type, `type Pair(a: …, b: …)`, or hold repeated parts in an array");
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        if self.value_too_large(&v.ty, e.span) {
            cx.hoisted.truncate(mark);
            self.err(e.span, format!("this value is too large: {}", slots::VALUE_TOO_LARGE), slots::VALUE_TOO_LARGE_HELP);
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        if types::count_parts(parts) {
            cx.hoisted.truncate(mark);
            self.err(e.span, format!("this program's values have too large types: together more than {} parts", types::PROGRAM_TYPE_PARTS),
                "name large tuple types with record types, `type Pair(a: …, b: …)`: a value holds its type whole each time it is used");
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        if cx.hoisted.len() == mark {
            return v;
        }
        let binds = cx.hoisted.split_off(mark);
        let ty = v.ty.clone();
        HExpr { kind: HExprKind::Inline { binds, body: Box::new(v), at: At::NONE }, ty }
    }

    fn expr_unhoisted(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> HExpr {
        // A lambda or a function's name where a function type is expected
        // is a function value (ADR 0008).
        if let Some(Ty::Fn(ps, r)) = expected {
            if let Some(v) = self.make_fn(cx, e, ps, r) {
                return v;
            }
        }
        if let Some(want @ Ty::Fn(..)) = expected {
            // A function value that fails with fewer errors, or none, is
            // used as the failing type expected (ADR 0054).
            let v = self.expr_unhoisted_plain(cx, e, expected);
            return if v.ty != *want && v.ty.fn_fits(want) { self.widen_fn(cx, v, want, e.span) } else { v };
        }
        self.expr_unhoisted_plain(cx, e, expected)
    }

    fn expr_unhoisted_plain(&mut self, cx: &mut FnCx, e: &Expr, expected: Option<&Ty>) -> HExpr {
        if let Some(root) = transaction::unrelated_field(cx, e) {
            cx.unrelated.push(root);
        }
        let (kind, ty) = match &e.kind {
            ExprKind::Int(v) => self.int_literal(*v, expected, e.span),
            // Always a `byte`, whatever is expected: `'a'` is not a number.
            ExprKind::Byte(v) => (HExprKind::Int(i64::from(*v)), Ty::Fixed(Fixed::Byte)),
            ExprKind::Float(v, exact) => self.point_literal(*v, *exact, false, expected, e.span),
            ExprKind::Bool(b) => (HExprKind::Bool(*b), Ty::Bool),
            ExprKind::Error => (HExprKind::Int(0), Ty::Error),
            ExprKind::None => match expected {
                Some(t @ Ty::Opt(_)) => (HExprKind::None, t.clone()),
                Some(t) if t.has_error() => (HExprKind::Int(0), Ty::Error),
                Some(t) => {
                    self.err(e.span, format!("`none` isn't {}", t.name()), format!("only an optional can be `none`: declare it `{}?`", t.name()));
                    (HExprKind::Int(0), Ty::Error)
                }
                None => {
                    self.err(e.span, "can't tell what `none` is missing", "say what it would hold: `x: int? = none`");
                    (HExprKind::Int(0), Ty::Error)
                }
            },
            ExprKind::Try(_) if !cx.lambdas.is_empty() && cx.failing_lambda().is_none() => {
                self.err(e.span, "`?` can't leave a lambda", "handle it inside with `catch`, or give the lambda a failing function type: `fn(int) -> int fails E`");
                (HExprKind::Int(0), Ty::Error)
            }
            ExprKind::Try(inner) => self.try_expr(cx, inner, e.span, expected),
            ExprKind::Lambda { .. } => {
                if expected.is_none() {
                    if let Some(v) = self.typed_lambda_value(cx, e) {
                        return v;
                    }
                }
                match expected {
                    // `make_fn` already reported what was wrong with it.
                    Some(Ty::Fn(..)) => {}
                    Some(t) if !t.has_error() => self.err(e.span, format!("expected {}, found a lambda", t.name()), ""),
                    Some(_) => {}
                    None => self.err(e.span, "can't tell this lambda's type", "say its type: `f: fn(int) -> int = x => x * 2`"),
                }
                (HExprKind::Int(0), Ty::Error)
            }
            ExprKind::Shown { value, must_fail } => self.shown(cx, value, *must_fail),
            ExprKind::CaseRow { rows, index } => return self.array_rows(cx, rows).0.swap_remove(*index),
            ExprKind::Catch { value, bind, handler } => {
                // A `transaction` block caught as a statement is one too:
                // its last line is no value.
                let outer = cx.statement_at;
                if outer == Some(e.span) && matches!(value.kind, ExprKind::Transaction { .. }) {
                    cx.statement_at = Some(value.span);
                }
                let r = self.catch_expr(cx, value, bind, handler, expected, outer == Some(e.span));
                cx.statement_at = outer;
                r
            }
            ExprKind::Sql { database, parts } => self.sql_block(cx, database, parts, e.span),
            ExprKind::Transaction { .. } => self.transaction_expr(cx, e, expected),
            ExprKind::Str(parts) => {
                if let Some(literal) = self.uuid_literal(cx, parts, expected, e.span) {
                    literal
                } else if let Some(literal) = self.literal_text(cx, parts, expected, e.span) {
                    literal
                } else if let [StrPart::Lit(s)] = parts.as_slice() {
                    (HExprKind::Str(s.clone().into()), Ty::Str)
                } else {
                    let mut pieces = Vec::new();
                    for p in parts {
                        match p {
                            StrPart::Lit(s) => pieces.push(HPiece::Lit(s.clone())),
                            StrPart::Hole(h, spec) => {
                                let v = self.expr(cx, h, None);
                                self.printable(&v, h.span);
                                if let (Some(sp), false) = (spec, v.ty == Ty::Float || v.ty.has_error()) {
                                    if sp.prec.is_some() {
                                        self.err(h.span, format!("a precision like `:.2` applies to floats, not {}", v.ty.name()), "");
                                    }
                                    if sp.align == Some('0') && !v.ty.is_integer() && !matches!(v.ty, Ty::Decimal(_)) {
                                        self.err(h.span, format!("zero padding like `:06` applies to numbers, not {}", v.ty.name()), "pad with spaces instead: `:6`, `:<6` or `:^6`");
                                    }
                                }
                                pieces.push(HPiece::Hole(v, *spec));
                            }
                        }
                    }
                    (HExprKind::Interp(pieces), Ty::Str)
                }
            }
            ExprKind::Name(name) => match self.lookup(cx, name) {
                Some(id) if self.specialized_param(cx, id) => {
                    let Ty::Fn(ps, r) = cx.locals[id].ty.clone() else { unreachable!() };
                    return self.make_fn(cx, e, &ps, &r).expect("a specialized parameter is a function");
                }
                Some(id) => {
                    cx.locals[id].used = true;
                    if cx.transactions.iter().any(|t| t.outer == Some(id)) && !cx.unrelated.contains(&e.span) {
                        self.err(e.span, format!("`{name}` is used inside a `transaction` block begun on it: the block's handle is the connection's only user"),
                            "use the block's handle instead (transaction.outer_handle)");
                    }
                    if matches!(cx.locals[id].ty, Ty::Block(_)) && self.captured(cx, id) {
                        self.err(e.span, format!("a lambda can't use the block `{name}`: a block has one owner, and a function value would hold it too"),
                            "use a loop, or copy the elements with `memory.to_array(b)` first");
                        return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
                    }
                    (HExprKind::Local(id), cx.locals[id].ty.clone())
                }
                None => {
                    if let Some(&g) = self.const_index.get(name.as_str()) {
                        return self.const_expr(g);
                    }
                    if let Some(found) = self.bare_ctor(name, e.span, expected) {
                        return HExpr { kind: found.0, ty: found.1 };
                    }
                    if let Some(&idx) = self.extern_index.get(name.as_str()).filter(|&&i| self.externs[i].konst) {
                        let ty = self.externs[idx].ret.as_ref().map_or(Ty::Error, |r| r.ty.clone());
                        return HExpr { kind: HExprKind::ExternCall(idx, Vec::new()), ty };
                    }
                    if self.fn_index.contains_key(name.as_str()) {
                        return self.named_fn_value(cx, name, e.span);
                    }
                    let help = self.unknown_name_help(cx, name);
                    self.err(e.span, format!("`{name}` is not defined"), help);
                    (HExprKind::Int(0), Ty::Error)
                }
            },
            ExprKind::Array(items) => {
                let want_elem = match expected {
                    Some(Ty::Array(t)) => Some((**t).clone()),
                    _ => None,
                };
                if items.is_empty() {
                    match want_elem {
                        Some(t) => (HExprKind::Array(vec![]), Ty::Array(Box::new(t))),
                        None => {
                            self.err(e.span, "can't tell the element type of `[]`", "annotate it, like `mut xs: [int] = []`");
                            (HExprKind::Array(vec![]), Ty::Error)
                        }
                    }
                } else if want_elem.is_none() {
                    let (out, elem) = self.array_rows(cx, items);
                    (HExprKind::Array(out), Ty::Array(Box::new(elem)))
                } else {
                    let first = self.expr(cx, &items[0], want_elem.as_ref());
                    let elem = want_elem.unwrap_or_else(|| first.ty.clone());
                    if elem == Ty::Unit {
                        self.err(items[0].span, "this returns nothing, so it can't be an array element", "");
                    }
                    let mut out = vec![first];
                    for it in &items[1..] {
                        let v = self.expr(cx, it, Some(&elem));
                        let v = self.fit(v, &elem, it.span, || "all elements of an array have one type".into());
                        out.push(v);
                    }
                    let first = out.remove(0);
                    out.insert(0, self.fit(first, &elem, items[0].span, || "array element".into()));
                    (HExprKind::Array(out), Ty::Array(Box::new(elem)))
                }
            }
            ExprKind::Map(entries) => self.map_literal(cx, entries, expected, e.span),
            ExprKind::Tuple(items) => {
                let want: Vec<Option<Ty>> = match expected {
                    Some(Ty::Tuple(ts)) if ts.len() == items.len() => ts.iter().cloned().map(Some).collect(),
                    _ => vec![None; items.len()],
                };
                let mut out = Vec::new();
                for (it, w) in items.iter().zip(&want) {
                    let v = self.expr(cx, it, w.as_ref());
                    let v = match w {
                        Some(t) => self.fit(v, t, it.span, || "tuple element".into()),
                        None => v,
                    };
                    if v.ty == Ty::Unit {
                        self.err(it.span, "this returns nothing, so it can't be part of a tuple", "");
                    }
                    out.push(v);
                }
                if types::tuple_too_large(out.iter().map(|v| &v.ty)) {
                    return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
                }
                let ty = Ty::Tuple(out.iter().map(|v| v.ty.clone()).collect());
                (HExprKind::Tuple(out), ty)
            }
            ExprKind::Unary(UnOp::Neg, inner) if matches!(inner.kind, ExprKind::Int(_)) => {
                let ExprKind::Int(v) = inner.kind else { unreachable!() };
                self.int_literal(-v, expected, e.span)
            }
            ExprKind::Unary(UnOp::Neg, inner) if matches!(&inner.kind, ExprKind::Float(_, x) if x.suffix || expected.is_some_and(crate::decimal::wants)) => {
                let ExprKind::Float(v, exact) = inner.kind else { unreachable!() };
                self.point_literal(v, exact, true, expected, e.span)
            }
            ExprKind::Unary(op, inner) => {
                let v = self.expr(cx, inner, expected.filter(|t| t.is_integer() || **t == Ty::Float));
                match (op, &v.ty) {
                    (_, Ty::Error) => (HExprKind::Int(0), Ty::Error),
                    (UnOp::Neg, Ty::Fixed(f)) if !f.signed() => {
                        self.err(e.span, format!("a {} can't be negative", f.name()), "subtract it from a larger value instead");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    (UnOp::Neg, t) if t.is_integer() => {
                        let t = t.clone();
                        (HExprKind::IntNeg(Box::new(v)), t)
                    }
                    (UnOp::Neg, Ty::Float) => (HExprKind::FloatNeg(Box::new(v)), Ty::Float),
                    (UnOp::Neg, Ty::Decimal(_)) => self.decimal_neg(v),
                    (UnOp::Neg, t) if Self::takes_operator(t) => self.operator_call(crate::operator::Op::Neg, vec![v], e.span),
                    (UnOp::Not, Ty::Bool) => (HExprKind::Not(Box::new(v)), Ty::Bool),
                    (UnOp::BitNot, t) if t.is_integer() => {
                        let t = t.clone();
                        (HExprKind::BitNot(Box::new(v)), t)
                    }
                    (UnOp::BitNot, Ty::Bool) => {
                        self.err(e.span, "`~` flips the bits of an integer", "for a bool, use `not`");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    (UnOp::BitNot, t) => {
                        self.err(e.span, format!("`~` works on integers, not {}", t.name()), "");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    (UnOp::Neg, t) => {
                        self.err(e.span, format!("can't negate {}", t.name()), "");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    (UnOp::Not, t) => {
                        self.err(e.span, format!("`not` needs a bool, found {}", t.name()), "compare explicitly, like `x == 0`");
                        (HExprKind::Int(0), Ty::Error)
                    }
                }
            }
            ExprKind::Binary(op, l, r) => self.binary(cx, *op, l, r, e.span, expected),
            ExprKind::Range { .. } => {
                self.err(e.span, "a range can only be used in a `for` loop for now", "write `for i in a..b { … }`");
                (HExprKind::Int(0), Ty::Error)
            }
            ExprKind::Call { name, name_span, targs, args } => self.call(cx, crate::call::Callee { name, name_span: *name_span, targs }, args, e.span, expected),
            ExprKind::Field { base, name, name_span } => self.field(cx, base, name, *name_span, expected),
            ExprKind::With { base, fields } => self.with_fields(cx, base, fields, expected),
            ExprKind::Method { recv, name, name_span, targs, args, named } => {
                let made = self.method(cx, recv, (name, *name_span, targs), (args, named), e.span, expected);
                // `x in c` is `c.contains(x)` with `x` written first.
                match args.first() {
                    Some(x) if name == "contains" && x.span.start < recv.span.start => self.left_first(cx, made),
                    _ => made,
                }
            }
            ExprKind::Index(base, idx) => {
                let a = self.expr(cx, base, None);
                if let Some((k, v)) = a.ty.map_parts().map(|(k, v)| (k.clone(), v.clone())) {
                    let key = self.expr(cx, idx, Some(&k));
                    let key = self.fit(key, &k, idx.span, || "map key".into());
                    return HExpr { kind: HExprKind::Key { map: Box::new(a), key: Box::new(key) }, ty: v };
                }
                let (i, from_end) = self.index_expr(cx, idx);
                match &a.ty {
                    Ty::Array(t) | Ty::Block(t) => {
                        let t = (**t).clone();
                        (HExprKind::Index { arr: Box::new(a), index: Box::new(i), from_end }, t)
                    }
                    Ty::Error => (HExprKind::Int(0), Ty::Error),
                    Ty::Str => {
                        self.err(e.span, "strings can't be indexed by position", "for a byte, use `s.byte_at(i)`; for characters, `s.chars()`; for text, a slice: `s[a..b]`");
                        (HExprKind::Int(0), Ty::Error)
                    }
                    other => {
                        self.err(e.span, format!("{} can't be indexed", other.name()), "");
                        (HExprKind::Int(0), Ty::Error)
                    }
                }
            }
            ExprKind::Slice { base, start, end } => self.slice(cx, base, start.as_deref(), end.as_deref(), e.span),
            ExprKind::IfElse(c, a, b) => {
                let cv = self.cond(cx, c);
                let av = self.expr(cx, a, expected);
                let ty = match expected {
                    Some(t @ Ty::Opt(_)) => t.clone(),
                    _ => av.ty.clone(),
                };
                let av = self.fit(av, &ty, a.span, || "both branches of `if … then … else` have one type".into());
                let bv = self.expr(cx, b, Some(&ty));
                let bv = self.fit(bv, &ty, b.span, || "both branches of `if … then … else` have one type".into());
                (HExprKind::IfElse(Box::new(cv), Box::new(av), Box::new(bv)), ty)
            }
            ExprKind::Match { scrut, arms } => self.match_expr(cx, scrut, arms, expected, e.span),
        };
        HExpr { kind, ty }
    }

    /// `s[a..b]`, `s[a..]`, `s[..b]` (ADR 0010): a copy of the bytes a to b.
    fn slice(&mut self, cx: &mut FnCx, base: &Expr, start: Option<&Expr>, end: Option<&Expr>, span: Span) -> (HExprKind, Ty) {
        let s = self.expr(cx, base, None);
        let array = matches!(s.ty, Ty::Array(_));
        let mut bound = |c: &mut Self, x: &Expr| {
            if let ExprKind::Unary(UnOp::Neg, inner) = &x.kind {
                if let ExprKind::Int(_) = inner.kind {
                    if array {
                        c.err(x.span, "a slice bound counts elements from the start, never negative", "like `xs[xs.count() - 3..]`");
                    } else {
                        c.err(x.span, "a slice bound is a byte offset, never negative", "offsets count from the start: `s[s.byte_count() - 3..]`");
                    }
                }
            }
            let v = c.expr(cx, x, Some(&Ty::Int));
            c.expect_ty(&v.ty, &Ty::Int, x.span, || "slice bounds are ints".into());
            v
        };
        let a = match start {
            Some(x) => bound(self, x),
            None => HExpr { kind: HExprKind::Int(0), ty: Ty::Int },
        };
        let b = end.map(|x| bound(self, x));
        match s.ty {
            Ty::Str => match b {
                Some(b) => (HExprKind::Builtin(Builtin::Text(TextOp::Slice), vec![s, a, b]), Ty::Str),
                None => (HExprKind::Builtin(Builtin::Text(TextOp::SliceFrom), vec![s, a]), Ty::Str),
            },
            Ty::Array(_) => {
                let ty = s.ty.clone();
                match b {
                    Some(b) => (HExprKind::Builtin(Builtin::ArraySlice, vec![s, a, b]), ty),
                    None => (HExprKind::Builtin(Builtin::ArraySliceFrom, vec![s, a]), ty),
                }
            }
            Ty::Error => (HExprKind::Int(0), Ty::Error),
            other => {
                self.err(span, format!("{} can't be sliced", other.name()), "only strings and arrays can be sliced");
                (HExprKind::Int(0), Ty::Error)
            }
        }
    }

    pub(crate) fn index_expr(&mut self, cx: &mut FnCx, idx: &Expr) -> (HExpr, bool) {
        // Negative indices count from the end, but only as literals:
        // a variable index never pays for a sign check.
        if let ExprKind::Unary(UnOp::Neg, inner) = &idx.kind {
            if let ExprKind::Int(n) = inner.kind {
                if let Ok(n) = i64::try_from(-n) {
                    return (HExpr { kind: HExprKind::Int(n), ty: Ty::Int }, true);
                }
            }
        }
        let i = self.expr(cx, idx, Some(&Ty::Int));
        self.expect_ty(&i.ty, &Ty::Int, idx.span, || "indexes are ints".into());
        (i, false)
    }

    pub(crate) fn printable(&mut self, v: &HExpr, span: Span) {
        if v.ty == Ty::Unit {
            self.err(span, "this returns nothing, so there is nothing to show", "");
        } else if crate::args::lacks(&v.ty, bound::SHOW) {
            self.err(span, format!("{} can't be shown: a type parameter here has no `Show`", v.ty.name()), "add the constraint: `[T: Show]`");
        } else if self.gives_up(&v.ty, bound::SHOW).is_some() {
            self.err(span, format!("{} can't be shown", v.ty.name()), self.missing_help(&v.ty, bound::SHOW));
        }
    }

    /// Whether a run's report names a value of type `t` by its type
    /// rather than writing it out: it can't be shown, or isn't `Log`.
    pub(crate) fn unshown(&self, t: &Ty) -> bool {
        crate::args::lacks(t, bound::SHOW) || self.gives_up(t, bound::SHOW).is_some() || self.missing_bounds(t, bound::LOG).is_some()
    }

    /// What an `assert … fails` report shows, as a `str` (ADR 0093 T2):
    /// the value, `nothing`, or the name of a type that can't be shown.
    fn shown(&mut self, cx: &mut FnCx, value: &Expr, must_fail: bool) -> (HExprKind, Ty) {
        if let (true, ExprKind::Catch { value: call, .. }) = (must_fail, &value.kind) {
            cx.must_fail = Some(call.span);
        }
        let v = self.expr(cx, value, None);
        // The error of a call given a secret may hold it: its type is named.
        let secret = cx.fails_secret && !must_fail && matches!(&value.kind, ExprKind::Name(n) if n == fastc_syntax::parser::ASSERT_ERROR);
        let unseen = |c: &Self, t: &Ty| match secret && !c.unshown(t) {
            true => format!("a value of type {}, made from a secret, which can't be shown", t.name()),
            false => format!("a value of type {}, which can't be shown", t.name()),
        };
        if let (Ty::Errs(members), true) = (&v.ty, secret || self.unshown(&v.ty)) {
            // One of several errors: each is shown, or named by its type,
            // on its own.
            let members = members.clone();
            let mut arms = Vec::new();
            for (k, member) in members.iter().enumerate() {
                let id = self.declare(cx, "_shown", value.span, member.clone(), LocalKind::Pattern, false);
                cx.locals[id].used = true;
                let body = if secret || self.unshown(member) {
                    HExprKind::Str(unseen(self, member).into())
                } else {
                    HExprKind::Interp(vec![HPiece::Hole(HExpr { kind: HExprKind::Local(id), ty: member.clone() }, None)])
                };
                arms.push(HArm { pat: HPat::Member(k, Box::new(HPat::Bind(id))), guard: None, body: HArmBody::Expr(HExpr { kind: body, ty: Ty::Str }) });
            }
            return (HExprKind::Match { scrut: Box::new(v), arms }, Ty::Str);
        }
        let instead = if v.ty == Ty::Unit {
            "nothing".to_string()
        } else if secret || self.unshown(&v.ty) {
            // A panic's report is an operational diagnostic: what isn't
            // `Log` is named by its type, never written out.
            unseen(self, &v.ty)
        } else if must_fail && self.assert_touches_secret(cx, &v) {
            crate::log::NO_SECRET.to_string()
        } else {
            return (HExprKind::Interp(vec![HPiece::Hole(v, None)]), Ty::Str);
        };
        // Evaluated for its effects, then the text.
        let line = self.line(value.span);
        let body = HArmBody::Valued(HBlock { stmts: vec![HStmt { kind: HStmtKind::Expr(v), line }], end_line: line },
            Box::new(HExpr { kind: HExprKind::Str(instead.into()), ty: Ty::Str }));
        let truth = HExpr { kind: HExprKind::Bool(true), ty: Ty::Bool };
        (HExprKind::Match { scrut: Box::new(truth), arms: vec![HArm { pat: HPat::Wild, guard: None, body }] }, Ty::Str)
    }

    pub(crate) fn unknown_name_help(&self, cx: &FnCx, name: &str) -> String {
        let table = match name {
            "null" | "nil" | "None" | "undefined" | "NULL" => Some("an absent value is `none`, in a `T?`"),
            "True" | "TRUE" => Some("booleans are `true` and `false`"),
            "False" | "FALSE" => Some("booleans are `true` and `false`"),
            "self" | "this" => Some("fastc has no `self`; pass the value as a parameter"),
            _ => None,
        };
        if let Some(h) = table {
            return h.to_string();
        }
        if let Some(p) = self.sql.splicing.last() {
            return format!("predicate `{p}` sees only its parameters: add `{name}` to them and pass it at the `@{{…}}`");
        }
        // A module imported under another name (ADR 0116), except by the
        // compiler for a property test (ADR 0101).
        let renamed = self.modules.iter().filter(|(a, m)| a.as_str() != name && !a.starts_with("__") && m.path.rsplit('.').next() == Some(name)).min_by_key(|(a, _)| a.as_str());
        if let Some((alias, m)) = renamed {
            return format!("{} is imported as `{alias}` here: write `{alias}`", m.path);
        }
        let names: Vec<&str> = cx.scopes.iter().flatten().map(|&id| cx.locals[id].name.as_str()).collect();
        near_match(name, names).map(|m| format!("did you mean `{m}`?")).unwrap_or_default()
    }

    pub(crate) fn arith_op(&mut self, op: BinOp, l: &Ty, r: &Ty, lspan: Span, rspan: Span) -> Option<Arith> {
        use Arith::*;
        if l.has_error() || r.has_error() {
            return None;
        }
        let span = lspan.to(rspan);
        let sym = op.text();
        let res = match (op, l, r) {
            (BinOp::Shl, a, b) if a.is_integer() && b.is_integer() => Shl,
            (BinOp::Shr, a, b) if a.is_integer() && b.is_integer() => Shr,
            (BinOp::BitAnd, a, b) if a.is_integer() && a == b => BitAnd,
            (BinOp::BitOr, a, b) if a.is_integer() && a == b => BitOr,
            (BinOp::BitXor, a, b) if a.is_integer() && a == b => BitXor,
            (BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor, Ty::Bool, Ty::Bool) => {
                let help = match op {
                    BinOp::BitAnd => "for bools, use `and`",
                    BinOp::BitOr => "for bools, use `or`",
                    _ => "for bools, `a != b` is true when exactly one is",
                };
                self.err(span, format!("`{sym}` works on integers"), help);
                return None;
            }
            (BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr, a, b) if !(a.is_integer() && b.is_integer()) => {
                let other = if a.is_integer() { b } else { a };
                self.err(span, format!("`{sym}` works on integers, not {}", other.name()), "");
                return None;
            }
            (BinOp::Add, a, b) if a.is_integer() && a == b => IntAdd,
            (BinOp::Sub, a, b) if a.is_integer() && a == b => IntSub,
            (BinOp::Mul, a, b) if a.is_integer() && a == b => IntMul,
            (BinOp::Div, a, b) if a.is_integer() && a == b => IntDivFloat,
            (BinOp::IntDiv, a, b) if a.is_integer() && a == b => IntDiv,
            (BinOp::Mod, a, b) if a.is_integer() && a == b => IntMod,
            (_, a, b) if a.is_integer() && b.is_integer() => {
                self.err(span, format!("can't mix {} and {} in `{sym}`", a.name(), b.name()), format!("convert one side: `x.to({})`", a.name()));
                return None;
            }
            (BinOp::Add, Ty::Float, Ty::Float) => FloatAdd,
            (BinOp::Sub, Ty::Float, Ty::Float) => FloatSub,
            (BinOp::Mul, Ty::Float, Ty::Float) => FloatMul,
            (BinOp::Div, Ty::Float, Ty::Float) => FloatDiv,
            (BinOp::IntDiv | BinOp::Mod, Ty::Float, Ty::Float) => {
                self.err(span, format!("`{sym}` works on ints"), "for floats use `/`");
                return None;
            }
            (_, Ty::Int, Ty::Float) | (_, Ty::Float, Ty::Int) => {
                let help = if *l == Ty::Int { "convert the int: `x.to_float()`" } else { "convert the int on the right: `n.to_float()`" };
                self.err(span, format!("can't mix int and float in `{sym}`"), help);
                return None;
            }
            (BinOp::Add, Ty::Str, _) | (BinOp::Add, _, Ty::Str) => {
                self.err(span, "strings don't support `+`", "use interpolation: \"{a}{b}\"");
                return None;
            }
            (BinOp::Add, Ty::Array(_), _) => {
                self.err(span, "arrays don't support `+`", "add elements with `xs.push(x)`");
                return None;
            }
            _ => {
                let help = if matches!(l, Ty::Opt(_)) || matches!(r, Ty::Opt(_)) { "it may be `none`: use `?`, `catch`, `if let` or `match`" } else { "" };
                self.err(span, format!("`{sym}` doesn't work on {} and {}", l.name(), r.name()), help);
                return None;
            }
        };
        Some(res)
    }

    /// An integer literal: an `int`, or the integer type the context
    /// expects if the value fits it.
    fn int_literal(&mut self, v: i128, expected: Option<&Ty>, span: Span) -> (HExprKind, Ty) {
        match expected {
            Some(Ty::Decimal(d)) => self.whole_literal(v, *d, span),
            Some(Ty::Opt(t)) if matches!(**t, Ty::Decimal(_)) => self.int_literal(v, Some(t), span),
            Some(Ty::Fixed(f)) => {
                if !f.holds(v) {
                    let (lo, hi) = if f.signed() { (-(1i128 << (f.bits() - 1)), (1i128 << (f.bits() - 1)) - 1) } else { (0, (1i128 << f.bits()) - 1) };
                    self.err(span, format!("{v} doesn't fit in a {}", f.name()), format!("a {} holds {lo} to {hi}", f.name()));
                    return (HExprKind::Int(0), Ty::Error);
                }
                (HExprKind::Int(v as i64), Ty::Fixed(*f))
            }
            _ => match i64::try_from(v) {
                Ok(v) => (HExprKind::Int(v), Ty::Int),
                Err(_) => {
                    self.err(span, format!("{v} doesn't fit in an int"), "an int holds -9223372036854775808 to 9223372036854775807; for more, declare a `u64`");
                    (HExprKind::Int(0), Ty::Error)
                }
            },
        }
    }

    /// Both sides of a binary operator. A literal takes its type from the
    /// other side, so `1 + b` and `b + 1` work alike for a `b: byte`.
    fn operands(&mut self, cx: &mut FnCx, l: &Expr, r: &Expr, hint: Option<&Ty>) -> (HExpr, HExpr) {
        let literal = |e: &Expr| match &e.kind {
            ExprKind::Int(_) => true,
            ExprKind::Unary(UnOp::Neg, x) => matches!(x.kind, ExprKind::Int(_)),
            _ => false,
        };
        // A literal beside a decimal is the smallest decimal holding it.
        let point = |e: &Expr| match &e.kind {
            ExprKind::Float(..) => true,
            ExprKind::Unary(UnOp::Neg, x) => matches!(x.kind, ExprKind::Float(..)),
            _ => false,
        };
        if point(l) && !point(r) && !literal(r) {
            let b = self.expr(cx, r, Some(&Ty::Float));
            if let Ty::Decimal(_) = b.ty {
                if let Some(a) = self.literal_beside(l) {
                    return (a, b);
                }
            }
            return (self.expr(cx, l, hint), b);
        }
        if literal(l) && !literal(r) {
            let b = self.expr(cx, r, hint);
            if let Ty::Decimal(_) = b.ty {
                if let Some(a) = self.literal_beside(l) {
                    return (a, b);
                }
            }
            let a = self.expr(cx, l, Some(&b.ty));
            (a, b)
        } else {
            let a = self.expr(cx, l, hint);
            if let Ty::Decimal(_) = a.ty {
                if let Some(b) = self.literal_beside(r) {
                    return (a, b);
                }
            }
            let b = self.expr(cx, r, Some(&a.ty));
            (a, b)
        }
    }

    pub(crate) fn binary(&mut self, cx: &mut FnCx, op: BinOp, l: &Expr, r: &Expr, span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        match op {
            BinOp::And | BinOp::Or => {
                let a = self.expr(cx, l, Some(&Ty::Bool));
                let b = self.expr(cx, r, Some(&Ty::Bool));
                for (v, s) in [(&a, l.span), (&b, r.span)] {
                    if v.ty != Ty::Bool && !v.ty.has_error() {
                        self.err(s, format!("`{}` needs bools on both sides, found {}", op.text(), v.ty.name()), "compare explicitly, like `x != 0`");
                    }
                }
                let k = if op == BinOp::And { HExprKind::And(Box::new(a), Box::new(b)) } else { HExprKind::Or(Box::new(a), Box::new(b)) };
                (k, Ty::Bool)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                if matches!(l.kind, ExprKind::None) || matches!(r.kind, ExprKind::None) {
                    return self.compare_none(cx, op, l, r, span);
                }
                let (a, b) = self.operands(cx, l, r, None);
                if a.ty.has_error() || b.ty.has_error() {
                    return err;
                }
                let (a, b) = self.decimals_compared(a, b, span);
                if a.ty.has_error() {
                    return err;
                }
                if a.ty != b.ty {
                    let left_absent = matches!(&a.ty, Ty::Opt(t) if **t == b.ty);
                    let help = if left_absent { conversion_help(&a.ty, &b.ty) } else { conversion_help(&b.ty, &a.ty) };
                    self.err(span, format!("can't compare {} with {}", a.ty.name(), b.ty.name()), help);
                    return err;
                }
                let ordering = !matches!(op, BinOp::Eq | BinOp::Ne);
                match &a.ty {
                    Ty::Unit => {
                        self.err(span, "can't compare nothing", "");
                        return err;
                    }
                    t if self.holds_fn(t) || self.holds_handle(t) || (!ordering && self.eq_refusal(t, if op == BinOp::Eq { "==" } else { "!=" }).is_some()) => {
                        let (msg, help) = self.eq_refusal(t, if op == BinOp::Eq { "==" } else { "!=" }).expect("a refusal");
                        self.err(span, msg, help);
                        return err;
                    }
                    t if ordering && crate::args::lacks(t, bound::ORDERED) => {
                        self.err(span, format!("{} values have no order: a type parameter here has no `Ordered`", t.name()), "add the constraint: `[T: Ordered]`");
                        return err;
                    }
                    t if ordering && !t.ordered_in(&self.types) => {
                        self.err(span, format!("{} values have no order", t.name()), "ints, floats, decimals, strs and tuples of them can be compared with `<`");
                        return err;
                    }
                    _ => {}
                }
                let cmp = match op {
                    BinOp::Eq => Cmp::Eq,
                    BinOp::Ne => Cmp::Ne,
                    BinOp::Lt => Cmp::Lt,
                    BinOp::Le => Cmp::Le,
                    BinOp::Gt => Cmp::Gt,
                    _ => Cmp::Ge,
                };
                (HExprKind::Cmp(cmp, Box::new(a), Box::new(b)), Ty::Bool)
            }
            _ => {
                let hint = expected.filter(|t| t.is_integer() || **t == Ty::Float);
                // A shift's amount has its own type: `1 << n` takes the
                // context's type for the 1, never n's.
                let (a, b) = if matches!(op, BinOp::Shl | BinOp::Shr) {
                    let a = self.expr(cx, l, hint);
                    (a, self.expr(cx, r, None))
                } else {
                    self.operands(cx, l, r, hint)
                };
                // A record, sum or type parameter takes its operators
                // from functions (ADR 0120).
                if let Some(o) = crate::operator::Op::of_binary(op) {
                    if (Self::takes_operator(&a.ty) || Self::takes_operator(&b.ty)) && !a.ty.has_error() && !b.ty.has_error() {
                        return self.operator_call(o, vec![a, b], span);
                    }
                }
                if !a.ty.has_error() && !b.ty.has_error() && (matches!(a.ty, Ty::Decimal(_)) || matches!(b.ty, Ty::Decimal(_))) {
                    return self.decimal_binary(op, a, b, span);
                }
                match self.arith_op(op, &a.ty, &b.ty, l.span, r.span) {
                    Some(Arith::IntDiv | Arith::IntMod) if matches!(b.kind, HExprKind::Int(0)) => {
                        self.err(r.span, format!("`{}` by zero always panics", op.text()), "");
                        err
                    }
                    Some(Arith::Shl | Arith::Shr) if matches!(b.kind, HExprKind::Int(n) if n < 0 || n >= bits(&a.ty) as i64) => {
                        let w = bits(&a.ty);
                        self.err(r.span, format!("shifting {} by this always panics", a.ty.name()), format!("{} has {w} bits: shift by 0 to {}", a.ty.name(), w - 1));
                        err
                    }
                    Some(arith) => {
                        let ty = if arith.keeps_type() { a.ty.clone() } else { Ty::Float };
                        (HExprKind::Arith(arith, Box::new(a), Box::new(b)), ty)
                    }
                    None => err,
                }
            }
        }
    }
}

impl Checker<'_> {
    /// `x in c`, checked as `c.contains(x)`, so that `x` runs first (ADR
    /// 0133): it is bound before the call, unless the order can't show.
    fn left_first(&mut self, cx: &mut FnCx, (kind, ty): (HExprKind, Ty)) -> (HExprKind, Ty) {
        let (HExprKind::Builtin(_, sides) | HExprKind::Call(_, sides)) = &kind else { return (kind, ty) };
        let [c, x] = sides.as_slice() else { return (kind, ty) };
        let (sc, sx) = (steadiness(cx, c), steadiness(cx, x));
        if sx == Steady::Fixed || sc == Steady::Fixed || (sx != Steady::Acts && sc != Steady::Acts && (sx == Steady::Reads || sc != Steady::MayPanic)) {
            return (kind, ty);
        }
        let (HExprKind::Builtin(_, mut sides) | HExprKind::Call(_, mut sides)) = kind.clone() else { return (kind, ty) };
        let x = sides.pop().expect("two sides");
        let id = self.hidden(cx, "_x", x.ty.clone());
        sides.push(HExpr { kind: HExprKind::Local(id), ty: x.ty.clone() });
        let call = match kind {
            HExprKind::Builtin(b, _) => HExprKind::Builtin(b, sides),
            HExprKind::Call(f, _) => HExprKind::Call(f, sides),
            _ => unreachable!("matched above"),
        };
        (HExprKind::Inline { binds: vec![(id, x)], body: Box::new(HExpr { kind: call, ty: ty.clone() }), at: At::NONE }, ty)
    }

    /// `x == none` or `x != none`, either way round (ADR 0133): whether a
    /// value is there, read from the optional alone, so its `T` needs no
    /// `==`. It is the `match` a program could write.
    fn compare_none(&mut self, cx: &mut FnCx, op: BinOp, l: &Expr, r: &Expr, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let other = if matches!(l.kind, ExprKind::None) { r } else { l };
        if matches!(other.kind, ExprKind::None) {
            self.err(span, "`none` compared with itself says nothing", "compare an optional with it: `x == none`");
            return err;
        }
        let x = self.expr(cx, other, None);
        if x.ty.has_error() {
            return err;
        }
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            self.err(span, "`none` has no order", "`x == none` asks whether a value is there");
            return err;
        }
        if !matches!(x.ty, Ty::Opt(_)) {
            self.err(other.span, format!("this is never `none`: it is {}", x.ty.name()), "only a `T?` is compared with `none`");
            return err;
        }
        let arm = |pat, absent: bool| HArm { pat, guard: None, body: HArmBody::Expr(HExpr { kind: HExprKind::Bool(absent == (op == BinOp::Eq)), ty: Ty::Bool }) };
        (HExprKind::Match { scrut: Box::new(x), arms: vec![arm(HPat::None, true), arm(HPat::Wild, false)] }, Ty::Bool)
    }

    /// A `Secret[T]` given where its `T` is wanted: interpolating it
    /// writes `Secret(…)`, never the value, so the help names `.reveal()`.
    fn secret_help(&self, found: &Ty, expected: &Ty) -> Option<String> {
        if !self.is_known_type(found, crate::builtins::KnownType::Secret) {
            return None;
        }
        let (Ty::Record(r) | Ty::Sum(r)) = found else { return None };
        if r.args.first() == Some(expected) {
            Some("take the value out with `.reveal()` where it must be used; interpolating a `Secret` writes `Secret(…)`".into())
        } else {
            Some("a `Secret` holds its value until `.reveal()` takes it out; interpolating it writes `Secret(…)`".into())
        }
    }
}

pub(crate) fn conversion_help(found: &Ty, expected: &Ty) -> String {
    if let Some(help) = crate::decimal::decimal_help(found, expected) {
        return help;
    }
    match (found, expected) {
        (Ty::Opt(t), _) if **t == *expected => "it may be `none`: use `?`, `catch`, `if let` or `match`".into(),
        (Ty::Int, Ty::Float) => "convert with `.to_float()`".into(),
        (a, b) if a.is_integer() && b.is_integer() => format!("convert with `.to({})`", b.name()),
        (Ty::Float, Ty::Int) => "convert with `.to_int()` (it truncates)".into(),
        (_, Ty::Str) if *found != Ty::Unit => "use interpolation: \"{x}\"".into(),
        _ => String::new(),
    }
}

/// What running a value can show, from least to most.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Steady {
    /// The same wherever it runs: literals and variables never changed.
    Fixed,
    /// It reads a variable something else may change.
    Reads,
    /// It may also panic.
    MayPanic,
    /// It may do anything, such as print or change a variable.
    Acts,
}

fn steadiness(cx: &FnCx, e: &HExpr) -> Steady {
    let of = |xs: &[&HExpr], least: Steady| xs.iter().map(|x| steadiness(cx, x)).max().unwrap_or(least).max(least);
    match &e.kind {
        HExprKind::Int(_) | HExprKind::Decimal(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::None => Steady::Fixed,
        HExprKind::Local(id) => if cx.locals[*id].mutable { Steady::Reads } else { Steady::Fixed },
        HExprKind::Field(x, _) | HExprKind::Some(x) => of(&[x], Steady::Fixed),
        HExprKind::Array(xs) | HExprKind::Tuple(xs) => of(&xs.iter().collect::<Vec<_>>(), Steady::Fixed),
        HExprKind::Index { arr, index, .. } => of(&[arr, index], Steady::MayPanic),
        HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) => of(&[a, b], Steady::MayPanic),
        _ => Steady::Acts,
    }
}

/// The width in bits of an integer type.
fn bits(t: &Ty) -> u32 {
    match t {
        Ty::Fixed(f) => f.bits(),
        _ => 64,
    }
}
