//! `sealed`, `opaque` and `without(…)` (ADR 0062 sections 1 and 2).
//! Outside the module that declares it, a sealed type isn't built, spread
//! into, rebuilt with `with`, changed field by field or decoded without its
//! `json(check:)`; an opaque type isn't read, matched on its fields, spread
//! from, rebuilt, encoded or decoded. What a type gives up, any type holding
//! it gives up too. All are checks: nothing changes at run time.
use super::*;
use std::cell::Cell;

impl Checker<'_> {
    fn outside(&self, id: usize) -> bool {
        self.type_modules.get(id).is_some_and(|&m| m != self.current_module)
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

    /// The constraints type `id` gives up here (section 2): those it
    /// declares `without(…)`; outside its module, JSON both ways when
    /// opaque, and decoding when sealed without a `json(check:)`.
    pub(crate) fn given_up(&self, id: usize) -> u8 {
        let mut bits = self.type_without.get(id).copied().unwrap_or(0);
        if self.opaque_here(id) {
            bits |= bound::DATA;
        }
        if self.sealed_here(id) && self.json_shapes.get(&id).is_none_or(|s| s.check.is_none()) {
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

    /// How `t` could meet the constraints in `missing`, naming the type it
    /// holds that gives them up, and why.
    pub(crate) fn missing_help(&self, t: &Ty, missing: u8) -> String {
        let Some((id, bits)) = self.gives_up(t, missing) else { return crate::args::bound_help(missing).to_string() };
        let name = &self.type_names[id];
        let holder = if matches!(t, Ty::Record(r) | Ty::Sum(r) if r.id == id) { String::new() } else { format!("{} holds {name}, and ", t.name()) };
        let declared = self.type_without.get(id).copied().unwrap_or(0) & bits;
        let why = if declared != 0 {
            format!("{name} is declared `without({})`", bound::names(declared).join(", "))
        } else if self.opaque_here(id) {
            format!("{name} is opaque, so only its own module converts it to or from JSON")
        } else {
            return format!("{holder}{name} is sealed, so decoding one needs its check: its module adds `json(check: f)`, with `fn f(value: {name}) -> str?` giving the reason a decoded one is refused");
        };
        format!("{holder}{why}: use {}", self.instead(id))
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
                Some(b) if b & (bound::DATA | bound::EQ | bound::HASH) == b => bits |= b,
                _ => self.err(*span, format!("`{name}` isn't something a type gives up"), "a type can be `without(Encode, Decode, Data, Eq, Hash)`"),
            }
        }
        if let Some(slot) = self.type_without.get_mut(id) {
            *slot = bits;
        }
        self.current_module = saved;
    }
}
