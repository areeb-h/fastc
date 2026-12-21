//! The slots a value holds in place: one for each number, flag, reference
//! or other value held whole, and the fields of the records, variants,
//! tuples and optionals it holds by value, in the largest variant of a
//! sum. A value may hold at most `TYPE_PARTS_LIMIT`: a record of two of
//! another, nested again and again, doubles its C size each time.
//!
//! Every type in a value's type, behind an array or a map too, and each
//! record's type arguments, is held to that. Each declaration is worked
//! out once, in the order declarations need one another, as formulas in
//! the slots of its type arguments (`Form`): its own slots, and the most
//! slots of any type in it, behind arrays too (`deep`). A formula is the
//! most of a few sums `c + m1·a1 + m2·a2 + …`, its numbers stopping just
//! past the limit, so a type is measured in time in proportion to its
//! size, whatever the declarations it names. Declarations naming one
//! another through arrays are settled together, a few passes over them.
//!
//! A declared type refused (`refused`) counts as one slot wherever it is
//! named, so one refusal is not repeated by every type that names it.
//! Nothing here recurses as deep as declarations name one another.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::types::TYPE_PARTS_LIMIT;

/// Just past the limit: every number in a formula stops here.
const OVER: u64 = TYPE_PARTS_LIMIT as u64 + 1;

/// The most sums a formula keeps; past that they are merged into one
/// taking each number's most, which counts no fewer slots.
const PIECES: usize = 8;

/// The most passes over declarations naming one another through arrays;
/// past that they are taken as too large.
const PASSES: usize = 100;

/// `c + m1·a1 + m2·a2 + …`, in the slots of the type arguments.
type Piece = (u64, Vec<u64>);

/// The most of its pieces: the slots of a type for its arguments' slots.
#[derive(Clone, PartialEq, Debug)]
struct Form(Vec<Piece>);

fn konst(c: u64, k: usize) -> Form {
    Form(vec![(c.min(OVER), vec![0; k])])
}

fn param(i: usize, k: usize) -> Form {
    let mut m = vec![0; k];
    if i < k {
        m[i] = 1;
    }
    Form(vec![(0, m)])
}

/// Clamps, drops pieces another is at least everywhere, merges past
/// `PIECES`, and sorts.
fn norm(mut ps: Vec<Piece>, k: usize) -> Form {
    for p in &mut ps {
        p.0 = p.0.min(OVER);
        p.1.iter_mut().for_each(|m| *m = (*m).min(OVER));
    }
    if ps.iter().any(|p| p.0 >= OVER) {
        return konst(OVER, k);
    }
    ps.sort();
    ps.dedup();
    let covers = |p: &Piece, q: &Piece| p.0 >= q.0 && p.1.iter().zip(&q.1).all(|(a, b)| a >= b);
    let kept: Vec<Piece> = ps.iter().enumerate()
        .filter(|&(i, q)| !ps.iter().enumerate().any(|(j, p)| j != i && covers(p, q)))
        .map(|(_, q)| q.clone()).collect();
    if kept.len() > PIECES {
        let mut one = (0, vec![0; k]);
        for p in &kept {
            one.0 = one.0.max(p.0);
            one.1.iter_mut().zip(&p.1).for_each(|(a, b)| *a = (*a).max(*b));
        }
        return Form(vec![one]);
    }
    Form(kept)
}

fn add(a: &Form, b: &Form, k: usize) -> Form {
    let mut ps = Vec::new();
    for p in &a.0 {
        for q in &b.0 {
            ps.push((p.0.saturating_add(q.0), p.1.iter().zip(&q.1).map(|(x, y)| x.saturating_add(*y)).collect()));
        }
    }
    norm(ps, k)
}

fn most(a: &Form, b: &Form, k: usize) -> Form {
    norm(a.0.iter().chain(&b.0).cloned().collect(), k)
}

/// `f`, a declaration's formula, for arguments of the slots `args` give;
/// an argument no piece multiplies may be missing.
fn subst(f: &Form, args: &[Option<Form>], k: usize) -> Form {
    let mut out: Option<Form> = None;
    for (c, m) in &f.0 {
        let mut sum = konst(*c, k);
        for (i, &mi) in m.iter().enumerate().filter(|&(_, &mi)| mi > 0) {
            let Some(Some(a)) = args.get(i) else { continue };
            let scaled = Form(a.0.iter().map(|(ac, am)| (ac.saturating_mul(mi), am.iter().map(|x| x.saturating_mul(mi)).collect())).collect());
            sum = add(&sum, &norm(scaled.0, k), k);
        }
        out = Some(match out {
            Some(o) => most(&o, &sum, k),
            None => sum,
        });
    }
    out.unwrap_or_else(|| konst(0, k))
}

/// The slots `f` gives for arguments of `xs` slots.
fn eval(f: &Form, xs: &[u64]) -> u64 {
    f.0.iter().map(|(c, m)| {
        m.iter().zip(xs).fold(*c, |acc, (mi, x)| acc.saturating_add(mi.saturating_mul(*x)).min(OVER))
    }).max().unwrap_or(0)
}

/// Whether some piece of `f` multiplies argument `i`.
fn uses(f: &Form, i: usize) -> bool {
    f.0.iter().any(|p| p.1.get(i).is_some_and(|&m| m > 0))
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

/// What the checker has worked out.
#[derive(Default)]
pub(crate) struct Slots {
    /// Each declaration's slots and its deepest type's, for its type
    /// arguments' slots.
    forms: Vec<Option<(Form, Form)>>,
    /// Whether each type asked about is too large.
    types: HashMap<Ty, bool>,
    refused: HashSet<usize>,
}

impl Slots {
    /// Declaration `id`'s formulas, if worked out and not refused.
    fn forms_of(&self, id: usize) -> Option<&(Form, Form)> {
        if self.refused.contains(&id) {
            return None;
        }
        self.forms.get(id).and_then(Option::as_ref)
    }

    /// The slots of a value of type `t` held in place, as a formula in the
    /// `k` type parameters around it. Only what is held in place is
    /// followed, and of a declaration's arguments only those it holds.
    fn in_place(&self, t: &Ty, k: usize) -> Form {
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<Option<Form>> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            let user = match t {
                Ty::Record(r) | Ty::Sum(r) => Some(r),
                _ => None,
            };
            if !left {
                match t {
                    Ty::Param(p) => got.push(Some(param(p.index, k))),
                    Ty::Opt(_) | Ty::Tuple(_) => {
                        todo.push((t, true));
                        todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                    }
                    Ty::Record(r) | Ty::Sum(r) => {
                        todo.push((t, true));
                        let slots = self.forms_of(r.id).map(|f| &f.0);
                        for (i, a) in r.args.iter().enumerate().rev() {
                            if slots.is_some_and(|f| uses(f, i)) {
                                todo.push((a, false));
                            }
                        }
                    }
                    _ => got.push(Some(konst(1, k))),
                }
                continue;
            }
            let form = if let Some(r) = user {
                let slots = self.forms_of(r.id).map(|f| f.0.clone());
                let mut args: Vec<Option<Form>> = vec![None; r.args.len()];
                for i in (0..r.args.len()).rev() {
                    if slots.as_ref().is_some_and(|f| uses(f, i)) {
                        args[i] = got.pop().flatten();
                    }
                }
                match slots {
                    Some(f) => subst(&f, &args, k),
                    None => konst(1, k),
                }
            } else {
                let n = parts(t).len();
                let mine = got.split_off(got.len() - n);
                mine.iter().flatten().fold(konst(1, k), |acc, f| add(&acc, f, k))
            };
            got.push(Some(form));
        }
        got.pop().flatten().unwrap_or_else(|| konst(1, k))
    }

    /// The most slots of any type in `t`, behind arrays too, as a formula
    /// in the `k` type parameters around it; a type parameter alone counts
    /// none, as its argument is measured where it is written.
    fn deepest(&self, t: &Ty, k: usize) -> Form {
        // Each type's slots and its deepest type's slots.
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<(Form, Form)> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            if !left {
                if let Ty::Param(p) = t {
                    got.push((param(p.index, k), konst(0, k)));
                } else {
                    todo.push((t, true));
                    todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                }
                continue;
            }
            let mine = got.split_off(got.len() - parts(t).len());
            let deep_kids = mine.iter().fold(konst(0, k), |acc, (_, d)| most(&acc, d, k));
            let (slots, deep) = match t {
                Ty::Opt(_) | Ty::Tuple(_) => {
                    let s = mine.iter().fold(konst(1, k), |acc, (s, _)| add(&acc, s, k));
                    (s.clone(), s)
                }
                Ty::Record(r) | Ty::Sum(r) => match self.forms_of(r.id) {
                    Some((s, d)) => {
                        let args: Vec<Option<Form>> = mine.iter().map(|(s, _)| Some(s.clone())).collect();
                        (subst(s, &args, k), subst(d, &args, k))
                    }
                    None => (konst(1, k), konst(1, k)),
                },
                _ => (konst(1, k), konst(1, k)),
            };
            got.push((slots, most(&deep, &deep_kids, k)));
        }
        got.pop().map_or_else(|| konst(0, k), |(_, d)| d)
    }

    /// Declaration `id`'s slots: one, and its largest variant's fields.
    fn declaration(&self, types: &[HType], id: usize, k: usize) -> Form {
        let mut out = konst(0, k);
        for v in &types[id].variants {
            let sum = v.fields.iter().fold(konst(0, k), |acc, (_, f)| add(&acc, &self.in_place(f, k), k));
            out = most(&out, &sum, k);
        }
        add(&out, &konst(1, k), k)
    }

    /// Declaration `id`'s deepest type's slots, with its own.
    fn deep_of(&self, types: &[HType], id: usize, k: usize, slots: &Form) -> Form {
        types[id].variants.iter().flat_map(|v| &v.fields)
            .fold(slots.clone(), |acc, (_, f)| most(&acc, &self.deepest(f, k), k))
    }

    /// Whether a value of type `t`, or of any type in it, holds more than
    /// `TYPE_PARTS_LIMIT` slots in place: in time in proportion to `t`.
    pub(crate) fn too_large(&mut self, t: &Ty) -> bool {
        if !matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Tuple(_) | Ty::Opt(_) | Ty::Array(_) | Ty::Map(..) | Ty::Fn(..) | Ty::Fail(..) | Ty::Errs(_) | Ty::Handle(_) | Ty::Block(_)) {
            return false;
        }
        if let Some(&large) = self.types.get(t) {
            return large;
        }
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<u64> = Vec::new();
        let mut large = false;
        while let Some((t, left)) = todo.pop() {
            if !left {
                todo.push((t, true));
                todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                continue;
            }
            let mine = got.split_off(got.len() - parts(t).len());
            let n = match t {
                Ty::Opt(_) | Ty::Tuple(_) => mine.iter().fold(1u64, |a, b| a.saturating_add(*b)).min(OVER),
                Ty::Record(r) | Ty::Sum(r) => match self.forms_of(r.id) {
                    Some((s, d)) => {
                        large |= eval(d, &mine) >= OVER;
                        eval(s, &mine)
                    }
                    None => 1,
                },
                _ => 1,
            };
            large |= n >= OVER;
            got.push(n);
        }
        self.types.insert(t.clone(), large);
        large
    }
}

/// Each node's strongly connected group in a graph of `edges`, numbered
/// in the order the groups are found (each after those it reaches), and
/// the nodes in the order they were taken off the search's stack; found
/// without recursion (Tarjan's algorithm).
fn groups(edges: &[Vec<usize>]) -> (Vec<usize>, Vec<usize>) {
    let n = edges.len();
    let (mut index, mut low, mut group) = (vec![usize::MAX; n], vec![0; n], vec![usize::MAX; n]);
    let (mut on, mut stack, mut count, mut groups, mut order) = (vec![false; n], Vec::new(), 0, 0, Vec::new());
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
                    order.push(w);
                    if w == v {
                        break;
                    }
                }
                groups += 1;
            }
        }
    }
    (group, order)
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

/// Why a declared type is refused.
#[derive(Clone)]
enum Cause {
    Growing(String),
    Itself,
    Large,
}

impl Checker<'_> {
    /// Whether a value of type `t` would be too large (`Slots::too_large`).
    pub(crate) fn value_too_large(&mut self, t: &Ty) -> bool {
        self.slots.too_large(t)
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

    /// Refuses, at `span`, the copies of generic functions in `fns` if one
    /// has a value too large; true if it does.
    pub(crate) fn refuse_large_copies(&mut self, fns: &[HFn], span: Span) -> bool {
        let mut types: Vec<Ty> = Vec::new();
        for f in fns {
            types.push(f.ret.clone());
            types.extend(f.locals.iter().map(|l| l.ty.clone()));
            crate::visit::by_ref::walk_block(&f.body, &mut |n| {
                if let crate::visit::by_ref::Node::Expr(e) = n {
                    types.push(e.ty.clone());
                }
            });
            if types.drain(..).any(|t| self.value_too_large(&t)) {
                self.err(span, format!("a copy of a generic function here has a value that is too large: {VALUE_TOO_LARGE}"), VALUE_TOO_LARGE_HELP);
                return true;
            }
        }
        false
    }

    /// Works out the declared types from `first` on, of `spans`, and
    /// refuses, in one pass:
    ///
    /// 1. one naming a copy whose type argument is made from a type
    ///    parameter that comes back to it, like `R[(T, T)]` in
    ///    `type R[T](v: T, a: [R[(T, T)]])`: its values would have types
    ///    without end (`growing_copies`);
    /// 2. one containing itself through a type argument, like `X` and `Y`
    ///    in `type W[T](t: T)`, `type X(w: W[Y])`, `type Y(x: X)`
    ///    (`held_in_place`);
    /// 3. one whose values hold more than the limit in place, its type
    ///    parameters taken as one slot each;
    /// 4. one with a type in its fields, behind arrays too, too large.
    ///
    /// A refused type counts as one slot in those after it. With `report`,
    /// each refusal is reported (`modules`: in a program of modules) and
    /// the refused type's fields are taken as errors.
    pub(crate) fn refuse_too_large_types(&mut self, first: usize, spans: &[(usize, Span)], report: bool, modules: bool) {
        let n = spans.len();
        if self.slots.forms.len() < first + n {
            self.slots.forms.resize(first + n, None);
        }
        let count = |c: &Self, id: usize| c.type_generics.get(id).map_or(0, Vec::len);
        let mut cause: Vec<Option<Cause>> = self.growing_copies(first, n).into_iter().map(|g| g.map(Cause::Growing)).collect();
        for (i, c) in cause.iter().enumerate() {
            if c.is_some() {
                self.slots.refused.insert(first + i);
            }
        }
        let held = self.held_in_place(first, n);
        let (by_group, _) = groups(&held);
        let mut size = vec![0usize; n];
        by_group.iter().for_each(|&g| size[g] += 1);
        for i in 0..n {
            if cause[i].is_none() && (size[by_group[i]] > 1 || held[i].contains(&i)) {
                cause[i] = Some(Cause::Itself);
                self.slots.refused.insert(first + i);
            }
        }
        let refs: Vec<Vec<usize>> = (first..first + n).map(|id| {
            self.types[id].variants.iter().flat_map(|v| v.fields.iter().flat_map(|(_, f)| user_types(f)))
                .filter_map(|(r, _)| r.id.checked_sub(first).filter(|&j| j < n)).collect()
        }).collect();
        let (group, order) = groups(&refs);
        let mut at = 0;
        while at < order.len() {
            let end = (at..order.len()).find(|&j| group[order[j]] != group[order[at]]).unwrap_or(order.len());
            let members: Vec<usize> = order[at..end].to_vec();
            at = end;
            // Their slots, each after those it holds in place.
            let mut waiting: HashMap<usize, usize> = HashMap::new();
            let mut holders: HashMap<usize, Vec<usize>> = HashMap::new();
            for &i in members.iter().filter(|&&i| !self.slots.refused.contains(&(first + i))) {
                let needs: HashSet<usize> = held[i].iter().copied()
                    .filter(|&j| group[j] == group[i] && !self.slots.refused.contains(&(first + j))).collect();
                waiting.insert(i, needs.len());
                needs.into_iter().for_each(|j| holders.entry(j).or_default().push(i));
            }
            let mut ready: Vec<usize> = members.iter().copied().filter(|i| waiting.get(i) == Some(&0)).collect();
            while let Some(i) = ready.pop() {
                let id = first + i;
                let k = count(self, id);
                let slots = self.slots.declaration(&self.types, id, k);
                if eval(&slots, &vec![1; k]) >= OVER {
                    cause[i] = Some(Cause::Large);
                    self.slots.refused.insert(id);
                } else {
                    self.slots.forms[id] = Some((slots.clone(), slots));
                }
                for h in holders.remove(&i).unwrap_or_default() {
                    let w = waiting.get_mut(&h).expect("a holder waits");
                    *w -= 1;
                    if *w == 0 {
                        ready.push(h);
                    }
                }
            }
            // Their deepest types, settled together.
            let live: Vec<usize> = members.iter().copied()
                .filter(|&i| !self.slots.refused.contains(&(first + i)) && self.slots.forms[first + i].is_some()).collect();
            let alone = members.len() == 1 && !refs[members[0]].contains(&members[0]);
            let mut passes = 0;
            loop {
                let mut changed = false;
                for &i in &live {
                    let id = first + i;
                    let k = count(self, id);
                    let (slots, old) = self.slots.forms[id].clone().expect("worked out above");
                    let deep = most(&old, &self.slots.deep_of(&self.types, id, k, &slots), k);
                    if deep != old {
                        changed = true;
                        self.slots.forms[id] = Some((slots, deep));
                    }
                }
                passes += 1;
                if alone || !changed {
                    break;
                }
                if passes == PASSES {
                    for &i in &live {
                        let k = count(self, first + i);
                        if let Some(f) = self.slots.forms[first + i].as_mut() {
                            f.1 = konst(OVER, k);
                        }
                    }
                    break;
                }
            }
            let large: Vec<usize> = live.iter().copied().filter(|&i| {
                let id = first + i;
                let k = count(self, id);
                self.slots.forms[id].as_ref().is_some_and(|f| eval(&f.1, &vec![1; k]) >= OVER)
            }).collect();
            for i in large {
                cause[i] = Some(Cause::Large);
                self.slots.refused.insert(first + i);
            }
        }
        self.slots.types.clear();
        if !report {
            return;
        }
        for (i, c) in cause.iter().enumerate() {
            let id = first + i;
            let (module, span) = spans[i];
            self.current_module = module;
            let name = self.types[id].name.clone();
            match c {
                Some(Cause::Growing(held)) => self.err(span, format!("`{name}` holds `{held}`, whose type argument grows each time the copy is named again, so its values would have types without end"),
                    "pass the type parameters on unchanged, or hold the growing part in a type of its own"),
                Some(Cause::Itself) if modules => self.err(span, "type contains itself by value", "use an array for recursive storage"),
                Some(Cause::Itself) => self.err(span, format!("`{name}` contains itself, so it would be infinitely large"), format!("hold it in an array instead, like `items: [{name}]`")),
                Some(Cause::Large) => self.err(span, format!("a value of `{name}` is too large: {VALUE_TOO_LARGE}"), VALUE_TOO_LARGE_HELP),
                None => continue,
            }
            for v in &mut self.types[id].variants {
                v.fields.iter_mut().for_each(|f| f.1 = Ty::Error);
            }
        }
    }

    /// For each declared type from `first` on, of `n`, those of them it
    /// holds in place, through the type arguments of those it holds too:
    /// `X` in `type X(w: W[Y])` holds `Y` when `type W[T](t: T)` holds its
    /// `T` in place. Whether a type holds a type parameter is found once
    /// for each, a part of a field waiting until a type it is passed to is
    /// found to hold it, so each part is walked once. Refused types hold
    /// nothing.
    fn held_in_place(&self, first: usize, n: usize) -> Vec<Vec<usize>> {
        let local = |id: usize| id.checked_sub(first).filter(|&j| j < n && !self.slots.refused.contains(&id));
        let mut holds: Vec<Vec<bool>> = (first..first + n).map(|id| vec![false; self.type_generics.get(id).map_or(0, Vec::len)]).collect();
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut waiters: HashMap<(usize, usize), Vec<(usize, &Ty)>> = HashMap::new();
        let mut work: Vec<(usize, &Ty)> = Vec::new();
        for i in 0..n {
            if local(first + i).is_some() {
                work.extend(self.types[first + i].variants.iter().flat_map(|v| v.fields.iter().map(move |(_, f)| (i, f))));
            }
        }
        while let Some((i, t)) = work.pop() {
            let mut todo = vec![t];
            while let Some(t) = todo.pop() {
                match t {
                    Ty::Param(p) => {
                        if holds[i].get(p.index) == Some(&false) {
                            holds[i][p.index] = true;
                            work.extend(waiters.remove(&(i, p.index)).unwrap_or_default());
                        }
                    }
                    Ty::Opt(_) | Ty::Tuple(_) => todo.extend(parts(t)),
                    Ty::Record(r) | Ty::Sum(r) => {
                        if let Some(j) = local(r.id) {
                            edges[i].push(j);
                            for (a, arg) in r.args.iter().enumerate() {
                                match holds[j].get(a) {
                                    Some(true) => todo.push(arg),
                                    Some(false) => waiters.entry((j, a)).or_default().push((i, arg)),
                                    None => {}
                                }
                            }
                        } else if let Some((s, _)) = self.slots.forms_of(r.id) {
                            todo.extend(r.args.iter().enumerate().filter(|&(a, _)| uses(s, a)).map(|(_, arg)| arg));
                        }
                    }
                    _ => {}
                }
            }
        }
        edges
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
        let (group, _) = groups(&edges);
        let mut found = vec![None; n];
        for (i, from, to, t) in grows {
            if group[from] == group[to] && found[i].is_none() {
                found[i] = Some(t.name());
            }
        }
        found
    }
}
