//! Building values of user types, field access, and places (the targets
//! of assignment and of `push`/`pop`).

use super::*;
use crate::call::methods_of;

impl Checker<'_> {
    // ------------------------------------------------------------ construction

    /// `Point(x: 1.0, y: 2.0)`, `Point(...p, y: 5.0)`, or a variant like
    /// `Circle(r: 1.0)`.
    pub(crate) fn construct(&mut self, cx: &mut FnCx, id: usize, tag: usize, args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let ty = self.user_ty(id);
        let sum = self.types[id].sum;
        let var = self.types[id].variants[tag].clone();
        let name = var.name.clone();
        if sum && var.fields.is_empty() {
            for a in args {
                self.expr(cx, &a.value, None);
            }
            self.err(span, format!("`{name}` has no fields"), format!("write `{name}` without parentheses"));
            return err;
        }
        // Positional construction uses declaration order and the same typed HIR
        // as named construction. Mixing modes would obscure field identity.
        if args.iter().any(|a| a.label.is_none() && !a.spread) {
            if args.iter().any(|a| a.label.is_some() || a.spread) {
                self.err(span, "cannot mix positional fields with named fields or spread", "use all positional fields or all named fields");
                return err;
            }
            // Trailing fields left out take their defaults (ADR 0055).
            let defaulted = (args.len()..var.fields.len()).all(|fi| self.field_defaults.contains_key(&(id, tag, fi)));
            if args.len() > var.fields.len() || !defaulted {
                self.err(span, format!("{name} expects {} fields, found {}", var.fields.len(), args.len()), "supply every field in declaration order");
                return err;
            }
            let mut fields: Vec<(usize, HExpr)> = args.iter().zip(&var.fields).enumerate().map(|(i, (a, (label, fty)))| {
                let v = self.expr(cx, &a.value, Some(fty));
                (i, self.fit(v, fty, a.value.span, || format!("field `{label}` of {name}")))
            }).collect();
            for (fi, (_, fty)) in var.fields.iter().enumerate().skip(args.len()) {
                fields.push((fi, self.field_default(id, tag, fi, fty).expect("checked above")));
            }
            return if sum {
                (HExprKind::Variant { tag, fields }, ty)
            } else {
                (HExprKind::Record { spread: None, fields }, ty)
            };
        }
        let mut spread = None;
        let mut given = vec![false; var.fields.len()];
        let mut fields = Vec::new();
        let mut ok = true;
        let mut unnamed = false; // reported once per call
        for (k, a) in args.iter().enumerate() {
            if a.spread {
                if sum {
                    self.expr(cx, &a.value, None);
                    self.err(a.value.span, "`...` copies the fields of a record", format!("`{name}` is a variant of {}: list its fields", ty.name()));
                    ok = false;
                    continue;
                }
                let v = self.expr(cx, &a.value, Some(&ty));
                self.expect_ty(&v.ty, &ty, a.value.span, || format!("`...` copies the fields of another {name}"));
                if k != 0 {
                    self.err(a.value.span, "`...` must come first", format!("write `{name}(...value, field: …)`"));
                    ok = false;
                }
                spread = Some(Box::new(v));
                continue;
            }
            let Some((label, lspan)) = &a.label else {
                self.expr(cx, &a.value, None);
                if !unnamed {
                    let example = var.fields.iter().map(|(n, _)| format!("{n}: …")).collect::<Vec<_>>().join(", ");
                    self.err(a.value.span, format!("{name} fields are given by name"), format!("write `{name}({example})`"));
                }
                unnamed = true;
                ok = false;
                continue;
            };
            let Some(fi) = var.fields.iter().position(|(n, _)| n == label) else {
                self.expr(cx, &a.value, None);
                let help = near_match(label, var.fields.iter().map(|(n, _)| n.as_str()))
                    .map(|m| format!("did you mean `{m}`?"))
                    .unwrap_or_else(|| format!("{name} has {}", self.field_list(id, tag)));
                self.err(*lspan, format!("{name} has no field `{label}`"), help);
                ok = false;
                continue;
            };
            let fty = var.fields[fi].1.clone();
            let v = self.expr(cx, &a.value, Some(&fty));
            let v = self.fit(v, &fty, a.value.span, || format!("field `{label}` of {name}"));
            if given[fi] {
                self.err(*lspan, format!("field `{label}` is given twice"), "remove one of them");
                ok = false;
            }
            given[fi] = true;
            fields.push((fi, v));
        }
        if spread.is_none() {
            for (fi, (_, fty)) in var.fields.iter().enumerate() {
                if let Some(d) = self.field_default(id, tag, fi, fty).filter(|_| !given[fi]) {
                    given[fi] = true;
                    fields.push((fi, d));
                }
            }
        }
        let missing: Vec<&str> = var.fields.iter().zip(&given).filter(|(_, &g)| !g).map(|((n, _), _)| n.as_str()).collect();
        if spread.is_none() && !missing.is_empty() && ok {
            let s = if missing.len() == 1 { "" } else { "s" };
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let add = missing.iter().map(|m| format!("{m}: …")).collect::<Vec<_>>().join(", ");
            self.err(span, format!("{name} is missing field{s} {list}"), format!("add `{add}`"));
            ok = false;
        }
        if !ok {
            return err;
        }
        if sum {
            (HExprKind::Variant { tag, fields }, ty)
        } else {
            (HExprKind::Record { spread, fields }, ty)
        }
    }

    /// `value with (field: v, …)`: a copy of a record with fields changed,
    /// built like `Name(...value, field: v)` (ADR 0055).
    pub(crate) fn with_fields(&mut self, cx: &mut FnCx, base: &Expr, fields: &[(String, Span, Expr)], expected: Option<&Ty>) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let b = self.expr(cx, base, expected);
        let id = match &b.ty {
            Ty::Record(r) => r.id,
            other => {
                if !other.has_error() {
                    let help = if matches!(other, Ty::Sum(_)) { "build the variant you want, inside the `match` arm that found it" } else { "" };
                    self.err(base.span, format!("`with` changes a record's fields, but this is {}", other.name()), help);
                }
                for (_, _, v) in fields {
                    self.expr(cx, v, None);
                }
                return err;
            }
        };
        let var = self.types[id].variants[0].clone();
        let mut out: Vec<(usize, HExpr)> = Vec::new();
        let mut ok = true;
        for (label, lspan, value) in fields {
            let Some(fi) = var.fields.iter().position(|(n, _)| n == label) else {
                self.expr(cx, value, None);
                let help = near_match(label, var.fields.iter().map(|(n, _)| n.as_str()))
                    .map(|m| format!("did you mean `{m}`?"))
                    .unwrap_or_else(|| format!("{} has {}", var.name, self.field_list(id, 0)));
                self.err(*lspan, format!("{} has no field `{label}`", var.name), help);
                ok = false;
                continue;
            };
            if out.iter().any(|(i, _)| *i == fi) {
                self.err(*lspan, format!("field `{label}` is given twice"), "remove one of them");
                ok = false;
            }
            let fty = var.fields[fi].1.clone();
            let v = self.expr(cx, value, Some(&fty));
            out.push((fi, self.fit(v, &fty, value.span, || format!("field `{label}` of {}", var.name))));
        }
        if !ok {
            return err;
        }
        let ty = b.ty.clone();
        (HExprKind::Record { spread: Some(Box::new(b)), fields: out }, ty)
    }

    /// A constructor named without parentheses: a variant with no fields,
    /// like `Red`. `None` when `name` is no constructor.
    pub(crate) fn bare_ctor(&mut self, name: &str, span: Span) -> Option<(HExprKind, Ty)> {
        let &(id, tag) = self.ctors.get(name)?;
        let var = &self.types[id].variants[tag];
        if self.types[id].sum && var.fields.is_empty() {
            return Some((HExprKind::Variant { tag, fields: Vec::new() }, self.user_ty(id)));
        }
        let example = var.fields.iter().map(|(n, _)| format!("{n}: …")).collect::<Vec<_>>().join(", ");
        self.err(span, format!("`{name}` needs its fields"), format!("write `{name}({example})`"));
        Some((HExprKind::Int(0), Ty::Error))
    }

    // ------------------------------------------------------------ fields

    pub(crate) fn field(&mut self, cx: &mut FnCx, base: &Expr, name: &str, name_span: Span) -> (HExprKind, Ty) {
        if let ExprKind::Name(alias) = &base.kind {
            if let Some(found) = self.qualified_value(cx, alias, name, base.span.to(name_span)) {
                return found;
            }
        }
        let b = self.expr(cx, base, None);
        match self.field_of(&b.ty, name, name_span) {
            Some((i, ty)) => (HExprKind::Field(Box::new(b), i), ty),
            None => (HExprKind::Int(0), Ty::Error),
        }
    }

    /// The index and type of field `name` of `ty`, or an error.
    /// A record's field by name, without reporting anything.
    pub(crate) fn field_lookup(&self, ty: &Ty, name: &str) -> Option<(usize, Ty)> {
        let Ty::Record(r) = ty else { return None };
        let fields = self.types[r.id].fields();
        fields.iter().position(|(n, _)| n == name).map(|i| (i, fields[i].1.clone()))
    }

    fn field_of(&mut self, ty: &Ty, name: &str, span: Span) -> Option<(usize, Ty)> {
        match ty {
            Ty::Error => None,
            Ty::Record(r) => {
                let fields = self.types[r.id].fields();
                if let Some(i) = fields.iter().position(|(n, _)| n == name) {
                    return Some((i, fields[i].1.clone()));
                }
                let help = if self.fn_index.contains_key(name) {
                    format!("`{name}` is a function: write `.{name}()`")
                } else {
                    near_match(name, fields.iter().map(|(n, _)| n.as_str()))
                        .map(|m| format!("did you mean `{m}`?"))
                        .unwrap_or_else(|| format!("{} has {}", r.name, self.field_list(r.id, 0)))
                };
                self.err(span, format!("{} has no field `{name}`", r.name), help);
                None
            }
            Ty::Tuple(ts) => match name.parse::<usize>() {
                Ok(i) if i < ts.len() => Some((i, ts[i].clone())),
                _ => {
                    self.err(span, format!("{} has no part `{name}`", ty.name()), format!("its parts are `.0` to `.{}`", ts.len() - 1));
                    None
                }
            },
            Ty::Sum(r) => {
                let list = self.variant_list(r.id);
                self.err(span, format!("{} has no field `{name}`: it's one of {list}", r.name), "use `match` to get at the fields of each variant");
                None
            }
            other => {
                let help = if methods_of(other).contains(&name) { format!("`{name}` is a method: write `.{name}()`") } else { String::new() };
                self.err(span, format!("{} has no field `{name}`", other.name()), help);
                None
            }
        }
    }

    // ------------------------------------------------------------ places

    /// Resolves an assignment target or a `push`/`pop` receiver: a variable
    /// followed by `.field` and `[index]` steps. Reports unknown names and
    /// bad steps; the caller checks mutability.
    pub(crate) fn place(&mut self, cx: &mut FnCx, e: &Expr) -> Option<(Place, Ty)> {
        match &e.kind {
            ExprKind::Name(n) => match self.lookup(cx, n) {
                Some(id) => Some((Place { local: id, path: Vec::new() }, cx.locals[id].ty.clone())),
                None => {
                    self.err(e.span, format!("`{n}` is not defined"), format!("declare it first: `mut {n} = …`"));
                    None
                }
            },
            ExprKind::Field { base, name, name_span } => {
                let (mut p, t) = self.place(cx, base)?;
                let (i, ty) = self.field_of(&t, name, *name_span)?;
                p.path.push(Step::Field(i));
                Some((p, ty))
            }
            ExprKind::Index(base, idx) => {
                let (mut p, t) = self.place(cx, base)?;
                let elem = match t {
                    Ty::Map(k, v) => {
                        let key = self.expr(cx, idx, Some(&k));
                        let key = self.fit(key, &k, idx.span, || "map key".into());
                        p.path.push(Step::Key(key));
                        return Some((p, *v));
                    }
                    Ty::Array(et) => *et,
                    Ty::Error => return None,
                    Ty::Str => {
                        self.err(e.span, "strings can't be changed in place", "build a new one with interpolation");
                        return None;
                    }
                    other => {
                        self.err(e.span, format!("{} can't be indexed", other.name()), "");
                        return None;
                    }
                };
                let (index, from_end) = self.index_expr(cx, idx);
                p.path.push(Step::Index { index, from_end });
                Some((p, elem))
            }
            _ => {
                self.err(e.span, "can't change this", "only a variable, `xs[i]`, `m[k]` or `p.field` can be changed");
                None
            }
        }
    }

    pub(crate) fn is_place(e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Index(..))
    }
}
