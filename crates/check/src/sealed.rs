//! `sealed`, `opaque` and `without(…)` (ADR 0062 sections 1 and 2).
//! Outside the module that declares it, a sealed type isn't built, spread
//! into, rebuilt with `with`, changed field by field or decoded without its
//! `json(check:)`; an opaque type isn't read, matched on its fields, spread
//! from, rebuilt, encoded or decoded. What a type gives up, any type holding
//! it gives up too. All are checks: nothing changes at run time.
use super::*;
use std::cell::Cell;

impl Checker<'_> {
    /// Whether this is outside type `id`'s module. The std modules are
    /// one library: an engine's module reads std.sql's `Sql` (ADR 0083
    /// Revision 4), so a std type is never outside std.
    fn outside(&self, id: usize) -> bool {
        self.type_modules.get(id).is_some_and(|&m| m != self.current_module
            && !(self.std_module(m) && self.std_module(self.current_module)))
    }

    fn std_module(&self, m: usize) -> bool {
        self.std_modules.get(m).copied().unwrap_or(false)
    }

    /// Whether type `id` is sealed and this is outside its module.
    pub(crate) fn sealed_here(&self, id: usize) -> bool {
        self.type_access.get(id).is_some_and(|a| a.sealed.is_some()) && self.outside(id)
    }

    /// Whether type `id` is opaque and this is outside its module.
    pub(crate) fn opaque_here(&self, id: usize) -> bool {
        self.type_access.get(id).is_some_and(|a| a.opaque.is_some()) && self.outside(id)
    }

    /// What to use instead: the functions type `id`'s module exports that
    /// take one first, like `.reveal()`.
    fn instead(&self, id: usize) -> String {
        let mut names: Vec<String> = self.type_methods.get(&id).into_iter().flatten()
            .filter(|(_, &f)| matches!(self.sigs[f].params.first(), Some((_, Ty::Record(r) | Ty::Sum(r))) if r.id == id))
            .map(|(n, _)| format!("`.{n}()`")).collect();
        names.sort();
        names.truncate(3);
        if names.is_empty() { "the functions its module exports".to_string() } else { format!("its module's functions, like {}", names.join(", ")) }
    }

    /// Refuses building sealed type `id` here, with `how` (`T(…)`).
    pub(crate) fn refuse_build(&mut self, id: usize, how: &str, span: Span) -> bool {
        if !self.sealed_here(id) {
            return false;
        }
        let name = self.type_names[id].clone();
        self.err(span, format!("{name} is sealed, so {how} only in its own module"), format!("make one with a function that module exports, then use {}", self.instead(id)));
        true
    }

    /// Refuses looking inside opaque type `id` here, with `how`.
    pub(crate) fn refuse_look(&mut self, id: usize, how: &str, span: Span) -> bool {
        if !self.opaque_here(id) {
            return false;
        }
        let name = self.type_names[id].clone();
        self.err(span, format!("{name} is opaque, so {how} only in its own module"), format!("use {}", self.instead(id)));
        true
    }

    /// Refuses reading a field of `ty` where its type is opaque.
    pub(crate) fn hidden_fields(&mut self, ty: &Ty, span: Span) -> bool {
        matches!(ty, Ty::Record(r) if self.refuse_look(r.id, "its fields are read", span))
    }

    /// The constraints type `id` gives up here (section 2): those it
    /// declares `without(…)`; outside its module, JSON both ways when
    /// opaque, and decoding when sealed without a `json(check:)`.
    pub(crate) fn given_up(&self, id: usize) -> u8 {
        let mut bits = self.type_without.get(id).copied().unwrap_or(0);
        // A type with its own text (`Uuid`) shows, logs and converts to
        // JSON as that text, never its fields, and reading checks it.
        let shown = self.types.get(id).is_some_and(|t| t.show.is_some());
        if self.opaque_here(id) && !shown {
            bits |= bound::DATA | bound::LOG;
        }
        // A log line can't show what a view would hide (ADR 0063).
        if self.json_shapes.get(&id).is_some_and(|s| s.visible.iter().flatten().any(Option::is_some)) {
            bits |= bound::LOG;
        }
        if self.sealed_here(id) && !shown && self.json_shapes.get(&id).is_none_or(|s| s.check.is_none()) {
            bits |= bound::DECODE;
        }
        bits
    }

    /// The first type `t` holds, itself included, giving up any of `bits`
    /// here, and those it gives up: whatever holds it lacks them too.
    pub(crate) fn gives_up(&self, t: &Ty, bits: u8) -> Option<(usize, u8)> {
        let found = Cell::new(None);
        self.holds(t, &|t| match t {
            Ty::Record(r) | Ty::Sum(r) if self.given_up(r.id) & bits != 0 => {
                found.set(Some((r.id, self.given_up(r.id) & bits)));
                true
            }
            _ => false,
        }, &mut Vec::new());
        found.get()
    }

    /// A string where `expected` is a `literal` type (section 3): one
    /// without holes becomes a value of it, anywhere; one with holes is
    /// refused. `None` when `expected` isn't such a type.
    pub(crate) fn literal_text(&mut self, cx: &mut FnCx, parts: &[ast::StrPart], expected: Option<&Ty>, span: Span) -> Option<(HExprKind, Ty)> {
        let Some(Ty::Record(r)) = expected else { return None };
        if !self.type_literal.contains(&r.id) {
            return None;
        }
        let mut text = String::new();
        for p in parts {
            match p {
                ast::StrPart::Lit(s) => text.push_str(s),
                ast::StrPart::Hole(..) => {
                    for p in parts {
                        if let ast::StrPart::Hole(h, _) = p {
                            self.expr(cx, h, None);
                        }
                    }
                    let name = self.type_names[r.id].clone();
                    // std.sqlite's `Sql` binds values in a `sql { … }` block.
                    let help = if self.is_sql(r.id) {
                        "write a `sql { … }` block, with `$name` or `$(expression)` for each value: `sql { SELECT * FROM t WHERE id = $id }` binds it, never splicing its text".to_string()
                    } else {
                        format!("pass the values separately, or use {}", self.makers(r.id))
                    };
                    self.err(span, format!("{name} is text written in the source, and this string has `{{…}}` holes"), help);
                    return Some((HExprKind::Int(0), Ty::Error));
                }
            }
        }
        let field = HExpr { kind: HExprKind::Str(text.into()), ty: Ty::Str };
        // Any other field has a default: std.sqlite's `Sql` holds no values
        // and refuses none.
        let mut fields = vec![(0, field)];
        for (i, (_, ft)) in self.types[r.id].variants[0].fields.iter().enumerate().skip(1) {
            let d = self.field_defaults.get(&(r.id, 0, i)).copied()?;
            fields.push((i, HExpr { kind: HExprKind::Call(d, Vec::new()), ty: ft.clone() }));
        }
        Some((HExprKind::Record { spread: None, fields }, expected.cloned().unwrap_or(Ty::Error)))
    }

    /// Help for a `str` where literal type `id` is expected.
    pub(crate) fn literal_help(&self, found: &Ty, expected: &Ty) -> Option<String> {
        let Ty::Record(r) = expected else { return None };
        if *found == Ty::Str && self.is_known_type(expected, crate::builtins::KnownType::Uuid) {
            return Some("only a string literal is read as a `Uuid` when compiling: read other text with std.uuid's `parse(text)?`, which can fail".into());
        }
        (*found == Ty::Str && self.type_literal.contains(&r.id)).then(|| {
            let how = if self.is_sql(r.id) { "a `sql { … }` block or a string literal" } else { "a string literal" };
            format!("{} is text written in the source: write it here as {how}, or use {}", self.type_names[r.id], self.makers(r.id))
        })
    }

    /// Whether type `id` is std.sqlite's `Sql`, which `sql { … }` makes.
    fn is_sql(&self, id: usize) -> bool {
        self.known(crate::builtins::Known::SqlBlock).is_some_and(|f| matches!(&self.sigs[f].ret, Ty::Record(s) if s.id == id))
    }

    /// The functions of type `id`'s module that make one from a `str`,
    /// like std.sqlite's `trusted`, for messages.
    fn makers(&self, id: usize) -> String {
        // Only the module's exported functions: a private helper such as
        // std.sqlite's `sql_block` is no advice to its users.
        let mut names: Vec<String> = self.type_methods.get(&id).into_iter().flatten()
            .filter(|(_, &f)| matches!(&self.sigs[f].ret, Ty::Record(r) if r.id == id) && self.sigs[f].params.first().is_some_and(|p| p.1 == Ty::Str))
            .map(|(n, _)| format!("`{n}(…)`")).collect();
        names.sort();
        if names.is_empty() { "a function of its module".to_string() } else { format!("its module's {}, which says why the text is trusted", names.join(", ")) }
    }

    /// How `t` could meet the constraints in `missing`, naming the type it
    /// holds that gives them up, and why.
    pub(crate) fn missing_help(&self, t: &Ty, missing: u8) -> String {
        let Some((id, bits)) = self.gives_up(t, missing) else { return crate::args::bound_help(missing).to_string() };
        let name = &self.type_names[id];
        let why = self.gives_up_why(t, missing).unwrap_or_default();
        if self.declared_without(id, bits) == 0 && !self.opaque_here(id) {
            return if bits & bound::LOG != 0 {
                format!("{why}, so a log line can't show what its views hide: name a field it doesn't rule first, like `id = value.id`")
            } else {
                format!("{why}, so decoding one needs its check: its module adds `json(check: f)`, with `fn f(value: {name}) -> str?` giving the reason a decoded one is refused")
            };
        }
        format!("{why}: use {}", self.instead(id))
    }

    /// Why `t` lacks `missing`, without what to do instead: "Request is
    /// declared `without(Data, Log)`", "Wallet holds Card, and Card is …".
    pub(crate) fn gives_up_why(&self, t: &Ty, missing: u8) -> Option<String> {
        let (id, bits) = self.gives_up(t, missing)?;
        let name = &self.type_names[id];
        let holder = if matches!(t, Ty::Record(r) | Ty::Sum(r) if r.id == id) { String::new() } else { format!("{} holds {name}, and ", t.name()) };
        let declared = self.declared_without(id, bits);
        let why = if declared != 0 {
            format!("{name} is declared `without({})`", bound::names(declared).join(", "))
        } else if self.opaque_here(id) && bits & bound::DATA != 0 {
            format!("{name} is opaque, so only its own module converts it to or from JSON")
        } else if self.opaque_here(id) {
            format!("{name} is opaque, so only its own module sees inside it")
        } else if bits & bound::LOG != 0 {
            format!("{name} has field rules (`visible:`)")
        } else {
            format!("{name} is sealed")
        };
        Some(format!("{holder}{why}"))
    }

    fn declared_without(&self, id: usize, bits: u8) -> u8 {
        self.type_without.get(id).copied().unwrap_or(0) & bits
    }

    /// Type `id`'s `without(…)`, checked: names of constraints a type can
    /// give up; and `sealed` and `opaque` only on records.
    pub(crate) fn declare_without(&mut self, id: usize, t: &ast::TypeDecl, module: usize) {
        let saved = std::mem::replace(&mut self.current_module, module);
        if !matches!(t.body, ast::TypeBody::Record(_)) {
            for span in [t.access.sealed, t.access.opaque].into_iter().flatten() {
                self.err(span, "only a record is `sealed` or `opaque`", "a sum type's variants are how one is made: keep the type in a module that exports the functions making it");
            }
        }
        let mut bits = 0;
        for (name, span) in t.access.without.iter().flat_map(|(names, _)| names) {
            match bound::named(name) {
                Some(b) if b & (bound::DATA | bound::EQ | bound::HASH | bound::LOG | bound::SHOW) == b => bits |= b,
                _ => self.err(*span, format!("`{name}` isn't something a type gives up"), "a type can be `without(Encode, Decode, Data, Eq, Hash, Log, Show)`"),
            }
        }
        if let Some(slot) = self.type_without.get_mut(id) {
            *slot = bits;
        }
        if let Some(span) = t.access.literal {
            // Text first; any other field has a default, which a literal
            // takes (std.sqlite's `Sql` holds a block's values too).
            let text_first = matches!(self.types[id].variants.as_slice(), [v] if matches!(v.fields.first(), Some((_, Ty::Str))))
                && matches!(&t.body, ast::TypeBody::Record(ps) if ps.iter().skip(1).all(|p| p.default.is_some()));
            if t.access.sealed.is_none() || !text_first || !t.generics.is_empty() {
                self.err(span, "a `literal` type is sealed, with a `str` field first and a default for every other field", format!("write `type {}(text: str) sealed literal`, so only its module makes one from text built at run time", t.name));
            } else {
                self.type_literal.insert(id);
            }
        }
        self.declare_layout(id, t);
        self.declare_table(id, t, module);
        self.current_module = saved;
    }
}
