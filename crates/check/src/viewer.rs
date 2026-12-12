//! Field rules' viewers (ADR 0061 section 4). A type whose fields have
//! `visible:` rules, or that holds one, is sent with its viewer:
//! `json(200, view, viewer: v)` or `encode(view, viewer: v)`, which call
//! the copies the compiler writes to leave out what the viewer can't see.
//! Sent without one, or with a viewer of another type, it's an error.
use super::*;
use crate::args::Args;

/// A field with a rule, found in a type being sent.
pub(crate) struct Ruled {
    pub owner: String,
    pub field: String,
    pub rule: String,
    pub viewer: Ty,
}

/// The functions writing JSON, and the copies taking a viewer that
/// `viewer:` calls instead: (module is std.http, name, copy).
const WRITERS: [(bool, &str, &str); 4] =
    [(false, "encode", "encode_for"), (false, "encode_only", "encode_only_for"), (false, "json_keys", "json_keys_for"), (true, "json", "json_for")];

impl Checker<'_> {
    fn writer_fn(&self, http: bool, name: &str) -> Option<usize> {
        let module = if http { self.http_module } else { self.json_module }?;
        self.module_fns.get(module)?.get(name).copied()
    }

    /// Whether `idx` is the module's function `name`, or shares its name.
    fn is_writer(&self, idx: usize, http: bool, name: &str) -> bool {
        let Some(found) = self.writer_fn(http, name) else { return false };
        found == idx || self.overloads.get(&found).is_some_and(|all| all.contains(&idx))
    }

    /// The copy taking a viewer that a call to `idx` naming `viewer:`
    /// goes to.
    pub(crate) fn viewer_copy(&self, idx: usize, given: &Args) -> Option<usize> {
        if !given.named.iter().any(|n| n.label == "viewer") {
            return None;
        }
        let &(http, _, copy) = WRITERS.iter().find(|(http, name, _)| self.is_writer(idx, *http, name))?;
        // std.http's `json(status, value)`, not `r.json()`, which reads.
        if http && self.sigs[idx].params.first().is_none_or(|p| p.1 != Ty::Int) {
            return None;
        }
        self.writer_fn(http, copy)
    }

    /// A call writing JSON for `binding`'s first type: refused when the
    /// type has fields with rules and no viewer is given, or the viewer
    /// isn't the type the rules take.
    pub(crate) fn check_viewer(&mut self, idx: usize, binding: &[Option<Ty>], span: Span) {
        let Some(Some(t)) = binding.first() else { return };
        let plain = ["encode", "json_text", "encode_only"].iter().any(|n| self.is_writer(idx, false, n))
            || (self.is_writer(idx, true, "json") && self.sigs[idx].params.first().is_some_and(|p| p.1 == Ty::Int));
        let seen = WRITERS.iter().any(|(http, _, copy)| self.writer_fn(*http, copy) == Some(idx));
        if !plain && !seen {
            return;
        }
        let ruled = self.ruled_fields(t);
        let Some(first) = ruled.first() else { return };
        if plain {
            self.err(span, format!("{} can't be sent without its viewer: `{}.{}` is shown by `{}`", t.name(), first.owner, first.field, first.rule),
                format!("pass the {} who asks: `json(200, value, viewer: v)` or `encode(value, viewer: v)`", first.viewer.name()));
            return;
        }
        let Some(Some(viewer)) = binding.get(1) else { return };
        if matches!(viewer, Ty::Param(_) | Ty::Error) {
            return;
        }
        if let Some(r) = ruled.iter().find(|r| r.viewer != *viewer) {
            self.err(span, format!("`{}.{}`'s rule `{}` takes {}, and the viewer here is {}", r.owner, r.field, r.rule, r.viewer.name(), viewer.name()),
                format!("pass a {}", r.viewer.name()));
        }
    }

    /// The fields with rules in `t` and the types it holds.
    pub(crate) fn ruled_fields(&self, t: &Ty) -> Vec<Ruled> {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        self.collect_ruled(t, &mut seen, &mut out);
        out
    }

    fn collect_ruled(&self, t: &Ty, seen: &mut Vec<Ty>, out: &mut Vec<Ruled>) {
        match t {
            Ty::Array(x) | Ty::Opt(x) | Ty::Map(_, x) => self.collect_ruled(x, seen, out),
            Ty::Tuple(ts) => ts.iter().for_each(|x| self.collect_ruled(x, seen, out)),
            Ty::Record(r) | Ty::Sum(r) => {
                if seen.contains(t) {
                    return;
                }
                seen.push(t.clone());
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                let shape = self.json_shapes.get(&r.id);
                for (tag, v) in self.types[r.id].variants.iter().enumerate() {
                    for (fi, (name, ft)) in v.fields.iter().enumerate() {
                        if let Some(rule) = shape.and_then(|s| s.visible.get(tag)).and_then(|fs| fs[fi].as_ref()) {
                            if !out.iter().any(|o: &Ruled| o.owner == self.types[r.id].name && o.field == *name) {
                                out.push(Ruled { owner: self.types[r.id].name.clone(), field: name.clone(), rule: rule.name.clone(), viewer: rule.viewer.clone() });
                            }
                        }
                        self.collect_ruled(&generic::subst(ft, &binding), seen, out);
                    }
                }
            }
            _ => {}
        }
    }
}
