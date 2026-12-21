//! The slots a value holds in place: one for each number, flag, reference
//! or other value held whole, and the fields of the records, variants,
//! tuples and optionals it holds by value, in the largest variant of a
//! sum. A value may hold at most `TYPE_PARTS_LIMIT`: a record of two of
//! another, nested again and again, doubles its C size each time.
//!
//! Every type in a value's type, behind an array or a map too, and each
//! record's type arguments, is counted the same way. A record or sum is
//! counted once for each set of its type arguments' slots, for as long as
//! the checker runs (`Slots::decls`), and each type asked about is
//! remembered (`Slots::types`), so the checker spends time in proportion
//! to the declarations and the types it meets. Nothing here recurses as
//! deep as declarations name one another: types are walked, and
//! declarations counted, with lists of their own.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::types::TYPE_PARTS_LIMIT;

/// A declaration and the slots of its type arguments.
type Key = (usize, Vec<usize>);

/// What the checker has counted.
#[derive(Default)]
pub(crate) struct Slots {
    /// Each declaration's slots with its arguments', `None` if too many.
    decls: HashMap<Key, Option<usize>>,
    /// Whether each type asked about is too large.
    types: HashMap<Ty, bool>,
}

/// A type's slots, in a walk: counted, too many, or waiting for
/// declarations not counted yet.
#[derive(Clone, Copy)]
enum Got {
    Value(usize),
    Large,
    Wait,
}

/// The types a type is made of.
fn parts(t: &Ty) -> Vec<&Ty> {
    match t {
        Ty::Array(x) | Ty::Opt(x) | Ty::Block(x) => vec![x],
        Ty::Map(k, v) => vec![k, v],
        Ty::Tuple(xs) | Ty::Errs(xs) => xs.iter().collect(),
        Ty::Fail(x, es) => std::iter::once(&**x).chain(es).collect(),
        Ty::Fn(ps, r) => ps.iter().chain(std::iter::once(&**r)).collect(),
        Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) => r.args.iter().collect(),
        _ => Vec::new(),
    }
}

impl Slots {
    /// Forgets what was counted: declarations have changed.
    pub(crate) fn clear(&mut self) {
        self.decls.clear();
        self.types.clear();
    }

    /// Whether a value of type `t`, or of any type in it, holds more than
    /// `TYPE_PARTS_LIMIT` slots in place.
    pub(crate) fn too_large(&mut self, types: &[HType], t: &Ty) -> bool {
        if !matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Tuple(_) | Ty::Opt(_) | Ty::Array(_) | Ty::Map(..) | Ty::Fn(..) | Ty::Fail(..) | Ty::Errs(_) | Ty::Handle(_) | Ty::Block(_)) {
            return false;
        }
        if let Some(&large) = self.types.get(t) {
            return large;
        }
        let large = loop {
            let mut missing = Vec::new();
            match self.walk(types, t, &[], &HashSet::new(), &mut missing) {
                Got::Value(_) => break false,
                Got::Large => break true,
                Got::Wait => self.count(types, missing),
            }
        };
        self.types.insert(t.clone(), large);
        large
    }

    /// Counts the declarations in `missing`, and those they need first, on
    /// a list rather than by recursion. One being counted (`active`), met
    /// again, is behind an array (one holding itself by value is refused
    /// before), so it counts as one there.
    fn count(&mut self, types: &[HType], missing: Vec<Key>) {
        let mut active: HashSet<Key> = HashSet::new();
        let mut todo: Vec<Key> = Vec::new();
        let push = |k: Key, active: &mut HashSet<Key>, todo: &mut Vec<Key>, decls: &HashMap<Key, Option<usize>>| {
            if !decls.contains_key(&k) && active.insert(k.clone()) {
                todo.push(k);
            }
        };
        for k in missing {
            push(k, &mut active, &mut todo, &self.decls);
        }
        while let Some(key) = todo.last().cloned() {
            let mut need = Vec::new();
            match self.declaration(types, &key, &active, &mut need) {
                Some(n) => {
                    todo.pop();
                    active.remove(&key);
                    self.decls.insert(key, n);
                }
                None => {
                    for k in need {
                        push(k, &mut active, &mut todo, &self.decls);
                    }
                }
            }
        }
    }

    /// The slots of declaration `key.0` with arguments of `key.1` slots:
    /// one, and the fields of its largest variant; `Some(None)` if too
    /// many, `None` while it waits for the declarations in `need`.
    fn declaration(&self, types: &[HType], key: &Key, active: &HashSet<Key>, need: &mut Vec<Key>) -> Option<Option<usize>> {
        let mut most = 0usize;
        let mut waiting = false;
        for v in &types[key.0].variants {
            let mut n = 0usize;
            for (_, f) in &v.fields {
                match self.walk(types, f, &key.1, active, need) {
                    Got::Value(k) => n = n.saturating_add(k),
                    Got::Large => return Some(None),
                    Got::Wait => waiting = true,
                }
            }
            most = most.max(n);
        }
        if waiting {
            return None;
        }
        let n = most.saturating_add(1);
        Some((n <= TYPE_PARTS_LIMIT).then_some(n))
    }

    /// The slots of `t`, its type parameters standing for values of `env`
    /// slots. A declaration not counted yet is added to `missing`; one in
    /// `active` counts as one.
    fn walk(&self, types: &[HType], t: &Ty, env: &[usize], active: &HashSet<Key>, missing: &mut Vec<Key>) -> Got {
        // Each type is entered, its parts walked, then left; `got` holds
        // the parts' results in order.
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<Got> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            if !left {
                if let Ty::Param(p) = t {
                    got.push(Got::Value(env.get(p.index).copied().unwrap_or(1)));
                    continue;
                }
                let ps = parts(t);
                todo.push((t, true));
                todo.extend(ps.into_iter().rev().map(|p| (p, false)));
                continue;
            }
            let k = parts(t).len();
            let mine = got.split_off(got.len() - k);
            let r = if mine.iter().any(|g| matches!(g, Got::Large)) {
                Got::Large
            } else if mine.iter().any(|g| matches!(g, Got::Wait)) {
                Got::Wait
            } else {
                let values = mine.iter().map(|g| if let Got::Value(n) = g { *n } else { 0 });
                match t {
                    Ty::Opt(_) | Ty::Tuple(_) => Got::Value(values.fold(1usize, usize::saturating_add)),
                    Ty::Record(r) | Ty::Sum(r) if r.id < types.len() => {
                        let key = (r.id, values.collect::<Vec<_>>());
                        match self.decls.get(&key) {
                            Some(Some(n)) => Got::Value(*n),
                            Some(None) => Got::Large,
                            None if active.contains(&key) => Got::Value(1),
                            None => {
                                missing.push(key);
                                Got::Wait
                            }
                        }
                    }
                    _ => Got::Value(1),
                }
            };
            got.push(match r {
                Got::Value(n) if n > TYPE_PARTS_LIMIT => Got::Large,
                r => r,
            });
        }
        got.pop().unwrap_or(Got::Value(1))
    }
}

/// The records and sums type `t` names, anywhere in it.
fn named_in(t: &Ty) -> Vec<usize> {
    let mut ids = Vec::new();
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        if let Ty::Record(r) | Ty::Sum(r) | Ty::Handle(r) = t {
            ids.push(r.id);
        }
        todo.extend(parts(t));
    }
    ids
}

/// The refusal of a value too large.
pub(crate) const VALUE_TOO_LARGE: &str = "the records, tuples and optionals in it hold more than 10000 values in place";
pub(crate) const VALUE_TOO_LARGE_HELP: &str = "hold the repeated part in an array, or split the record: each copy of it is copied whole";

impl Checker<'_> {
    /// Whether a value of type `t` would be too large (`Slots::too_large`).
    pub(crate) fn value_too_large(&mut self, t: &Ty) -> bool {
        self.slots.too_large(&self.types, t)
    }

    /// Refuses a declared type, a parameter's or a result's, whose values
    /// would be too large; true if it does.
    pub(crate) fn refuse_too_large_value(&mut self, t: &Ty, span: Span, what: &str) -> bool {
        if !self.value_too_large(t) {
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
            let large: HashSet<usize> = (first..first + spans.len()).filter(|&id| {
                let t = of(&self.types, id);
                self.value_too_large(&t)
            }).collect();
            if large.is_empty() {
                return;
            }
            let names_large = |types: &[HType], id: usize| types[id].variants.iter()
                .flat_map(|v| v.fields.iter().flat_map(|(_, f)| named_in(f))).any(|h| h != id && large.contains(&h));
            let mut causes: Vec<usize> = large.iter().copied().filter(|&id| !names_large(&self.types, id)).collect();
            if causes.is_empty() {
                // Each names another: through arrays, they name one another.
                causes = large.iter().copied().collect();
            }
            causes.sort_unstable();
            for id in causes {
                let (module, span) = spans[id - first];
                self.current_module = module;
                let name = format!("a value of `{}`", self.types[id].name);
                let t = of(&self.types, id);
                self.refuse_too_large_value(&t, span, &name);
                for v in &mut self.types[id].variants {
                    v.fields.iter_mut().for_each(|f| f.1 = Ty::Error);
                }
            }
            self.slots.clear();
        }
    }
}
