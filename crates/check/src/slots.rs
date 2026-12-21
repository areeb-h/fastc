//! The slots a value holds in place: one for each number, flag, reference
//! or other value held whole, and the fields of the records, variants,
//! tuples and optionals it holds by value, in the largest variant of a
//! sum. A value may hold at most `TYPE_PARTS_LIMIT`: a record of two of
//! another, nested again and again, doubles its C size each time.
//!
//! Every type in a value's type, behind an array or a map too, and each
//! record's type arguments, is held to that. Three things are counted
//! once, for as long as the checker runs, each by itself first:
//!
//! - `values`: a declaration's slots, for the slots of its type
//!   arguments. Only what a value holds in place is followed, and nothing
//!   holds itself in place, so these are counted along one path at a time
//!   with no assumption about another: a declaration on the path met
//!   again holds itself, without end, and is too large.
//! - `deep`: whether a generic type with its arguments, or a type in it,
//!   behind arrays too, is too large. These can name one another, so a
//!   search counts as fine only what it finished without meeting one too
//!   large; meeting one makes every type on its path too large.
//! - `types`: the answer for each type asked about.
//!
//! A declared type refused (`refused`) counts as one slot wherever it is
//! named, so one refusal is not repeated by every type that names it.
//! Nothing here recurses as deep as declarations name one another.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::types::TYPE_PARTS_LIMIT;

/// A declaration and the slots of its type arguments.
type Key = (usize, Vec<usize>);

/// What the checker has counted.
#[derive(Default)]
pub(crate) struct Slots {
    values: HashMap<Key, Option<usize>>,
    deep: HashMap<Key, bool>,
    types: HashMap<Ty, bool>,
    refused: HashSet<usize>,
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

/// `n` slots, or none past the limit.
fn within(n: usize) -> Option<usize> {
    (n <= TYPE_PARTS_LIMIT).then_some(n)
}

impl Slots {
    /// The slots of a value of type `t` held in place, its type
    /// parameters standing for values of `env` slots; `None` if too many.
    /// `Err` names a declaration to count first. Arrays, maps and other
    /// values held by reference are one slot, and nothing in them is read.
    fn in_place(&self, types: &[HType], t: &Ty, env: &[usize], path: &HashSet<Key>) -> Result<Option<usize>, Key> {
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<Option<usize>> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            if !left {
                match t {
                    Ty::Param(p) => got.push(Some(env.get(p.index).copied().unwrap_or(1))),
                    Ty::Opt(_) | Ty::Tuple(_) | Ty::Record(_) | Ty::Sum(_) => {
                        todo.push((t, true));
                        todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                    }
                    _ => got.push(Some(1)),
                }
                continue;
            }
            let mine = got.split_off(got.len() - parts(t).len());
            let n = match mine.into_iter().collect::<Option<Vec<usize>>>() {
                None => None,
                Some(values) => match t {
                    Ty::Record(r) | Ty::Sum(r) => self.value_at(types, r.id, values, path)?,
                    _ => within(values.iter().fold(1usize, |a, &b| a.saturating_add(b))),
                },
            };
            got.push(n);
        }
        Ok(got.pop().flatten())
    }

    /// The slots of declaration `id` with arguments of `args` slots, if
    /// counted; `Err` names the declaration to count first: the one with
    /// every argument of one slot, which says whether it is refused, then
    /// this one. One on `path` holds itself in place: too large.
    fn value_at(&self, types: &[HType], id: usize, args: Vec<usize>, path: &HashSet<Key>) -> Result<Option<usize>, Key> {
        if id >= types.len() || self.refused.contains(&id) {
            return Ok(Some(1));
        }
        let ones = vec![1; args.len()];
        if args != ones {
            let first = (id, ones);
            if path.contains(&first) {
                return Ok(None);
            }
            if !self.values.contains_key(&first) {
                return Err(first);
            }
        }
        let key = (id, args);
        match self.values.get(&key) {
            Some(n) => Ok(*n),
            None if path.contains(&key) => Ok(None),
            None => Err(key),
        }
    }

    /// Counts `key` and what it holds in place first, along one path.
    /// A declaration too large with every argument of one slot is refused.
    fn count(&mut self, types: &[HType], key: Key) {
        let mut path = vec![key.clone()];
        let mut on: HashSet<Key> = HashSet::from([key]);
        while let Some(key) = path.last().cloned() {
            match self.declaration(types, &key, &on) {
                Err(need) => {
                    on.insert(need.clone());
                    path.push(need);
                }
                Ok(n) => {
                    path.pop();
                    on.remove(&key);
                    if n.is_none() && key.1.iter().all(|&a| a == 1) {
                        self.refused.insert(key.0);
                    }
                    self.values.insert(key, n);
                }
            }
        }
    }

    /// One slot, and the fields of the largest variant of declaration
    /// `key.0` with arguments of `key.1` slots.
    fn declaration(&self, types: &[HType], key: &Key, path: &HashSet<Key>) -> Result<Option<usize>, Key> {
        let mut most = 0usize;
        for v in &types[key.0].variants {
            let mut n = 0usize;
            for (_, f) in &v.fields {
                match self.in_place(types, f, &key.1, path)? {
                    Some(k) => n = n.saturating_add(k),
                    None => return Ok(None),
                }
            }
            most = most.max(n);
        }
        Ok(within(most.saturating_add(1)))
    }

    /// `value_at`, counting what it needs.
    fn value_of(&mut self, types: &[HType], id: usize, args: Vec<usize>) -> Option<usize> {
        loop {
            match self.value_at(types, id, args.clone(), &HashSet::new()) {
                Ok(n) => return n,
                Err(need) => self.count(types, need),
            }
        }
    }

    /// Whether some type in `t`, behind arrays too, holds more than the
    /// limit in place, its type parameters standing for values of `env`
    /// slots; and the generic types with their arguments it names, to be
    /// searched (`deep`). A declared type named without arguments is
    /// checked where it is declared.
    fn every_part(&mut self, types: &[HType], t: &Ty, env: &[usize]) -> (bool, Vec<Key>) {
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<usize> = Vec::new();
        let mut generic = Vec::new();
        while let Some((t, left)) = todo.pop() {
            if !left {
                if let Ty::Param(p) = t {
                    got.push(env.get(p.index).copied().unwrap_or(1));
                } else {
                    todo.push((t, true));
                    todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                }
                continue;
            }
            let mine = got.split_off(got.len() - parts(t).len());
            let n = match t {
                Ty::Opt(_) | Ty::Tuple(_) => within(mine.iter().fold(1usize, |a, &b| a.saturating_add(b))),
                Ty::Record(r) | Ty::Sum(r) => {
                    let n = self.value_of(types, r.id, mine.clone());
                    if !mine.is_empty() && r.id < types.len() && !self.refused.contains(&r.id) {
                        generic.push((r.id, mine));
                    }
                    n
                }
                _ => Some(1),
            };
            let Some(n) = n else { return (true, Vec::new()) };
            got.push(n);
        }
        (false, generic)
    }

    /// Whether generic type `key`, or a type in it, behind arrays too, is
    /// too large: a search through the generic types it names. One found
    /// too large makes those on the search's path too large; a search
    /// that finds none counts every type it met as fine.
    fn deep(&mut self, types: &[HType], key: Key) -> bool {
        if let Some(&large) = self.deep.get(&key) {
            return large;
        }
        let mut seen: HashSet<Key> = HashSet::from([key.clone()]);
        let mut stack: Vec<(Key, Vec<Key>, usize)> = Vec::new();
        let mut next = Some(key);
        loop {
            if let Some(k) = next.take() {
                match self.named(types, &k) {
                    Some(named) => stack.push((k, named, 0)),
                    None => {
                        self.deep.insert(k, true);
                        for (k, _, _) in stack {
                            self.deep.insert(k, true);
                        }
                        return true;
                    }
                }
            }
            let Some((_, named, at)) = stack.last_mut() else { break };
            if *at == named.len() {
                stack.pop();
                continue;
            }
            let k = named[*at].clone();
            *at += 1;
            match self.deep.get(&k) {
                Some(true) => {
                    for (k, _, _) in stack {
                        self.deep.insert(k, true);
                    }
                    return true;
                }
                Some(false) => {}
                None => {
                    if seen.insert(k.clone()) {
                        next = Some(k);
                    }
                }
            }
        }
        for k in seen {
            self.deep.insert(k, false);
        }
        false
    }

    /// The generic types generic type `key`'s fields name, or `None` if a
    /// type in them is too large.
    fn named(&mut self, types: &[HType], key: &Key) -> Option<Vec<Key>> {
        let mut named = Vec::new();
        for v in &types[key.0].variants {
            for (_, f) in &v.fields {
                let (large, keys) = self.every_part(types, f, &key.1);
                if large {
                    return None;
                }
                named.extend(keys);
            }
        }
        Some(named)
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
        let (mut large, generic) = self.every_part(types, t, &[]);
        large = large || generic.into_iter().any(|k| self.deep(types, k));
        self.types.insert(t.clone(), large);
        large
    }
}

/// Each node's strongly connected group in a graph of `edges`, found
/// without recursion (Tarjan's algorithm).
fn groups(edges: &[Vec<usize>]) -> Vec<usize> {
    let n = edges.len();
    let (mut index, mut low, mut group) = (vec![usize::MAX; n], vec![0; n], vec![usize::MAX; n]);
    let (mut on, mut stack, mut count, mut groups) = (vec![false; n], Vec::new(), 0, 0);
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut calls = vec![(root, 0usize)];
        index[root] = count;
        low[root] = count;
        count += 1;
        stack.push(root);
        on[root] = true;
        while let Some(&mut (v, ref mut at)) = calls.last_mut() {
            if let Some(&w) = edges[v].get(*at) {
                *at += 1;
                if index[w] == usize::MAX {
                    index[w] = count;
                    low[w] = count;
                    count += 1;
                    stack.push(w);
                    on[w] = true;
                    calls.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            calls.pop();
            if let Some(&(parent, _)) = calls.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    group[w] = groups;
                    if w == v {
                        break;
                    }
                }
                groups += 1;
            }
        }
    }
    group
}

/// The records and sums in `t`, anywhere in it.
fn user_types(t: &Ty) -> Vec<(&TyRef, &Ty)> {
    let mut found = Vec::new();
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        if let Ty::Record(r) | Ty::Sum(r) = t {
            found.push((r, t));
        }
        todo.extend(parts(t));
    }
    found
}

/// The type parameters in `t`, anywhere in it.
fn params_in(t: &Ty) -> Vec<usize> {
    let mut found = Vec::new();
    let mut todo = vec![t];
    while let Some(t) = todo.pop() {
        if let Ty::Param(p) = t {
            found.push(p.index);
        }
        todo.extend(parts(t));
    }
    found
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

    /// Refuses the declared types from `first` on, once those that contain
    /// themselves are refused, in one pass:
    ///
    /// 1. one naming a copy whose type argument is made from a type
    ///    parameter that comes back to it, like `R[(T, T)]` in
    ///    `type R[T](v: T, a: [R[(T, T)]])`: its values would have types
    ///    without end (`growing_copies`);
    /// 2. one whose values hold more than the limit in place, its type
    ///    parameters taken as one slot each, a refused type named in it
    ///    taken as one slot too;
    /// 3. one with a type in its fields, behind arrays too, that is too
    ///    large, other than a declared type named without arguments, which
    ///    is checked where it is declared.
    ///
    /// Each refused type's fields are then taken as errors.
    pub(crate) fn refuse_too_large_types(&mut self, first: usize, spans: &[(usize, Span)]) {
        let n = spans.len();
        let growing = self.growing_copies(first, n);
        for (i, held) in growing.iter().enumerate() {
            if held.is_some() {
                self.slots.refused.insert(first + i);
            }
        }
        let ones = |c: &Self, id: usize| vec![1; c.type_generics.get(id).map_or(0, Vec::len)];
        for id in first..first + n {
            let args = ones(self, id);
            self.slots.value_of(&self.types, id, args);
        }
        let mut large: Vec<bool> = (first..first + n).map(|id| growing[id - first].is_none() && self.slots.refused.contains(&id)).collect();
        for id in first..first + n {
            if self.slots.refused.contains(&id) {
                continue;
            }
            let env = ones(self, id);
            let fields: Vec<Ty> = self.types[id].variants.iter().flat_map(|v| v.fields.iter().map(|(_, f)| f.clone())).collect();
            large[id - first] = fields.iter().any(|f| {
                let (big, generic) = self.slots.every_part(&self.types, f, &env);
                big || generic.into_iter().any(|k| self.slots.deep(&self.types, k))
            });
        }
        if large.iter().any(|&l| l) {
            for (i, &l) in large.iter().enumerate() {
                if l {
                    self.slots.refused.insert(first + i);
                }
            }
            // What was counted before these were refused counts them whole.
            self.slots.values.clear();
        }
        self.slots.deep.clear();
        self.slots.types.clear();
        for i in 0..n {
            let id = first + i;
            let (module, span) = spans[i];
            self.current_module = module;
            let name = self.types[id].name.clone();
            if let Some(held) = &growing[i] {
                self.err(span, format!("`{name}` holds `{held}`, whose type argument grows each time the copy is named again, so its values would have types without end"),
                    "pass the type parameters on unchanged, or hold the growing part in a type of its own");
            } else if large[i] {
                self.err(span, format!("a value of `{name}` is too large: {VALUE_TOO_LARGE}"), VALUE_TOO_LARGE_HELP);
            } else {
                continue;
            }
            for v in &mut self.types[id].variants {
                v.fields.iter_mut().for_each(|f| f.1 = Ty::Error);
            }
        }
    }

    /// For each declared type from `first` on, of `n`, the copy of a type
    /// it names, itself or one naming it again, whose type argument is made
    /// from one of its type parameters, through a cycle that comes back to
    /// that parameter: `R[(T, T)]` in `type R[T](v: T, a: [R[(T, T)]])`.
    /// Copying such a type never ends. Type parameters are followed in a
    /// graph of their own, its strongly connected groups found once.
    fn growing_copies(&self, first: usize, n: usize) -> Vec<Option<String>> {
        let count = |id: usize| self.type_generics.get(id).map_or(0, Vec::len);
        let mut base = Vec::with_capacity(n + 1);
        base.push(0usize);
        for id in first..first + n {
            base.push(base[base.len() - 1] + count(id));
        }
        // Edges from a parameter to the parameter its type is passed for,
        // and whether it is passed inside another type.
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); base[n]];
        let mut grows: Vec<(usize, usize, usize, &Ty)> = Vec::new();
        for i in 0..n {
            for v in &self.types[first + i].variants {
                for (_, f) in &v.fields {
                    for (r, t) in user_types(f) {
                        let Some(j) = r.id.checked_sub(first).filter(|&j| j < n) else { continue };
                        for (a, arg) in r.args.iter().enumerate().take(count(r.id)) {
                            for p in params_in(arg).into_iter().filter(|&p| p < count(first + i)) {
                                edges[base[i] + p].push(base[j] + a);
                                if !matches!(arg, Ty::Param(_)) {
                                    grows.push((i, base[i] + p, base[j] + a, t));
                                }
                            }
                        }
                    }
                }
            }
        }
        let group = groups(&edges);
        let mut found = vec![None; n];
        for (i, from, to, t) in grows {
            if group[from] == group[to] && found[i].is_none() {
                found[i] = Some(t.name());
            }
        }
        found
    }
}
