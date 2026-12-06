//! Records: declarations, construction, field access, and places (the
//! targets of assignment and of `push`/`pop`).

use super::*;
use crate::call::methods_of;

impl Checker<'_> {
    /// Declares every record before functions are resolved, so types can be
    /// used in any order.
    pub(crate) fn collect_types(&mut self, prog: &ast::Program) {
        let mut decls: Vec<&ast::TypeDecl> = Vec::new();
        for t in &prog.types {
            if !t.name.starts_with(|c: char| c.is_ascii_uppercase()) {
                let mut fixed = t.name.clone();
                fixed[..1].make_ascii_uppercase();
                self.err(t.name_span, "type names start with an uppercase letter", format!("write `type {fixed}(…)`"));
            }
            if self.types.contains_key(&t.name) {
                self.err(t.name_span, format!("`{}` is declared twice", t.name), "rename one of them");
                continue;
            }
            self.types.insert(t.name.clone(), decls.len());
            decls.push(t);
        }

        // Which records hold reference-counted parts, decided before any
        // field type is built (field types carry the answer).
        let mut drop = vec![false; decls.len()];
        loop {
            let mut changed = false;
            for (i, t) in decls.iter().enumerate() {
                if !drop[i] && t.fields.iter().any(|f| self.drops_syntactically(&f.ty, &drop)) {
                    drop[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.rec_drop = drop;
        self.rec_names = decls.iter().map(|t| t.name.clone()).collect();

        for t in &decls {
            if t.fields.is_empty() {
                self.err(t.name_span, format!("`{}` has no fields", t.name), "a record needs at least one field");
            }
            let mut fields: Vec<(String, Ty)> = Vec::new();
            for f in &t.fields {
                if fields.iter().any(|(n, _)| *n == f.name) {
                    self.err(f.span, format!("field `{}` appears twice", f.name), "remove one of them");
                }
                let ty = self.resolve_type(&f.ty);
                fields.push((f.name.clone(), ty));
            }
            let id = self.records.len();
            self.records.push(HRecord { name: t.name.clone(), fields, drop: self.rec_drop[id] });
        }

        // A record can't contain itself by value: it would be infinitely
        // large. Through an array is fine.
        for (i, t) in decls.iter().enumerate() {
            if self.contains_by_value(i, i, &mut vec![false; decls.len()]) {
                self.err(
                    t.name_span,
                    format!("`{}` contains itself, so it would be infinitely large", t.name),
                    format!("hold it in an array instead, like `items: [{}]`", t.name),
                );
            }
        }
    }

    fn drops_syntactically(&self, t: &TypeExpr, drop: &[bool]) -> bool {
        match t {
            TypeExpr::Array(..) => true,
            TypeExpr::Name(n, _) => n == "str" || self.types.get(n).is_some_and(|&id| drop[id]),
        }
    }

    fn contains_by_value(&self, from: usize, target: usize, seen: &mut Vec<bool>) -> bool {
        for (_, ty) in &self.records[from].fields {
            if let Ty::Record(r) = ty {
                if r.id == target {
                    return true;
                }
                if !seen[r.id] {
                    seen[r.id] = true;
                    if self.contains_by_value(r.id, target, seen) {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(crate) fn rec_ty(&self, id: usize) -> Ty {
        Ty::Record(RecTy { id, name: self.rec_names[id].clone(), drop: self.rec_drop[id] })
    }

    fn field_list(&self, id: usize) -> String {
        self.records[id].fields.iter().map(|(n, _)| format!("`{n}`")).collect::<Vec<_>>().join(", ")
    }

    // ------------------------------------------------------------ construction

    /// `Point(x: 1.0, y: 2.0)` or `Point(...p, y: 5.0)`.
    pub(crate) fn construct(&mut self, cx: &mut FnCx, id: usize, args: &[ast::Arg], span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        let ty = self.rec_ty(id);
        let rec = self.records[id].clone();
        let mut spread = None;
        let mut given = vec![false; rec.fields.len()];
        let mut fields = Vec::new();
        let mut ok = true;
        let mut unnamed = false; // reported once per call
        for (k, a) in args.iter().enumerate() {
            if a.spread {
                let v = self.expr(cx, &a.value, Some(&ty));
                self.expect_ty(&v.ty, &ty, a.value.span, || format!("`...` copies the fields of another {}", rec.name));
                if k != 0 {
                    self.err(a.value.span, "`...` must come first", format!("write `{}(...value, field: …)`", rec.name));
                    ok = false;
                }
                spread = Some(Box::new(v));
                continue;
            }
            let Some((label, lspan)) = &a.label else {
                self.expr(cx, &a.value, None);
                if !unnamed {
                    let example = rec.fields.iter().map(|(n, _)| format!("{n}: …")).collect::<Vec<_>>().join(", ");
                    self.err(a.value.span, format!("{} fields are given by name", rec.name), format!("write `{}({example})`", rec.name));
                }
                unnamed = true;
                ok = false;
                continue;
            };
            let Some(fi) = rec.fields.iter().position(|(n, _)| n == label) else {
                self.expr(cx, &a.value, None);
                let help = near_match(label, rec.fields.iter().map(|(n, _)| n.as_str()))
                    .map(|m| format!("did you mean `{m}`?"))
                    .unwrap_or_else(|| format!("{} has {}", rec.name, self.field_list(id)));
                self.err(*lspan, format!("{} has no field `{label}`", rec.name), help);
                ok = false;
                continue;
            };
            let fty = rec.fields[fi].1.clone();
            let v = self.expr(cx, &a.value, Some(&fty));
            self.expect_ty(&v.ty, &fty, a.value.span, || format!("field `{label}` of {}", rec.name));
            if given[fi] {
                self.err(*lspan, format!("field `{label}` is given twice"), "remove one of them");
                ok = false;
            }
            given[fi] = true;
            fields.push((fi, v));
        }
        let missing: Vec<&str> = rec.fields.iter().zip(&given).filter(|(_, &g)| !g).map(|((n, _), _)| n.as_str()).collect();
        if spread.is_none() && !missing.is_empty() && ok {
            let s = if missing.len() == 1 { "" } else { "s" };
            let list = missing.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ");
            let add = missing.iter().map(|m| format!("{m}: …")).collect::<Vec<_>>().join(", ");
            self.err(span, format!("{} is missing field{s} {list}", rec.name), format!("add `{add}`"));
            ok = false;
        }
        if !ok {
            return err;
        }
        (HExprKind::Record { spread, fields }, ty)
    }

    // ------------------------------------------------------------ fields

    pub(crate) fn field(&mut self, cx: &mut FnCx, base: &Expr, name: &str, name_span: Span) -> (HExprKind, Ty) {
        let b = self.expr(cx, base, None);
        match self.field_of(&b.ty, name, name_span) {
            Some((i, ty)) => (HExprKind::Field(Box::new(b), i), ty),
            None => (HExprKind::Int(0), Ty::Error),
        }
    }

    /// The index and type of field `name` of `ty`, or an error.
    fn field_of(&mut self, ty: &Ty, name: &str, span: Span) -> Option<(usize, Ty)> {
        match ty {
            Ty::Error => None,
            Ty::Record(r) => {
                let rec = &self.records[r.id];
                if let Some(i) = rec.fields.iter().position(|(n, _)| n == name) {
                    return Some((i, rec.fields[i].1.clone()));
                }
                let help = if self.fn_index.contains_key(name) {
                    format!("`{name}` is a function: write `.{name}()`")
                } else {
                    near_match(name, rec.fields.iter().map(|(n, _)| n.as_str()))
                        .map(|m| format!("did you mean `{m}`?"))
                        .unwrap_or_else(|| format!("{} has {}", r.name, self.field_list(r.id)))
                };
                self.err(span, format!("{} has no field `{name}`", r.name), help);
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
                self.err(e.span, "can't change this", "only a variable, `xs[i]` or `p.field` can be changed");
                None
            }
        }
    }

    pub(crate) fn is_place(e: &Expr) -> bool {
        matches!(e.kind, ExprKind::Name(_) | ExprKind::Field { .. } | ExprKind::Index(..))
    }
}
