//! User type declarations: records and sum types share one table. A record
//! is a type with one variant named like the type.

use super::*;

impl Checker<'_> {
    /// Declares every type before functions are resolved, so types can be
    /// used in any order.
    pub(crate) fn collect_types(&mut self, prog: &ast::Program) {
        // Type names and constructor names (record names and variant names)
        // share one namespace, so `Circle(…)` and `Circle` always mean one thing.
        let mut decls: Vec<&ast::TypeDecl> = Vec::new();
        for t in &prog.types {
            if !self.fresh_name(&t.name, t.name_span, "type") {
                continue;
            }
            self.type_ids.insert(t.name.clone(), decls.len());
            decls.push(t);
        }
        for (id, t) in decls.iter().enumerate() {
            match &t.body {
                ast::TypeBody::Record(_) => {
                    self.ctors.insert(t.name.clone(), (id, 0));
                }
                ast::TypeBody::Sum(vs) => {
                    for (tag, v) in vs.iter().enumerate() {
                        if self.fresh_name(&v.name, v.span, "variant") {
                            self.ctors.insert(v.name.clone(), (id, tag));
                        }
                    }
                }
            }
        }

        // Which types hold reference-counted parts, decided before any
        // field type is built (field types carry the answer).
        let mut drop = vec![false; decls.len()];
        loop {
            let mut changed = false;
            for (i, t) in decls.iter().enumerate() {
                if !drop[i] && variants_of(t).iter().flat_map(|(_, _, f)| f.iter()).any(|f| self.drops_syntactically(&f.ty, &drop)) {
                    drop[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.type_drop = drop;
        self.type_names = decls.iter().map(|t| t.name.clone()).collect();
        self.type_c = self.type_names.clone();
        self.type_sum = decls.iter().map(|t| matches!(t.body, ast::TypeBody::Sum(_))).collect();

        for t in &decls {
            if let ast::TypeBody::Record(fields) = &t.body {
                if fields.is_empty() {
                    self.err(t.name_span, format!("`{}` has no fields", t.name), "a record needs at least one field");
                }
            }
            let mut variants = Vec::new();
            for (name, _, params) in variants_of(t) {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for f in params {
                    if fields.iter().any(|(n, _)| *n == f.name) {
                        self.err(f.span, format!("field `{}` appears twice", f.name), "remove one of them");
                    }
                    let ty = self.resolve_type(&f.ty);
                    fields.push((f.name.clone(), ty));
                }
                variants.push(HVariant { c: name.clone(), name, fields });
            }
            let id = self.types.len();
            self.types.push(HType { name: t.name.clone(), c: t.name.clone(), sum: self.type_sum[id], variants, drop: self.type_drop[id], opaque: false });
        }

        self.check_map_keys();

        // A type can't contain itself by value: it would be infinitely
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

    /// Checks a new type or variant name: uppercase, and not taken.
    fn fresh_name(&mut self, name: &str, span: Span, what: &str) -> bool {
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            let mut fixed = name.to_string();
            fixed[..1].make_ascii_uppercase();
            let example = if what == "type" { format!("type {fixed}(…)") } else { fixed };
            self.err(span, format!("{what} names start with an uppercase letter"), format!("write `{example}`"));
        }
        if self.type_ids.contains_key(name) || self.ctors.contains_key(name) {
            self.err(span, format!("`{name}` is declared twice"), "types and variants share one set of names; rename one of them");
            return false;
        }
        true
    }

    fn drops_syntactically(&self, t: &TypeExpr, drop: &[bool]) -> bool {
        match t {
            TypeExpr::Array(..) | TypeExpr::Map(..) => true,
            TypeExpr::Opt(inner, _) => self.drops_syntactically(inner, drop),
            TypeExpr::Tuple(items, _) => items.iter().any(|t| self.drops_syntactically(t, drop)),
            TypeExpr::Name(n, _) => n == "str" || self.handle_id(n).is_some() || self.type_id_of(n).is_some_and(|id| drop[id]),
            TypeExpr::Fn(..) => true,
        }
    }

    fn contains_by_value(&self, from: usize, target: usize, seen: &mut Vec<bool>) -> bool {
        for v in &self.types[from].variants {
            for (_, ty) in &v.fields {
                for id in held_by_value(ty) {
                    if id == target {
                        return true;
                    }
                    if !seen[id] {
                        seen[id] = true;
                        if self.contains_by_value(id, target, seen) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    pub(crate) fn user_ty(&self, id: usize) -> Ty {
        let r = TyRef { id, name: self.type_names[id].clone(), c: self.type_c[id].clone(), drop: self.type_drop[id] };
        if self.type_sum[id] {
            Ty::Sum(r)
        } else {
            Ty::Record(r)
        }
    }

    /// "`x`, `y`": the fields of variant `tag` of type `id`, for help text.
    pub(crate) fn field_list(&self, id: usize, tag: usize) -> String {
        self.types[id].variants[tag].fields.iter().map(|(n, _)| format!("`{n}`")).collect::<Vec<_>>().join(", ")
    }

    /// "`Circle`, `Rect`": the variants of a sum type, for help text.
    pub(crate) fn variant_list(&self, id: usize) -> String {
        self.types[id].variants.iter().map(|v| format!("`{}`", v.name)).collect::<Vec<_>>().join(", ")
    }
}

/// (name, span, fields) for each variant; a record is its own single variant.
fn variants_of(t: &ast::TypeDecl) -> Vec<(String, Span, &[ast::Param])> {
    match &t.body {
        ast::TypeBody::Record(fields) => vec![(t.name.clone(), t.name_span, fields.as_slice())],
        ast::TypeBody::Sum(vs) => vs.iter().map(|v| (v.name.clone(), v.span, v.fields.as_slice())).collect(),
    }
}

/// The user types a value of type `t` holds inline, not behind a pointer:
/// optionals and tuples hold their parts by value, arrays don't.
pub(crate) fn held_by_value(t: &Ty) -> Vec<usize> {
    match t {
        Ty::Record(r) | Ty::Sum(r) => vec![r.id],
        Ty::Opt(inner) => held_by_value(inner),
        Ty::Tuple(ts) => ts.iter().flat_map(held_by_value).collect(),
        _ => Vec::new(),
    }
}

impl Checker<'_> {
    /// Dense global identities, with lexical type lookup in the declaring module.
    pub(crate) fn collect_module_types(
        &mut self, decls: &[(usize, &ast::TypeDecl)],
        scopes: &[HashMap<String, usize>],
        module_scopes: &[HashMap<String, ModuleScope>],
        module_keys: &[String],
    ) {
        self.type_names = decls.iter().map(|(_, t)| t.name.clone()).collect();
        self.type_c = decls.iter().enumerate().map(|(id, (module, t))|
            if id == 0 { t.name.clone() } else { format!("FCModuleType{}_{}", module_keys[*module], t.name) }).collect();
        self.type_sum = decls.iter().map(|(_, t)| matches!(t.body, ast::TypeBody::Sum(_))).collect();
        let mut drop = vec![false; decls.len()];
        loop {
            let mut changed = false;
            for (i, &(module, t)) in decls.iter().enumerate() {
                self.current_module = module;
                self.type_ids.clone_from(&scopes[module]);
                self.modules.clone_from(&module_scopes[module]);
                if !drop[i] && variants_of(t).iter().flat_map(|(_, _, fields)| fields.iter())
                    .any(|f| self.drops_syntactically(&f.ty, &drop)) {
                    drop[i] = true;
                    changed = true;
                }
            }
            if !changed { break; }
        }
        self.type_drop = drop;
        for (id, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            self.type_ids.clone_from(&scopes[module]);
            self.modules.clone_from(&module_scopes[module]);
            if matches!(&t.body, ast::TypeBody::Record(fields) if fields.is_empty()) {
                self.err(t.name_span, "a record needs at least one field", "");
            }
            let mut variants = Vec::new();
            for (name, _, params) in variants_of(t) {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for f in params {
                    if fields.iter().any(|(n, _)| n == &f.name) {
                        self.err(f.span, format!("field `{}` appears twice", f.name), "");
                    }
                    fields.push((f.name.clone(), self.resolve_type(&f.ty)));
                }
                variants.push(HVariant { c: name.clone(), name, fields });
            }
            self.types.push(HType { name: self.type_names[id].clone(), c: self.type_c[id].clone(),
                sum: self.type_sum[id], variants, drop: self.type_drop[id], opaque: false });
        }
        for (i, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            if self.contains_by_value(i, i, &mut vec![false; decls.len()]) {
                self.err(t.name_span, "type contains itself by value", "use an array for recursive storage");
            }
        }
        // Invalid recursive records must not reach recursive map-key validation.
        if self.diags.is_empty() { self.check_map_keys(); }
    }
}
