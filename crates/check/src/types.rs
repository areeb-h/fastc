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
                ast::TypeBody::Interface(_) => {}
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
            self.types.push(HType { name: t.name.clone(), c: t.name.clone(), sum: self.type_sum[id], variants, drop: self.type_drop[id], opaque: t.access.opaque.is_some(), function: false, entries: None,
                template: !t.generics.is_empty() || self.type_iface[id], copy_of: None, layout: None, show: None, ordered: false });
            if let ast::TypeBody::Interface(fs) = &t.body {
                self.declare_interface(id, &t.name, fs, 0);
            }
        }
        self.settle_error_params();

        self.check_map_keys();

        // A type can't contain itself by value: it would be infinitely
        // large. Through an array is fine.
        let mut sized = Vec::new();
        for (i, t) in decls.iter().enumerate() {
            if self.contains_by_value(i, i, &mut vec![false; decls.len()]) {
                self.err(
                    t.name_span,
                    format!("`{}` contains itself, so it would be infinitely large", t.name),
                    format!("hold it in an array instead, like `items: [{}]`", t.name),
                );
            }
            sized.push((0, t.name_span));
        }
        if self.diags.is_empty() {
            self.refuse_too_large_types(0, &sized);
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
            TypeExpr::Tuple(items, _) | TypeExpr::Union(items, _) => items.iter().any(|t| self.drops_syntactically(t, drop)),
            TypeExpr::Applied(n, args, _) => self.type_id_of(n).is_some_and(|id| drop[id]) || args.iter().any(|t| self.drops_syntactically(t, drop)),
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
    /// The records and sums without arguments found not too large this
    /// round (`value_too_large`).
    static SLOTS_SEEN: std::cell::RefCell<std::collections::HashSet<usize>> = Default::default();
}

/// Starts a round of checking.
pub(crate) fn sizes_reset() {
    SIZES.with(|s| *s.borrow_mut() = Sizes::default());
    SLOTS_SEEN.with(|s| s.borrow_mut().clear());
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

/// The slots a value of type `t` holds in place, capped at
/// `TYPE_PARTS_LIMIT + 1`: one for each number, flag, reference or other
/// value held whole, and the fields of the records, variants, tuples and
/// optionals it holds by value, in the largest variant of a sum. `env`
/// holds the slots of the type arguments `t`'s type parameters stand for.
/// Every type in `t`, behind an array or a map too, and each record's
/// type arguments, is counted the same way; `None` if any holds more than
/// `TYPE_PARTS_LIMIT`. Each record or sum with the same arguments is
/// counted once (`memo`), so this takes time in proportion to `t` and the
/// declarations it names, however often they hold one another; one on
/// `stack`, met again behind an array, counts as one.
fn slots(types: &[HType], t: &Ty, env: &[usize], memo: &mut HashMap<(usize, Vec<usize>), usize>, stack: &mut Vec<usize>) -> Option<usize> {
    let mut go = |t: &Ty| slots(types, t, env, memo, stack);
    let n = match t {
        Ty::Param(p) => return Some(env.get(p.index).copied().unwrap_or(1)),
        Ty::Opt(x) => 1 + go(x)?,
        Ty::Tuple(xs) => {
            let mut n = 1usize;
            for x in xs {
                n = n.saturating_add(go(x)?);
            }
            n
        }
        Ty::Array(x) | Ty::Block(x) => {
            go(x)?;
            1
        }
        Ty::Map(k, v) => {
            go(k)?;
            go(v)?;
            1
        }
        Ty::Fn(xs, r) | Ty::Fail(r, xs) => {
            for x in xs {
                go(x)?;
            }
            go(r)?;
            1
        }
        Ty::Errs(xs) => {
            for x in xs {
                go(x)?;
            }
            1
        }
        Ty::Handle(r) => {
            for x in &r.args {
                go(x)?;
            }
            1
        }
        Ty::Record(r) | Ty::Sum(r) => {
            let mut args = Vec::with_capacity(r.args.len());
            for x in &r.args {
                args.push(go(x)?);
            }
            let Some(ty) = types.get(r.id) else { return Some(1) };
            if stack.contains(&r.id) {
                return Some(1);
            }
            if let Some(&n) = memo.get(&(r.id, args.clone())) {
                return Some(n);
            }
            stack.push(r.id);
            let mut most = 0usize;
            for v in &ty.variants {
                let mut n = 0usize;
                for (_, f) in &v.fields {
                    let Some(k) = slots(types, f, &args, memo, stack) else {
                        stack.pop();
                        return None;
                    };
                    n = n.saturating_add(k);
                }
                most = most.max(n);
            }
            stack.pop();
            let n = most.saturating_add(1).min(TYPE_PARTS_LIMIT + 1);
            memo.insert((r.id, args), n);
            n
        }
        _ => 1,
    };
    (n <= TYPE_PARTS_LIMIT).then_some(n)
}

/// The records and sum types `t` names, anywhere in it.
fn named_in(t: &Ty) -> Vec<usize> {
    let mut ids = Vec::new();
    let mut stack = vec![t];
    while let Some(t) = stack.pop() {
        match t {
            Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => {
                ids.push(r.id);
                stack.extend(&r.args);
            }
            Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => stack.push(x),
            Ty::Map(k, v) => stack.extend([&**k, &**v]),
            Ty::Tuple(xs) | Ty::Errs(xs) => stack.extend(xs),
            Ty::Fn(xs, r) | Ty::Fail(r, xs) => {
                stack.extend(xs);
                stack.push(r);
            }
            _ => {}
        }
    }
    ids
}

/// Whether a value of type `t`, or of any type in it, holds more than
/// `TYPE_PARTS_LIMIT` slots in place (see `slots`): a record of two of
/// another, nested again and again, doubles its C size each time.
pub(crate) fn value_too_large(types: &[HType], t: &Ty) -> bool {
    match t {
        Ty::Record(_) | Ty::Sum(_) | Ty::Tuple(_) | Ty::Opt(_) | Ty::Array(_) | Ty::Map(..) | Ty::Fn(..) | Ty::Fail(..) | Ty::Errs(_) | Ty::Handle(_) | Ty::Block(_) =>
            slots(types, t, &[], &mut HashMap::new(), &mut Vec::new()).is_none(),
        _ => false,
    }
}

/// `value_too_large` while checking bodies: a record or sum without type
/// arguments found not too large is not counted again this round.
pub(crate) fn value_too_large_in_round(types: &[HType], t: &Ty) -> bool {
    let (Ty::Record(r) | Ty::Sum(r)) = t else { return value_too_large(types, t) };
    if !r.args.is_empty() {
        return value_too_large(types, t);
    }
    if SLOTS_SEEN.with(|seen| seen.borrow().contains(&r.id)) {
        return false;
    }
    let large = value_too_large(types, t);
    if !large {
        SLOTS_SEEN.with(|seen| seen.borrow_mut().insert(r.id));
    }
    large
}

/// The refusal of a value too large (`value_too_large`).
pub(crate) const VALUE_TOO_LARGE: &str = "the records, tuples and optionals in it hold more than 10000 values in place";
pub(crate) const VALUE_TOO_LARGE_HELP: &str = "hold the repeated part in an array, or split the record: each copy of it is copied whole";

impl Checker<'_> {
    /// Refuses a declared type, a parameter's or a result's, whose values
    /// would be too large (`value_too_large`); true if it does.
    pub(crate) fn refuse_too_large_value(&mut self, t: &Ty, span: Span, what: &str) -> bool {
        if !value_too_large(&self.types, t) {
            return false;
        }
        self.err(span, format!("{what} is too large: {VALUE_TOO_LARGE}"), VALUE_TOO_LARGE_HELP);
        true
    }

    /// A parameter's, a result's or a variable's type, refused (the error
    /// type) if its values would be too large.
    pub(crate) fn resolve_value_type(&mut self, t: &ast::TypeExpr) -> Ty {
        let ty = self.resolve_type(t);
        if self.refuse_too_large_value(&ty, t.span(), "a value of this type") {
            return Ty::Error;
        }
        ty
    }

    /// Refuses each declared type, from `first` on, whose values would be
    /// too large, once those that contain themselves are refused. One that
    /// names another refused is not refused for it: that one's fields are
    /// taken as errors, and then it is counted again.
    pub(crate) fn refuse_too_large_types(&mut self, first: usize, spans: &[(usize, Span)]) {
        let of = |types: &[HType], id: usize| {
            let t = &types[id];
            let r = TyRef { id, name: t.name.clone(), c: t.c.clone(), drop: t.drop, args: Vec::new() };
            if t.sum { Ty::Sum(r) } else { Ty::Record(r) }
        };
        loop {
            let large: Vec<usize> = (first..first + spans.len()).filter(|&id| value_too_large(&self.types, &of(&self.types, id))).collect();
            let names_large = |types: &[HType], id: usize| types[id].variants.iter()
                .flat_map(|v| v.fields.iter().flat_map(|(_, f)| named_in(f))).any(|h| h != id && large.contains(&h));
            let mut causes: Vec<usize> = large.iter().copied().filter(|&id| !names_large(&self.types, id)).collect();
            if causes.is_empty() {
                // Each names another: through arrays, they name one another.
                causes = large;
            }
            if causes.is_empty() {
                return;
            }
            for id in causes {
                let (module, span) = spans[id - first];
                self.current_module = module;
                let name = format!("a value of `{}`", self.types[id].name);
                self.refuse_too_large_value(&of(&self.types, id), span, &name);
                for v in &mut self.types[id].variants {
                    v.fields.iter_mut().for_each(|f| f.1 = Ty::Error);
                }
            }
        }
    }
}

/// A type that can stand where a set of errors is expected: a record, a
/// sum, a set, a type parameter passing one on, or an error already
/// reported.
pub(crate) fn is_error_set(t: &Ty) -> bool {
    matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Errs(_) | Ty::Param(_) | Ty::Error)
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
        self.type_access = decls.iter().map(|(_, t)| t.access.clone()).collect();
        self.type_without = vec![0; decls.len()];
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
        self.type_iface = decls.iter().map(|(_, t)| matches!(t.body, ast::TypeBody::Interface(_))).collect();
        self.type_modules = decls.iter().map(|(module, _)| *module).collect();
        self.declare_type_params(decls.iter().map(|(_, t)| *t));
        for (id, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            self.type_ids.clone_from(&scopes[module]);
            self.modules.clone_from(&module_scopes[module]);
            if matches!(&t.body, ast::TypeBody::Record(fields) if fields.is_empty()) {
                self.err(t.name_span, "a record needs at least one field", "");
            }
            self.type_params = self.type_generics[id].clone();
            let mut variants = Vec::new();
            for (name, _, params) in variants_of(t) {
                let mut fields: Vec<(String, Ty)> = Vec::new();
                for f in params {
                    if fields.iter().any(|(n, _)| n == &f.name) {
                        self.err(f.span, format!("field `{}` appears twice", f.name), "");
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
                sum: self.type_sum[id], variants, drop: self.type_drop[id], opaque: t.access.opaque.is_some(), function: false, entries: None, template: !t.generics.is_empty() || self.type_iface[id], copy_of: None, layout: None, show: None, ordered: false });
            if let ast::TypeBody::Interface(fs) = &t.body {
                self.declare_interface(id, &t.name, fs, module);
            }
        }
        self.settle_error_params();
        for (i, &(module, t)) in decls.iter().enumerate() {
            self.current_module = module;
            if self.contains_by_value(i, i, &mut vec![false; decls.len()]) {
                self.err(t.name_span, "type contains itself by value", "use an array for recursive storage");
            }
        }
        if self.diags.is_empty() {
            let sized: Vec<(usize, Span)> = decls.iter().map(|&(module, t)| (module, t.name_span)).collect();
            self.refuse_too_large_types(0, &sized);
        }
        // Invalid recursive records must not reach recursive map-key validation.
        if self.diags.is_empty() { self.check_map_keys(); }
    }
}
