//! Building values of user types, field access, and places (the targets
//! of assignment and of `push`/`pop`).

use super::*;
use crate::call::methods_of;

impl Checker<'_> {
    // ------------------------------------------------------------ construction

    /// `Point(x: 1.0, y: 2.0)`, `Point(...p, y: 5.0)`, or a variant like
    /// `Circle(r: 1.0)`. A generic type's arguments come from the expected
    /// type, a spread, and the fields, in that order (ADR 0058).
    pub(crate) fn construct(&mut self, cx: &mut FnCx, id: usize, tag: usize, args: &[ast::Arg], span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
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
        if self.refuse_build(id, &format!("`{name}(…)` is written"), span) {
            for a in args {
                self.expr(cx, &a.value, None);
            }
            return err;
        }
        let mut binding = self.expected_args(id, expected);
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
            let mut fields = Vec::new();
            let values: Vec<&Expr> = args.iter().map(|a| &a.value).collect();
            for i in crate::args::check_order(&values, !binding.is_empty()) {
                let (label, fty) = &var.fields[i];
                let v = self.field_value(cx, values[i], fty, &mut binding, || format!("field `{label}` of {name}"));
                fields.push((i, v));
            }
            fields.sort_by_key(|(i, _)| *i);
            let Some((ty, targs)) = self.constructed_ty(id, &name, &binding, span) else { return err };
            for (fi, (_, fty)) in var.fields.iter().enumerate().skip(args.len()) {
                let fty = generic::subst(fty, &binding);
                fields.push((fi, self.field_default(id, tag, fi, &fty, &targs).expect("checked above")));
            }
            return if sum {
                (HExprKind::Variant { tag, fields }, ty)
            } else {
                (HExprKind::Record { spread: None, fields }, ty)
            };
        }
        let mut spread = None;
        // `...value` of another record type (ADR 0060): its fields by name.
        let mut source: Option<(HExpr, Vec<(String, Ty)>)> = None;
        let mut given = vec![false; var.fields.len()];
        let mut fields = Vec::new();
        let mut ok = true;
        let mut unnamed = false; // reported once per call
        let values: Vec<&Expr> = args.iter().map(|a| &a.value).collect();
        let order = crate::args::check_order(&values, !binding.is_empty());
        for &k in &order {
            let a = &args[k];
            if a.spread {
                if sum {
                    self.expr(cx, &a.value, None);
                    self.err(a.value.span, "`...` copies the fields of a record", format!("`{name}` is a variant of {}: list its fields", self.type_names[id]));
                    ok = false;
                    continue;
                }
                let pattern = self.own_ty(id);
                let known = (!binding.iter().any(Option::is_none)).then(|| generic::subst(&pattern, &binding));
                let v = self.expr(cx, &a.value, known.as_ref());
                if k != 0 {
                    self.err(a.value.span, "`...` must come first", format!("write `{name}(...value, field: …)`"));
                    ok = false;
                }
                if let Ty::Record(other) = &v.ty {
                    if self.refuse_look(other.id, "spreading one reads its fields, which is done", a.value.span) {
                        ok = false;
                        continue;
                    }
                    if other.id != id {
                        let from = generic::bind_args(&other.args);
                        let fields = self.types[other.id].fields().iter().map(|(n, t)| (n.clone(), generic::subst(t, &from))).collect();
                        source = Some((v, fields));
                        continue;
                    }
                }
                if !generic::unify(&pattern, &v.ty, &mut binding) {
                    let want = known.unwrap_or(pattern);
                    self.expect_ty(&v.ty, &want, a.value.span, || format!("`...` copies the fields of a record, and this is {}", v.ty.name()));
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
            let v = self.field_value(cx, &a.value, &fty, &mut binding, || format!("field `{label}` of {name}"));
            if given[fi] {
                self.err(*lspan, format!("field `{label}` is given twice"), "remove one of them");
                ok = false;
            }
            given[fi] = true;
            fields.push((fi, v));
        }
        // Back in the order written, which is the order they run in.
        let written: Vec<usize> = args.iter().filter_map(|a| a.label.as_ref()).filter_map(|(l, _)| var.fields.iter().position(|(n, _)| n == l)).collect();
        fields.sort_by_key(|(fi, _)| written.iter().position(|w| w == fi));
        let mut taken = Vec::new();
        if let Some((value, from)) = &source {
            let spread_span = args[0].value.span;
            let shown = match &args[0].value.kind {
                ExprKind::Name(n) => n.clone(),
                _ => "value".to_string(),
            };
            for (fi, (fname, fty)) in var.fields.iter().enumerate() {
                if given[fi] {
                    continue;
                }
                let want = generic::subst(fty, &binding);
                match from.iter().position(|(n, _)| n == fname) {
                    Some(j) if self.drops_rule(&value.ty, j, id, fi) => {
                        self.err(spread_span, format!("`{fname}` of {} has a `visible:` rule, and {name} has none for it: the spread would drop it", value.ty.name()),
                            // A skipped field can't have a rule: it's kept
                            // from JSON alone, not from `print` or a log.
                            if self.json_shapes.get(&id).is_some_and(|s| s.keys[0][fi].is_none()) {
                                format!("`skip:` keeps it out of JSON only; write it out where that is meant: `{name}(...{shown}, {fname}: …)`")
                            } else {
                                format!("give {name} a rule, `json(visible: [{fname}: …])`, or, where showing it is meant, write it out: `{name}(...{shown}, {fname}: {shown}.{fname})`")
                            });
                        ok = false;
                    }
                    Some(j) if generic::unify(fty, &from[j].1, &mut binding) => taken.push((fi, j, from[j].1.clone())),
                    Some(j) => {
                        self.err(spread_span, format!("`{fname}` of {} is {}, but {name}'s is {}", value.ty.name(), from[j].1.name(), want.name()),
                            format!("convert it: `{name}(...{shown}, {fname}: …)`"));
                        ok = false;
                    }
                    None if self.field_defaults.contains_key(&(id, tag, fi)) => {}
                    None => {
                        self.err(spread_span, format!("{} has no field `{fname}` for {name}", value.ty.name()), format!("give it: `{name}(...{shown}, {fname}: …)`"));
                        ok = false;
                    }
                }
                given[fi] = taken.last().is_some_and(|t| t.0 == fi);
            }
        }
        let missing: Vec<&str> = var.fields.iter().enumerate()
            .filter(|&(fi, _)| !given[fi] && spread.is_none() && !self.field_defaults.contains_key(&(id, tag, fi)))
            .map(|(_, (n, _))| n.as_str()).collect();
        if !missing.is_empty() && ok {
            let s = if missing.len() == 1 { "" } else { "s" };
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let add = missing.iter().map(|m| format!("{m}: …")).collect::<Vec<_>>().join(", ");
            self.err(span, format!("{name} is missing field{s} {list}"), format!("add `{add}`"));
            ok = false;
        }
        if !ok {
            return err;
        }
        let Some((ty, targs)) = self.constructed_ty(id, &name, &binding, span) else { return err };
        if spread.is_none() {
            for (fi, (_, fty)) in var.fields.iter().enumerate() {
                if !given[fi] {
                    let fty = generic::subst(fty, &binding);
                    fields.push((fi, self.field_default(id, tag, fi, &fty, &targs).expect("checked above")));
                }
            }
        }
        if let Some((value, _)) = source {
            // The value is made once, before the fields written out.
            let local = self.declare(cx, "_spread", args[0].value.span, value.ty.clone(), LocalKind::Var, false);
            cx.locals[local].used = true;
            cx.scopes.last_mut().expect("a scope").retain(|&l| l != local);
            let from = HExpr { kind: HExprKind::Local(local), ty: value.ty.clone() };
            for (fi, j, fty) in taken {
                fields.push((fi, HExpr { kind: HExprKind::Field(Box::new(from.clone()), j), ty: fty }));
            }
            let record = HExpr { kind: HExprKind::Record { spread: None, fields }, ty: ty.clone() };
            return (HExprKind::Inline { binds: vec![(local, value)], body: Box::new(record), at: At::NONE }, ty);
        }
        if sum {
            (HExprKind::Variant { tag, fields }, ty)
        } else {
            (HExprKind::Record { spread, fields }, ty)
        }
    }

    /// Whether field `j` of the record `from` is shown by a `visible:`
    /// rule and field `fi` of record type `to` isn't: taking it by a
    /// spread would drop the rule unseen (ADR 0061 section 4).
    fn drops_rule(&self, from: &Ty, j: usize, to: usize, fi: usize) -> bool {
        let ruled = |id: usize, i: usize| self.json_shapes.get(&id)
            .is_some_and(|s| s.visible.first().and_then(|fields| fields.get(i)).is_some_and(Option::is_some));
        matches!(from, Ty::Record(r) if ruled(r.id, j)) && !ruled(to, fi)
    }

    /// A field's value. While the field's type mentions a type parameter
    /// not yet known, the value says what it is.
    fn field_value(&mut self, cx: &mut FnCx, value: &Expr, fty: &Ty, binding: &mut [Option<Ty>], what: impl Fn() -> String) -> HExpr {
        if !generic::unbound(fty, binding) {
            let want = generic::subst(fty, binding);
            let v = self.expr(cx, value, Some(&want));
            return self.fit(v, &want, value.span, what);
        }
        let v = self.expr(cx, value, None);
        if !generic::unify(fty, &v.ty, binding) {
            let want = generic::subst(fty, binding);
            self.err(value.span, format!("{} is {}, but it must be {}", what(), v.ty.name(), want.name()),
                "the fields that share a type parameter must have the same type");
            return HExpr { kind: HExprKind::Int(0), ty: Ty::Error };
        }
        let want = generic::subst(fty, binding);
        // A function that can't fail, for one failing with `E`, binds `E`
        // to no errors: `constructed_ty` says so, naming `E`, rather than
        // a mismatch with an empty `fails`.
        if fails_with_nothing(&want) {
            return v;
        }
        self.fit(v, &want, value.span, what)
    }

    /// The type arguments of type `id` that the expected type gives: none
    /// known yet, unless it expects that type.
    pub(crate) fn expected_args(&self, id: usize, expected: Option<&Ty>) -> Vec<Option<Ty>> {
        match expected {
            Some(Ty::Record(r) | Ty::Sum(r)) if r.id == id && !r.args.is_empty() => r.args.iter().cloned().map(Some).collect(),
            _ => vec![None; self.type_generics.get(id).map_or(0, Vec::len)],
        }
    }

    /// Type `id` as its own fields see it: with its type parameters.
    fn own_ty(&self, id: usize) -> Ty {
        let params = self.type_generics.get(id).cloned().unwrap_or_default();
        self.user_ty_with(id, params.into_iter().map(Ty::Param).collect())
    }

    /// The type a constructor builds, with its type arguments, once each
    /// is known and meets its constraints. None after reporting why not.
    pub(crate) fn constructed_ty(&mut self, id: usize, name: &str, binding: &[Option<Ty>], span: Span) -> Option<(Ty, Vec<Ty>)> {
        let generics = self.type_generics.get(id).cloned().unwrap_or_default();
        let mut args = Vec::new();
        for (p, b) in generics.iter().zip(binding) {
            let Some(t) = b else {
                let example = generics.iter().map(|_| "int").collect::<Vec<_>>().join(", ");
                self.err(span, format!("can't tell what `{}` is in this `{name}`", p.name),
                    format!("say which type it builds, like `x: {}[{example}] = …`", self.type_names[id]));
                return None;
            };
            if t.has_error() {
                return None;
            }
            if *t == Ty::Errs(Vec::new()) {
                self.err(span, format!("`{}` stands for the errors of what's given to `{name}`, and none of it can fail", p.name),
                    format!("give a function that can fail, or say the errors: `x: {}[…] = …`; an empty set of errors isn't supported yet", self.type_names[id]));
                return None;
            }
            if let Some(missing) = self.missing_bounds(t, p.bounds) {
                self.err(span, format!("`{}` needs `{}` to be {}, and {} isn't", self.type_names[id], p.name, bound::names(missing).join(" and "), t.name()),
                    self.missing_help(t, missing));
                return None;
            }
            let owner = self.type_names[id].clone();
            if !self.satisfies_all(t, p, &owner, span) {
                return None;
            }
            args.push(t.clone());
        }
        Some((self.user_ty_with(id, args.clone()), args))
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
        if self.refuse_build(id, "`with` makes one", base.span) || self.refuse_look(id, "`with` reads its fields, which is done", base.span) {
            for (_, _, v) in fields {
                self.expr(cx, v, None);
            }
            return err;
        }
        let mut var = self.types[id].variants[0].clone();
        if let Ty::Record(r) = &b.ty {
            var.fields = self.fields_at(r, 0);
        }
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
    pub(crate) fn bare_ctor(&mut self, name: &str, span: Span, expected: Option<&Ty>) -> Option<(HExprKind, Ty)> {
        let &(id, tag) = self.ctors.get(name)?;
        let var = &self.types[id].variants[tag];
        if self.types[id].sum && var.fields.is_empty() {
            let binding = self.expected_args(id, expected);
            return Some(match self.constructed_ty(id, name, &binding, span) {
                Some((ty, _)) => (HExprKind::Variant { tag, fields: Vec::new() }, ty),
                None => (HExprKind::Int(0), Ty::Error),
            });
        }
        let example = var.fields.iter().map(|(n, _)| format!("{n}: …")).collect::<Vec<_>>().join(", ");
        self.err(span, format!("`{name}` needs its fields"), format!("write `{name}({example})`"));
        Some((HExprKind::Int(0), Ty::Error))
    }

    // ------------------------------------------------------------ fields

    pub(crate) fn field(&mut self, cx: &mut FnCx, base: &Expr, name: &str, name_span: Span, expected: Option<&Ty>) -> (HExprKind, Ty) {
        if let ExprKind::Name(alias) = &base.kind {
            if let Some(found) = self.qualified_value(cx, alias, name, base.span.to(name_span), expected) {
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
        let r = match ty {
            Ty::Record(r) => r,
            Ty::Tuple(ts) => return name.parse::<usize>().ok().and_then(|i| Some((i, ts.get(i)?.clone()))),
            _ => return None,
        };
        let fields = self.fields_at(r, 0);
        fields.iter().position(|(n, _)| n == name).map(|i| (i, fields[i].1.clone()))
    }

    fn field_of(&mut self, ty: &Ty, name: &str, span: Span) -> Option<(usize, Ty)> {
        match ty {
            Ty::Error => None,
            Ty::Record(r) => {
                let fields = self.fields_at(r, 0);
                if self.refuse_look(r.id, "its fields are read", span) {
                    return None;
                }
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
                let methods = methods_of(other);
                let help = if methods.contains(&name) {
                    format!("`{name}` is a method: write `.{name}()`")
                } else if matches!(name, "length" | "len" | "size") && methods.contains(&"count") {
                    "use `.count()`".to_string()
                } else {
                    String::new()
                };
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
                None if self.const_index.contains_key(n.as_str()) => {
                    self.err(e.span, format!("`{n}` is a constant, so it can't change"), "copy it into a variable: `mut x = …`");
                    None
                }
                None => {
                    self.err(e.span, format!("`{n}` is not defined"), format!("declare it first: `mut {n} = …`"));
                    None
                }
            },
            ExprKind::Field { base, name, name_span } => {
                let (mut p, t) = self.place(cx, base)?;
                if matches!(&t, Ty::Record(r) if self.refuse_build(r.id, "its fields are changed", *name_span)) {
                    return None;
                }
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
                    Ty::Array(et) | Ty::Block(et) => *et,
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

/// Whether `t` is, or holds, a result failing with no errors: what a
/// function type failing with `E` becomes once `E` is bound to none.
fn fails_with_nothing(t: &Ty) -> bool {
    match t {
        Ty::Fail(_, es) => es.is_empty(),
        Ty::Fn(ps, r) => ps.iter().any(fails_with_nothing) || fails_with_nothing(r),
        Ty::Array(x) | Ty::Opt(x) => fails_with_nothing(x),
        Ty::Tuple(xs) => xs.iter().any(fails_with_nothing),
        Ty::Map(k, v) => fails_with_nothing(k) || fails_with_nothing(v),
        _ => false,
    }
}
