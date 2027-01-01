//! User type declarations: records and sum types share one table. A record
//! is a type with one variant named like the type.

use super::*;

impl Checker<'_> {
    /// Reports that `other` names no type, with the likely one.
    pub(crate) fn unknown_type(&mut self, other: &str, span: Span) -> Ty {
        let help = match other {
            "string" | "String" => "the string type is `str`".to_string(),
            "number" => "fastc has `int` and `float`".to_string(),
            "integer" | "i64" | "isize" | "long" => "`int` is the 64-bit integer".to_string(),
            "u8" | "uint8_t" | "char" => "the unsigned 8-bit integer is `byte`".to_string(),
            "usize" => "sizes and indexes are `int`".to_string(),
            "double" | "f64" | "f32" => "use `float`".to_string(),
            "boolean" | "Bool" => "use `bool`".to_string(),
            "void" | "None" | "unit" | "Unit" | "()" => "leave out `-> …` for a function that returns nothing".to_string(),
            "Array" | "Vec" | "list" | "List" => "arrays are written `[T]`, like `[int]`".to_string(),
            _ if self.ctors.contains_key(other) => {
                let (id, _) = self.ctors[other];
                format!("`{other}` is a variant of `{}`; use that type", self.type_names[id])
            }
            // Only types in scope: another module's private type would
            // still be unknown here.
            _ => near_match(other, BUILTIN_TYPES.iter().copied().chain(self.type_names.iter().enumerate()
                    .filter(|(id, n)| self.type_ids.get(*n) == Some(id)).map(|(_, s)| s.as_str())))
                .map(|m| format!("did you mean `{m}`?"))
                .unwrap_or_default(),
        };
        self.err(span, format!("unknown type `{other}`"), help);
        Ty::Error
    }

    /// Declares every type before functions are resolved, so types can be
    /// used in any order.
    pub(crate) fn collect_types(&mut self, prog: &ast::Program) {
        // Type names and constructor names (record names and variant names)
        // share one namespace, so `Circle(…)` and `Circle` always mean one thing.
        let mut decls: Vec<&ast::TypeDecl> = Vec::new();
        for t in &prog.types {
            if !self.fresh_name(&t.name, t.name_span) {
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
                        if let Some((message, help)) = lowercase_variant(&v.name) {
                            self.err(v.span, message, help);
                        }
                        let taken = self.ctors.get(&v.name).map(|&(other, _)| decls[other].name.as_str());
                        if let Some((message, help)) = case_clash(&v.name, &t.name, self.type_ids.contains_key(&v.name), taken) {
                            self.err(v.span, message, help);
                        } else {
                            self.ctors.insert(v.name.clone(), (id, tag));
                        }
                    }
                }
                ast::TypeBody::Interface(_) => {}
            }
        }

        // Which types hold reference-counted parts (or Secret values that
        // must be zeroized on drop), decided before any field type is built.
        let mut drop = vec![false; decls.len()];
        let mut secret = vec![false; decls.len()];
        if let Some(&sid) = self.known_types.get(&crate::builtins::KnownType::Secret) {
            if sid < decls.len() {
                drop[sid] = true;
                secret[sid] = true;
            }
        }
        loop {
            let mut changed = false;
            for (i, t) in decls.iter().enumerate() {
                if !drop[i] && variants_of(t).iter().flat_map(|(_, _, f)| f.iter()).any(|f| self.drops_syntactically(&f.ty, &drop)) {
                    drop[i] = true;
                    changed = true;
                }
                if !secret[i] && variants_of(t).iter().flat_map(|(_, _, f)| f.iter()).any(|f| self.secrets_syntactically(&f.ty, &secret)) {
                    secret[i] = true;
                    drop[i] = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        self.type_drop = drop;
        self.type_secret = secret;
        self.type_iface = decls.iter().map(|t| matches!(t.body, ast::TypeBody::Interface(_))).collect();
        self.type_modules = vec![0; decls.len()];
        self.declare_type_params(decls.iter().copied());
        self.type_names = decls.iter().map(|t| t.name.clone()).collect();
        self.type_c = self.type_names.clone();
        self.type_sum = decls.iter().map(|t| matches!(t.body, ast::TypeBody::Sum(_))).collect();
        self.type_access = decls.iter().map(|t| t.access.clone()).collect();
        self.type_without = vec![0; decls.len()];

        for t in &decls {
            if let ast::TypeBody::Record(fields) = &t.body {
                if fields.is_empty() {
                    self.err(t.name_span, format!("`{}` has no fields", t.name), "a record needs at least one field");
                }
            }
            let id = self.types.len();
            self.type_params = self.type_generics[id].clone();
            let mut variants = Vec::new();
            for (name, _, params) in variants_of(t) {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for f in params {
                    if fields.iter().any(|(n, _)| *n == f.name) {
                        self.err(f.span, format!("field `{}` appears twice", f.name), "remove one of them");
                    }
                    let mut ty = self.resolve_type(&f.ty);
                    if matches!(ty, Ty::Block(_)) {
                        self.refuse_held_block(&Ty::Opt(Box::new(ty)), f.ty.span(), "a field");
                        ty = Ty::Error;
                    }
                    fields.push((f.name.clone(), ty));
                }
                variants.push(HVariant { c: name.clone(), name, fields });
            }
            self.type_params.clear();
            self.unused_type_params(t, &variants);
            self.types.push(HType { name: t.name.clone(), c: t.name.clone(), sum: self.type_sum[id], variants, drop: self.type_drop[id], secret: self.type_secret[id], opaque: t.access.opaque.is_some(), function: false, entries: None,
                template: !t.generics.is_empty() || self.type_iface[id], copy_of: None, args: Vec::new(), layout: None, show: None, ordered: false });
            if let ast::TypeBody::Interface(fs) = &t.body {
                self.declare_interface(id, &t.name, fs, 0);
            }
        }
        self.settle_error_params();

        self.check_map_keys();

        // A type can't contain itself by value: it would be infinitely
        // large. Through an array is fine.
        let mut sized = Vec::new();
        let cyclic = self.self_containing(decls.len());
        for (i, t) in decls.iter().enumerate() {
            if cyclic[i] {
                self.err(
                    t.name_span,
                    format!("`{}` contains itself, so it would be infinitely large", t.name),
                    format!("hold it in an array instead, like `items: [{}]`", t.name),
                );
            }
            sized.push((0, t.name_span));
        }
        let report = self.diags.is_empty();
        self.refuse_too_large_types(0, &sized, report);
    }

    /// Checks a new type name: uppercase, and not taken.
    fn fresh_name(&mut self, name: &str, span: Span) -> bool {
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            let mut fixed = name.to_string();
            fixed[..1].make_ascii_uppercase();
            self.err(span, "type names start with an uppercase letter", format!("write `type {fixed}(…)`"));
        }
        match self.type_ids.get(name) {
            // The prelude's type is first.
            Some(0) => self.err(span, format!("`{name}` is already a type every program has"), "rename this type"),
            Some(_) => self.err(span, format!("`{name}` is declared twice"), "rename one of them"),
            None => return true,
        }
        false
    }

    /// Names function `i`, the first `f.name`. A function named like a
    /// constructor is refused, as it would never be called: the
    /// name is the constructor's (ADR 0097 section 19, the rule a module
    /// graph follows too).
    pub(crate) fn name_function(&mut self, f: &fastc_syntax::ast::FnDecl, i: usize) {
        self.fn_index.insert(f.name.clone(), i);
        let Some(&(id, _)) = self.ctors.get(&f.name) else { return };
        let name = &f.name;
        if self.type_sum.get(id).copied().unwrap_or(false) {
            self.err(f.name_span, format!("`{name}` is both a case of `{}` and a function", self.type_names[id]), "rename the case or the function");
        } else {
            self.err(f.name_span, format!("`{name}` is both a type and a function"), "rename the type or the function");
        }
    }

    fn drops_syntactically(&self, t: &TypeExpr, drop: &[bool]) -> bool {
        match t {
            TypeExpr::Array(..) | TypeExpr::Map(..) => true,
            TypeExpr::Size(..) => false,
            TypeExpr::Opt(inner, _) => self.drops_syntactically(inner, drop),
            TypeExpr::Tuple(items, _) | TypeExpr::Union(items, _) => items.iter().any(|t| self.drops_syntactically(t, drop)),
            TypeExpr::Applied(n, args, _) => self.type_id_of(n).is_some_and(|id| drop[id]) || args.iter().any(|t| self.drops_syntactically(t, drop)),
            TypeExpr::Name(n, _) => n == "str" || self.handle_id(n).is_some() || self.type_id_of(n).is_some_and(|id| drop[id]),
            TypeExpr::Fn(..) => true,
        }
    }

    fn secrets_syntactically(&self, t: &TypeExpr, secret: &[bool]) -> bool {
        match t {
            TypeExpr::Opt(inner, _) => self.secrets_syntactically(inner, secret),
            TypeExpr::Tuple(items, _) | TypeExpr::Union(items, _) => items.iter().any(|t| self.secrets_syntactically(t, secret)),
            TypeExpr::Applied(n, args, _) => self.type_id_of(n).is_some_and(|id| secret[id]) || args.iter().any(|t| self.secrets_syntactically(t, secret)),
            TypeExpr::Name(n, _) => self.type_id_of(n).is_some_and(|id| secret[id]),
            _ => false,
        }
    }

    /// Which of the first `n` types contain themselves by value: those on
    /// a cycle of the graph of types holding types by value. One pass of
    /// Tarjan's strongly connected components, with a stack of its own
    /// rather than recursion, so a long chain of types costs linear time.
    fn self_containing(&self, n: usize) -> Vec<bool> {
        let edges: Vec<Vec<usize>> = (0..n)
            .map(|i| self.types[i].variants.iter().flat_map(|v| &v.fields).flat_map(|(_, t)| held_by_value(t)).filter(|&j| j < n).collect())
            .collect();
        const NONE: usize = usize::MAX;
        let (mut index, mut low, mut on) = (vec![NONE; n], vec![0; n], vec![false; n]);
        let (mut stack, mut out, mut next) = (Vec::new(), vec![false; n], 0);
        for root in 0..n {
            if index[root] != NONE {
                continue;
            }
            let mut work = vec![(root, 0usize)];
            index[root] = next;
            low[root] = next;
            next += 1;
            stack.push(root);
            on[root] = true;
            while let Some(top) = work.last_mut() {
                let v = top.0;
                if let Some(&w) = edges[v].get(top.1) {
                    top.1 += 1;
                    if index[w] == NONE {
                        index[w] = next;
                        low[w] = next;
                        next += 1;
                        stack.push(w);
                        on[w] = true;
                        work.push((w, 0));
                    } else if on[w] {
                        low[v] = low[v].min(index[w]);
                    }
                    continue;
                }
                work.pop();
                if let Some(&(u, _)) = work.last() {
                    low[u] = low[u].min(low[v]);
                }
                if low[v] == index[v] {
                    let mut component = Vec::new();
                    while let Some(w) = stack.pop() {
                        on[w] = false;
                        component.push(w);
                        if w == v {
                            break;
                        }
                    }
                    if component.len() > 1 || edges[v].contains(&v) {
                        for w in component {
                            out[w] = true;
                        }
                    }
                }
            }
        }
        out
    }

    pub(crate) fn user_ty(&self, id: usize) -> Ty {
        self.user_ty_with(id, Vec::new())
    }

    /// Type `id` with type arguments `args`, none for a type that isn't
    /// generic. It holds reference-counted parts if the type does without
    /// them, or one of them does.
    pub(crate) fn user_ty_with(&self, id: usize, args: Vec<Ty>) -> Ty {
        let drop = self.type_drop[id] || args.iter().any(Ty::needs_drop);
        let r = TyRef { id, name: self.type_names[id].clone(), c: self.type_c[id].clone(), drop, args };
        if self.type_sum[id] {
            Ty::Sum(r)
        } else {
            Ty::Record(r)
        }
    }

    /// The fields of variant `tag` of `r`, with its type arguments in place
    /// of the type's parameters.
    pub(crate) fn fields_at(&self, r: &TyRef, tag: usize) -> Vec<(String, Ty)> {
        let fields = &self.types[r.id].variants[tag].fields;
        if r.args.is_empty() {
            return fields.clone();
        }
        let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
        fields.iter().map(|(n, t)| (n.clone(), generic::subst(t, &binding))).collect()
    }

    /// Records each declared type's type parameters, before any field type
    /// is resolved, so a field can name a generic type declared later.
    fn declare_type_params<'d>(&mut self, decls: impl Iterator<Item = &'d ast::TypeDecl>) {
        let decls: Vec<&ast::TypeDecl> = decls.collect();
        self.type_generics = decls.iter().map(|t| self.type_param_list(&t.generics)).collect();
    }

    /// A type parameter no field uses could never be inferred.
    fn unused_type_params(&mut self, t: &ast::TypeDecl, variants: &[HVariant]) {
        for (index, p) in t.generics.iter().enumerate() {
            if !variants.iter().flat_map(|v| &v.fields).any(|(_, ty)| generic::mentions(ty, index)) {
                self.err(p.span, format!("`{}` isn't used by `{}`'s fields", p.name, t.name), "remove it, or give a field its type");
            }
        }
    }

    /// A user type written without type arguments, which a generic type
    /// needs.
    pub(crate) fn bare_user_ty(&mut self, id: usize, span: Span) -> Ty {
        if self.refuse_interface(id, span) {
            return Ty::Error;
        }
        let generics = self.type_generics.get(id).cloned().unwrap_or_default();
        if generics.is_empty() {
            return self.user_ty(id);
        }
        let name = &self.type_names[id];
        let example = generics.iter().map(|_| "int").collect::<Vec<_>>().join(", ");
        self.err(span, format!("`{name}` is generic, so it needs type arguments"), format!("write them in brackets, like `{name}[{example}]`"));
        Ty::Error
    }

    /// `Page[int]`: a generic type given its type arguments, each meeting
    /// its parameter's constraints.
    pub(crate) fn applied_type(&mut self, name: &str, args: &[TypeExpr], span: Span) -> Ty {
        let Some(id) = self.type_id_of(name) else {
            if name.contains('.') {
                self.qualified_type_error(name, span);
            } else {
                self.err(span, format!("unknown type `{name}`"), "");
            }
            return Ty::Error;
        };
        if self.refuse_interface(id, span) {
            return Ty::Error;
        }
        if self.is_block_type(id) {
            return self.block_type(args, span);
        }
        let generics = self.type_generics.get(id).cloned().unwrap_or_default();
        let tys: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
        if generics.len() != tys.len() {
            let want = if generics.is_empty() { "no type arguments".to_string() } else { format!("{} type argument{}", generics.len(), if generics.len() == 1 { "" } else { "s" }) };
            self.err(span, format!("`{name}` takes {want}, but {} {} given", tys.len(), if tys.len() == 1 { "is" } else { "are" }), "");
            return Ty::Error;
        }
        if tys.iter().any(Ty::has_error) {
            return Ty::Error;
        }
        for ((p, t), a) in generics.iter().zip(&tys).zip(args) {
            if let Some(missing) = self.missing_bounds(t, p.bounds) {
                self.err(a.span(), format!("`{name}` needs `{}` to be {}, and {} isn't", p.name, bound::names(missing).join(" and "), t.name()),
                    self.missing_help(t, missing));
                return Ty::Error;
            }
            // Functions may be declared after a type named in a declaration;
            // in a body, every function is known.
            if !p.ifaces.is_empty() {
                match &mut self.pending_conformance {
                    Some(pending) => pending.push((t.clone(), p.clone(), name.to_string(), a.span(), self.current_module)),
                    None => {
                        if !self.satisfies_all(t, p, name, a.span()) {
                            return Ty::Error;
                        }
                    }
                }
            }
        }
        for (k, (t, a)) in tys.iter().zip(args).enumerate().filter(|(_, (t, _))| !is_error_set(t)) {
            match self.type_error_params.get(id) {
                Some(flags) if flags.get(k) == Some(&true) => {
                    self.not_an_error(t, a.span());
                    return Ty::Error;
                }
                Some(_) => {}
                None => self.pending_error_args.push((id, k, t.clone(), a.span(), self.current_module)),
            }
        }
        self.user_ty_with(id, tys)
    }

    /// An interface where a type is needed: values can't have one as their
    /// type yet (ADR 0058, section 4).
    fn refuse_interface(&mut self, id: usize, span: Span) -> bool {
        if !self.type_iface.get(id).copied().unwrap_or(false) {
            return false;
        }
        let name = self.type_names[id].clone();
        self.err(span, format!("`{name}` is an interface, so it can't be a value's type yet"),
            format!("take a type parameter instead: `fn f[T: {name}](x: T)`, or use a sum type for a mix of types"));
        true
    }

    /// Which type parameters of each type stand for a set of errors, once
    /// every field is known: named in a `fails` clause or a set, or given to
    /// another type's parameter that does. Then the type arguments given
    /// before that was known are checked.
    fn settle_error_params(&mut self) {
        let mut flags: Vec<Vec<bool>> = self.types.iter().enumerate()
            .map(|(id, _)| vec![false; self.type_generics.get(id).map_or(0, Vec::len)]).collect();
        loop {
            self.type_error_params.clone_from(&flags);
            let mut changed = false;
            for (id, t) in self.types.iter().enumerate() {
                for k in 0..flags[id].len() {
                    if !flags[id][k] && t.variants.iter().flat_map(|v| &v.fields).any(|(_, ty)| self.errors_param(ty, k)) {
                        flags[id][k] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        for (id, k, t, span, module) in std::mem::take(&mut self.pending_error_args) {
            if self.type_error_params.get(id).is_some_and(|f| f.get(k) == Some(&true)) {
                self.current_module = module;
                self.not_an_error(&t, span);
            }
        }
    }

    /// Whether type parameter `index` stands for a set of errors in `t`
    /// (ADR 0058 slice 4).
    pub(crate) fn errors_param(&self, t: &Ty, index: usize) -> bool {
        let named = |t: &Ty| matches!(t, Ty::Param(p) if p.index == index);
        match t {
            Ty::Array(x) | Ty::Opt(x) => self.errors_param(x, index),
            Ty::Map(k, v) => self.errors_param(k, index) || self.errors_param(v, index),
            Ty::Tuple(ts) => ts.iter().any(|t| self.errors_param(t, index)),
            Ty::Errs(ts) => ts.iter().any(named),
            Ty::Fn(ps, r) => ps.iter().any(|t| self.errors_param(t, index)) || self.errors_param(r, index),
            Ty::Fail(ok, es) => self.errors_param(ok, index) || es.iter().any(named),
            Ty::Record(r) | Ty::Sum(r) => r.args.iter().enumerate().any(|(k, a)| self.errors_param(a, index)
                || (named(a) && self.type_error_params.get(r.id).is_some_and(|f| f.get(k) == Some(&true)))),
            _ => false,
        }
    }

    /// A type given for a parameter that stands for errors, which isn't one.
    pub(crate) fn not_an_error(&mut self, t: &Ty, span: Span) {
        let help = "errors carry what went wrong: a record like `type ParseError(line: int)`, or a sum type like `type IoError = NotFound | Denied`";
        self.err(span, format!("an error must be a record or sum type, not {}", t.name()), help);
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
        ast::TypeBody::Interface(_) => Vec::new(),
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

/// The most parts (nodes) a value's type may have. A tuple, a map, a
/// function type or a generic type's arguments hold their parts' types
/// whole, so a value paired with itself again and again (`t = (t, t)`,
/// or a generic `pair(pair(…))`) doubles its type each time; past this
/// the checker refuses it, before making it.
pub(crate) const TYPE_PARTS_LIMIT: usize = 10_000;

/// The most parts the types of all the values one round of checking
/// meets may have together. Each value holds its type whole, so a large
/// type used on many lines costs its size on each; past this the checker
/// refuses the program, and checks nothing more.
pub(crate) const PROGRAM_TYPE_PARTS: usize = 1_000_000;

/// What the checker has counted of types' sizes on this thread, for this
/// round of checking: a type too large met where no diagnostic can be
/// written (a substitution), and the parts of every value's type so far.
#[derive(Default)]
struct Sizes {
    too_large: bool,
    seen: usize,
}

thread_local! {
    static SIZES: std::cell::RefCell<Sizes> = std::cell::RefCell::new(Sizes::default());
}

/// Starts a round of checking.
pub(crate) fn sizes_reset() {
    SIZES.with(|s| *s.borrow_mut() = Sizes::default());
}

/// Notes a type that would have been too large; it was not made.
pub(crate) fn note_too_large() {
    SIZES.with(|s| s.borrow_mut().too_large = true);
}

/// Whether a type too large was noted since this was last asked.
pub(crate) fn take_too_large() -> bool {
    SIZES.with(|s| std::mem::take(&mut s.borrow_mut().too_large))
}

/// Counts `parts` more of the round's values' type parts; whether that
/// took the round past `PROGRAM_TYPE_PARTS`, which happens once.
pub(crate) fn count_parts(parts: usize) -> bool {
    SIZES.with(|s| {
        let mut s = s.borrow_mut();
        let before = s.seen;
        s.seen = s.seen.saturating_add(parts);
        before <= PROGRAM_TYPE_PARTS && s.seen > PROGRAM_TYPE_PARTS
    })
}

/// The refusal of a generic function whose copies take the program past
/// `PROGRAM_TYPE_PARTS`.
pub(crate) fn copies_too_large(name: &str) -> String {
    format!("the copies of `{name}` for its type arguments have too large types: with the program's other values, more than {PROGRAM_TYPE_PARTS} parts")
}

/// The refusal of a program whose generic types need more copies than
/// `generic::TYPE_COPIES_LIMIT`, or copies whose type arguments take it
/// past `PROGRAM_TYPE_PARTS`; `name` is the type whose copy went past.
pub(crate) fn type_copies_too_many(name: &str) -> String {
    format!("the program needs too many copies of generic type `{name}` and the types it holds: more than {} copies, or type arguments of more than {PROGRAM_TYPE_PARTS} parts", crate::generic::TYPE_COPIES_LIMIT)
}

pub(crate) const TYPE_COPIES_HELP: &str =
    "give a field the type parameters its type was given, `next: [Node[A, B]]`, not a new type such as `[Node[(A, int), B]]`";

pub(crate) const COPIES_TOO_LARGE_HELP: &str =
    "call it with fewer different large types, or name large tuple types with record types, `type Pair(a: …, b: …)`";

/// The parts the round's values' types may still have, under
/// `PROGRAM_TYPE_PARTS`.
pub(crate) fn program_parts_left() -> usize {
    SIZES.with(|s| PROGRAM_TYPE_PARTS.saturating_sub(s.borrow().seen))
}

/// Whether the round is past `PROGRAM_TYPE_PARTS`.
pub(crate) fn past_program_parts() -> bool {
    SIZES.with(|s| s.borrow().seen > PROGRAM_TYPE_PARTS)
}

/// Takes one part of `t` from `left`; then each of its own parts. False
/// once `left` runs out: `t` has more parts than `left` held.
pub(crate) fn count_type(t: &Ty, left: &mut usize) -> bool {
    if *left == 0 {
        return false;
    }
    *left -= 1;
    match t {
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => count_type(x, left),
        Ty::Map(k, v) => count_type(k, left) && count_type(v, left),
        Ty::Tuple(xs) | Ty::Errs(xs) => xs.iter().all(|x| count_type(x, left)),
        Ty::Fail(x, es) => count_type(x, left) && es.iter().all(|e| count_type(e, left)),
        Ty::Fn(ps, r) => ps.iter().all(|p| count_type(p, left)) && count_type(r, left),
        Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => r.args.iter().all(|a| count_type(a, left)),
        _ => true,
    }
}

/// `t`'s parts, counted up to `limit + 1`.
pub(crate) fn type_parts(t: &Ty, limit: usize) -> usize {
    let mut left = limit + 1;
    count_type(t, &mut left);
    limit + 1 - left
}

/// Whether a tuple of `items` would have more than `TYPE_PARTS_LIMIT`
/// parts, counted before it is made; noted if so.
pub(crate) fn tuple_too_large<'t>(items: impl IntoIterator<Item = &'t Ty>) -> bool {
    let mut left = TYPE_PARTS_LIMIT;
    let fits = items.into_iter().all(|t| count_type(t, &mut left));
    if !fits || left == 0 {
        note_too_large();
        return true;
    }
    false
}

/// A type that can stand where a set of errors is expected: a record, a
/// sum, a set, a type parameter passing one on, or an error already
/// reported.
pub(crate) fn is_error_set(t: &Ty) -> bool {
    matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Errs(_) | Ty::Param(_) | Ty::Error)
}

impl Checker<'_> {
    /// Reports `made`'s refusal, if any, at the declaration of the type
    /// whose copy went past `generic::TYPE_COPIES_LIMIT` (`fallback` for a
    /// std type); whether it was refused.
    pub(crate) fn refuse_type_copies(&mut self, made: Result<(), usize>, decls: &[ast::TypeDecl], fallback: Span) -> bool {
        let Err(t) = made else { return false };
        let name = self.types[t].name.clone();
        let span = decls.iter().find(|d| d.name == name).map_or(fallback, |d| d.name_span);
        self.err(span, type_copies_too_many(&name), TYPE_COPIES_HELP);
        true
    }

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
        self.type_access = decls.iter().map(|(_, t)| t.access.clone()).collect();
        self.type_without = vec![0; decls.len()];
        let mut drop = vec![false; decls.len()];
        let mut secret = vec![false; decls.len()];
        if let Some(&sid) = self.known_types.get(&crate::builtins::KnownType::Secret) {
            if sid < decls.len() {
                drop[sid] = true;
                secret[sid] = true;
            }
        }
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
                if !secret[i] && variants_of(t).iter().flat_map(|(_, _, fields)| fields.iter())
                    .any(|f| self.secrets_syntactically(&f.ty, &secret)) {
                    secret[i] = true;
                    drop[i] = true;
                    changed = true;
                }
            }
            if !changed { break; }
        }
        self.type_drop = drop;
        self.type_secret = secret;
        self.type_iface = decls.iter().map(|(_, t)| matches!(t.body, ast::TypeBody::Interface(_))).collect();
        self.type_modules = decls.iter().map(|(module, _)| *module).collect();
        // Each type's parameters in its own module: a constraint names an
        // interface there, and an error is reported in its file.
        let mut generics = Vec::with_capacity(decls.len());
        for &(module, t) in decls {
            self.current_module = module;
            self.type_ids.clone_from(&scopes[module]);
            self.modules.clone_from(&module_scopes[module]);
            generics.push(self.type_param_list(&t.generics));
        }
        self.type_generics = generics;
        for (id, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            self.type_ids.clone_from(&scopes[module]);
            self.modules.clone_from(&module_scopes[module]);
            if matches!(&t.body, ast::TypeBody::Record(fields) if fields.is_empty()) {
                self.err(t.name_span, format!("`{}` has no fields", t.name), "a record needs at least one field");
            }
            self.type_params = self.type_generics[id].clone();
            let mut variants = Vec::new();
            for (name, _, params) in variants_of(t) {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for f in params {
                    if fields.iter().any(|(n, _)| n == &f.name) {
                        self.err(f.span, format!("field `{}` appears twice", f.name), "remove one of them");
                    }
                    let mut ty = self.resolve_type(&f.ty);
                    if matches!(ty, Ty::Block(_)) {
                        self.refuse_held_block(&Ty::Opt(Box::new(ty)), f.ty.span(), "a field");
                        ty = Ty::Error;
                    }
                    fields.push((f.name.clone(), ty));
                }
                variants.push(HVariant { c: name.clone(), name, fields });
            }
            self.type_params.clear();
            self.unused_type_params(t, &variants);
            self.types.push(HType { name: self.type_names[id].clone(), c: self.type_c[id].clone(),
                sum: self.type_sum[id], variants, drop: self.type_drop[id], secret: self.type_secret[id], opaque: t.access.opaque.is_some(), function: false, entries: None, template: !t.generics.is_empty() || self.type_iface[id], copy_of: None, args: Vec::new(), layout: None, show: None, ordered: false });
            if let ast::TypeBody::Interface(fs) = &t.body {
                self.declare_interface(id, &t.name, fs, module);
            }
        }
        self.settle_error_params();
        let cyclic = self.self_containing(decls.len());
        for (i, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            if cyclic[i] {
                self.err(t.name_span, format!("`{}` contains itself, so it would be infinitely large", t.name),
                    format!("hold it in an array instead, like `items: [{}]`", t.name));
            }
        }
        let sized: Vec<(usize, Span)> = decls.iter().map(|&(module, t)| (module, t.name_span)).collect();
        let report = self.diags.is_empty();
        self.refuse_too_large_types(0, &sized, report);
        // Invalid recursive records must not reach recursive map-key validation.
        if self.diags.is_empty() { self.check_map_keys(); }
    }
}

/// A case whose name starts lowercase. A module graph reports it too
/// (module_check.rs).
pub(crate) fn lowercase_variant(variant: &str) -> Option<(String, String)> {
    if variant.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    let mut fixed = variant.to_string();
    fixed[..1].make_ascii_uppercase();
    Some(("variant names start with an uppercase letter".into(), format!("write `{fixed}`")))
}

/// Case `variant` of type `owner` named like a type (`type_named`) or
/// like another type's case (`taken`, that type's name). A module graph
/// reports the same, with its own help for two imported types
/// (module_check.rs).
pub(crate) fn case_clash(variant: &str, owner: &str, type_named: bool, taken: Option<&str>) -> Option<(String, String)> {
    if type_named {
        return Some((format!("case `{variant}` of `{owner}` has the same name as the type `{variant}`"), "rename the case or the type".into()));
    }
    taken.map(|first| (format!("`{variant}` is a case of both `{first}` and `{owner}`"), "rename one of the cases".into()))
}
