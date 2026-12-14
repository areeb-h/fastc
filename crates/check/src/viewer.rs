//! Field rules' viewers (ADR 0061 section 4). A type whose fields have
//! `visible:` rules, or that holds one, is sent with its viewer:
//! `json(200, view, viewer: v)` or `encode(view, viewer: v)`, which call
//! the copies the compiler writes to leave out what the viewer can't see.
//! Sent without one, or with a viewer of another type, it's an error.
//! A type whose fields have `writable:` rules (section 5) is decoded the
//! same way, `decode(text, viewer: v)`.
use super::*;
use crate::builtins::Known;
use crate::args::Args;

/// A field with a rule, found in a type being sent.
pub(crate) struct Ruled {
    pub owner: String,
    pub field: String,
    pub rule: String,
    pub viewer: Ty,
}

/// The functions writing JSON, and the copies taking a viewer that
/// `viewer:` calls instead; then reading it.
const WRITERS: [(Known, Known); 4] = [(Known::Encode, Known::EncodeFor), (Known::EncodeOnly, Known::EncodeOnlyFor), (Known::JsonKeys, Known::JsonKeysFor),
    (Known::Json, Known::JsonFor)];
const READER: (Known, Known) = (Known::Decode, Known::DecodeFor);

/// Every function reading a type from outside, the copy taking its viewer,
/// and what to write instead when a viewer is needed: JSON, then HTML
/// forms (ADR 0076 section 6).
const READERS: [(Known, Known, &str); 4] = [
    (Known::Decode, Known::DecodeFor, "decode(text, viewer: v)"),
    (Known::DecodeForm, Known::DecodeFormFor, "decode_form_for(fields, v)"),
    (Known::ReadForm, Known::ReadFormFor, "form_for(r, v)"),
    (Known::ActionRead, Known::ActionReadFor, "action.read_for(r, key, session, v)"),
];

/// Which of a type's rules a call asks.
#[derive(Clone, Copy, PartialEq)]
enum Rules {
    Visible,
    Writable,
}

impl Checker<'_> {
    /// The copy taking a viewer that a call to `idx` naming `viewer:`
    /// goes to.
    pub(crate) fn viewer_copy(&self, idx: usize, given: &Args) -> Option<usize> {
        if !given.named.iter().any(|n| n.label == "viewer") {
            return None;
        }
        let &(_, copy) = WRITERS.iter().chain([&READER]).find(|(plain, _)| self.is_known(idx, *plain))?;
        self.known(copy)
    }

    /// A call writing JSON for `binding`'s first type: refused when the
    /// type has fields with rules and no viewer is given, or the viewer
    /// isn't the type the rules take.
    pub(crate) fn check_viewer(&mut self, idx: usize, binding: &[Option<Ty>], span: Span) {
        let Some(Some(t)) = binding.first() else { return };
        self.check_reader(idx, t, binding.get(1).cloned().flatten(), span);
        let plain = [Known::Encode, Known::JsonText, Known::EncodeOnly, Known::Json].iter().any(|&k| self.is_known(idx, k));
        let seen = WRITERS.iter().any(|&(_, copy)| self.is_known(idx, copy));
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

    /// A call decoding `t`: refused when `t` has fields with `writable:`
    /// rules and no viewer is given, or a viewer of another type, and when
    /// a type it holds has them, since they are checked on a body's own
    /// fields.
    fn check_reader(&mut self, idx: usize, t: &Ty, viewer: Option<Ty>, span: Span) {
        let plain = READERS.iter().any(|r| self.is_known(idx, r.0)) || self.is_known(idx, Known::ReadJson);
        let seen = READERS.iter().any(|r| self.is_known(idx, r.1));
        let instead = READERS.iter().find(|r| self.is_known(idx, r.0)).map_or(READERS[0].2, |r| r.2);
        if !plain && !seen {
            return;
        }
        let all = self.collected(t, Rules::Writable);
        let (own, inner): (Vec<&Ruled>, Vec<&Ruled>) = all.iter().partition(|r| matches!(t, Ty::Record(x) | Ty::Sum(x) if self.types[x.id].name == r.owner));
        if let Some(r) = inner.first() {
            self.err(span, format!("`{}.{}`'s `writable:` rule is checked where {} is the body, and here it's inside {}", r.owner, r.field, r.owner, t.name()),
                format!("decode {} itself, or give {}'s field the rule", r.owner, t.name()));
            return;
        }
        let Some(first) = own.first() else { return };
        if plain {
            self.err(span, format!("{} can't be decoded without its viewer: `{}.{}` is set only by `{}`", t.name(), first.owner, first.field, first.rule),
                format!("pass the {} who sends it: `{instead}`", first.viewer.name()));
            return;
        }
        if let Some(viewer) = viewer.filter(|v| !matches!(v, Ty::Param(_) | Ty::Error) && *v != first.viewer) {
            self.err(span, format!("`{}.{}`'s rule `{}` takes {}, and the viewer here is {}", first.owner, first.field, first.rule, first.viewer.name(), viewer.name()),
                format!("pass a {}", first.viewer.name()));
        }
    }

    /// Handler `hname`'s body `pname` of type `t`, decoded with the state
    /// as the viewer of its `writable:` rules: refused when the state is
    /// another type, or a type the body holds has rules.
    pub(crate) fn check_body_rules(&mut self, hname: &str, pname: &str, t: &Ty, state: &Ty, span: Span) -> bool {
        let all = self.collected(t, Rules::Writable);
        let owner = |r: &Ruled| matches!(t, Ty::Record(x) | Ty::Sum(x) if self.types[x.id].name == r.owner);
        if let Some(r) = all.iter().find(|r| !owner(r)) {
            self.err(span, format!("`{}.{}`'s `writable:` rule is checked where {} is the body, and `{pname}` is {}", r.owner, r.field, r.owner, t.name()),
                format!("take {} as the body, or give {}'s field the rule", r.owner, t.name()));
            return false;
        }
        if let Some(r) = all.iter().find(|r| r.viewer != *state) {
            self.err(span, format!("`{hname}`'s body `{pname}` has `{}.{}`, set only by `{}` for a {}, and its state is {}", r.owner, r.field, r.rule, r.viewer.name(), state.name()),
                format!("a body is read with the handler's state as the viewer: take a {} first, made by a guard", r.viewer.name()));
            return false;
        }
        true
    }

    /// Whether `t` has fields with `writable:` rules.
    pub(crate) fn sets_by_rule(&self, t: &Ty) -> bool {
        !self.collected(t, Rules::Writable).is_empty()
    }

    /// The fields with `visible:` rules in `t` and the types it holds.
    pub(crate) fn ruled_fields(&self, t: &Ty) -> Vec<Ruled> {
        self.collected(t, Rules::Visible)
    }

    fn collected(&self, t: &Ty, which: Rules) -> Vec<Ruled> {
        let mut out = Vec::new();
        let mut seen = Vec::new();
        self.collect_ruled(t, which, &mut seen, &mut out);
        out
    }

    fn collect_ruled(&self, t: &Ty, which: Rules, seen: &mut Vec<Ty>, out: &mut Vec<Ruled>) {
        match t {
            Ty::Array(x) | Ty::Opt(x) | Ty::Map(_, x) => self.collect_ruled(x, which, seen, out),
            Ty::Tuple(ts) => ts.iter().for_each(|x| self.collect_ruled(x, which, seen, out)),
            Ty::Record(r) | Ty::Sum(r) => {
                if seen.contains(t) {
                    return;
                }
                seen.push(t.clone());
                let binding: Vec<Option<Ty>> = r.args.iter().cloned().map(Some).collect();
                let shape = self.json_shapes.get(&r.id);
                for (tag, v) in self.types[r.id].variants.iter().enumerate() {
                    for (fi, (name, ft)) in v.fields.iter().enumerate() {
                        let rules = shape.map(|s| if which == Rules::Visible { &s.visible } else { &s.writable });
                        if let Some(rule) = rules.and_then(|rs| rs.get(tag)).and_then(|fs| fs[fi].as_ref()) {
                            if !out.iter().any(|o: &Ruled| o.owner == self.types[r.id].name && o.field == *name) {
                                out.push(Ruled { owner: self.types[r.id].name.clone(), field: name.clone(), rule: rule.name.clone(), viewer: rule.viewer.clone() });
                            }
                        }
                        self.collect_ruled(&generic::subst(ft, &binding), which, seen, out);
                    }
                }
            }
            _ => {}
        }
    }
}
