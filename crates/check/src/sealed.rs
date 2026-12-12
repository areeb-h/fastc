//! `sealed` and `opaque` (ADR 0062 section 1). Outside the module that
//! declares it, a sealed type isn't built, spread into, rebuilt with
//! `with`, changed field by field or decoded without its `json(check:)`;
//! an opaque type isn't read, matched on its fields, spread from, rebuilt,
//! encoded or decoded. Both are checks only: nothing changes at run time.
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

    /// The first type in `t` that can't be decoded here: an opaque one, or
    /// a sealed one without a `json(check:)`.
    pub(crate) fn undecodable(&self, t: &Ty) -> Option<usize> {
        self.first_held(t, &|id| self.opaque_here(id) || (self.sealed_here(id) && self.json_shapes.get(&id).is_none_or(|s| s.check.is_none())))
    }

    /// The first opaque type in `t`, which can't be encoded here.
    pub(crate) fn unencodable(&self, t: &Ty) -> Option<usize> {
        self.first_held(t, &|id| self.opaque_here(id))
    }

    fn first_held(&self, t: &Ty, is: &dyn Fn(usize) -> bool) -> Option<usize> {
        let found = Cell::new(None);
        self.holds(t, &|t| match t {
            Ty::Record(r) | Ty::Sum(r) if is(r.id) => {
                found.set(Some(r.id));
                true
            }
            _ => false,
        }, &mut Vec::new());
        found.get()
    }

    /// How `t` could meet the constraints in `missing`, naming an opaque
    /// type that is data only in its own module.
    pub(crate) fn missing_help(&self, t: &Ty, missing: u8) -> String {
        match self.unencodable(t).filter(|_| missing & bound::DATA != 0) {
            Some(id) => format!("{} is opaque, so it's data only in its own module: use {}", self.type_names[id], self.instead(id)),
            None => crate::args::bound_help(missing).to_string(),
        }
    }

    /// A JSON conversion of `t` here, `decoding` or encoding: refused when
    /// `t` holds a type its module keeps that conversion to itself.
    pub(crate) fn check_conversion(&mut self, t: &Ty, decoding: bool, span: Span) -> bool {
        let found = if decoding { self.undecodable(t) } else { self.unencodable(t) };
        let Some(id) = found else { return true };
        let name = self.type_names[id].clone();
        let within = if matches!(t, Ty::Record(r) if r.id == id) { String::new() } else { format!(", inside {},", t.name()) };
        if decoding && !self.opaque_here(id) {
            self.err(span, format!("{name}{within} is sealed, so decoding one needs its check"), format!("its module adds `json(check: f)`, with `fn f(value: {name}) -> str?` giving the reason a decoded one is refused"));
        } else {
            let verb = if decoding { "decoded" } else { "encoded" };
            self.err(span, format!("{name}{within} is opaque, so it's {verb} only in its own module"), format!("use {}", self.instead(id)));
        }
        false
    }
}
