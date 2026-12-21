//! Working out the formulas of a strongly connected group of declarations
//! (types naming one another through arrays): their slots, each after
//! those it holds in place, then their deepest types' slots, settled
//! together.
//!
//! A deepest type's formula is the most of pieces, and a piece of one
//! declaration reaches each declaration naming it as the piece with the
//! naming type's arguments put in. So the pieces are passed along, one at
//! a time, the largest first, and a declaration keeps only those no other
//! of its pieces covers: in a cycle, the largest piece goes round once and
//! covers the smaller ones as they come, and nothing is passed again
//! unless it grew. Values only grow and stop just past the limit, and a
//! type argument growing round a cycle is refused before, so this ends.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::forms::*;
use super::{parts, Slots};
use crate::hir::{HType, Ty};

/// A declaration of the group named in another's fields, with the slots
/// of the arguments it is named with.
type Named = (usize, Vec<Option<Form>>);

impl Slots {
    /// The most slots of any type in `t`, behind arrays too, as a formula
    /// in the `k` type parameters around it, but for the deepest types of
    /// the declarations in `group`: those are listed, each with its
    /// arguments' slots, for `settle` to pass pieces along. A type
    /// parameter alone counts none, as its argument is measured where it
    /// is written.
    fn deepest(&self, t: &Ty, k: usize, group: &HashSet<usize>) -> (Form, Vec<Named>) {
        // Each type's slots and its deepest type's slots.
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<(Form, Form)> = Vec::new();
        let mut named = Vec::new();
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
                        let slots = subst(s, &args, k);
                        if group.contains(&r.id) {
                            named.push((r.id, args));
                            (slots.clone(), slots)
                        } else {
                            (slots, subst(d, &args, k))
                        }
                    }
                    None => (konst(1, k), konst(1, k)),
                },
                _ => (konst(1, k), konst(1, k)),
            };
            got.push((slots, most(&deep, &deep_kids, k)));
        }
        (got.pop().map_or_else(|| konst(0, k), |(_, d)| d), named)
    }

    /// Works out the formulas of the declarations `members`, a strongly
    /// connected group, each holding those `held` lists in place, `counts`
    /// giving each declaration's type parameters; and gives those too
    /// large, refused: one holding more than the limit in place counts as
    /// one slot for the others.
    pub(super) fn settle(&mut self, types: &[HType], counts: &[usize], members: &[usize], held: &HashMap<usize, Vec<usize>>) -> Vec<usize> {
        let mut large = Vec::new();
        let in_group: HashSet<usize> = members.iter().copied().collect();
        // Their slots, each after those it holds in place.
        let mut waiting: HashMap<usize, usize> = HashMap::new();
        let mut holders: HashMap<usize, Vec<usize>> = HashMap::new();
        for &id in members.iter().filter(|id| !self.refused.contains(id)) {
            let needs: HashSet<usize> = held.get(&id).into_iter().flatten().copied()
                .filter(|j| in_group.contains(j) && !self.refused.contains(j)).collect();
            waiting.insert(id, needs.len());
            needs.into_iter().for_each(|j| holders.entry(j).or_default().push(id));
        }
        let mut ready: Vec<usize> = members.iter().copied().filter(|i| waiting.get(i) == Some(&0)).collect();
        while let Some(id) = ready.pop() {
            let k = counts[id];
            let slots = self.declaration(types, id, k);
            let ones = vec![1; k];
            self.forms[id] = Some((slots.clone(), slots.clone()));
            if eval(&slots, &ones) >= OVER && (!slots.merged || self.exact_slots(types, id, ones) >= OVER) {
                large.push(id);
                self.refused.insert(id);
            }
            for h in holders.remove(&id).unwrap_or_default() {
                let w = waiting.get_mut(&h).expect("a holder waits");
                *w -= 1;
                if *w == 0 {
                    ready.push(h);
                }
            }
        }
        // Their deepest types: each one's own pieces, then those passed
        // from the declarations it names, the largest first.
        let live: Vec<usize> = members.iter().copied().filter(|id| self.forms_of(*id).is_some()).collect();
        let group: HashSet<usize> = live.iter().copied().collect();
        let mut into: HashMap<usize, Vec<Named>> = HashMap::new();
        let mut entries: Vec<(usize, Piece, bool)> = Vec::new();
        let mut heap: BinaryHeap<(u64, Reverse<usize>)> = BinaryHeap::new();
        let push = |entries: &mut Vec<(usize, Piece, bool)>, heap: &mut BinaryHeap<(u64, Reverse<usize>)>, id: usize, p: Piece, merged: bool| {
            let value = p.1.iter().fold(p.0, |a, b| a.saturating_add(*b)).min(OVER);
            heap.push((value, Reverse(entries.len())));
            entries.push((id, p, merged));
        };
        for &id in &live {
            let k = counts[id];
            // Its own slots and each field's deepest type, piece by piece.
            let mut own = vec![self.forms[id].as_ref().expect("live").0.clone()];
            for (_, f) in types[id].variants.iter().flat_map(|v| &v.fields) {
                // A type naming none of the group has its formula for good.
                let (d, named) = match self.deepest_of.get(&(f.clone(), k)) {
                    Some(d) => (d.clone(), Vec::new()),
                    None => {
                        let (d, named) = self.deepest(f, k, &group);
                        if named.is_empty() {
                            self.deepest_of.insert((f.clone(), k), d.clone());
                        }
                        (d, named)
                    }
                };
                own.push(d);
                for (b, args) in named {
                    into.entry(b).or_default().push((id, args));
                }
            }
            for f in own {
                for p in f.pieces {
                    push(&mut entries, &mut heap, id, p, f.merged);
                }
            }
        }
        let mut sets: HashMap<usize, (Vec<Piece>, bool)> = HashMap::new();
        if into.is_empty() {
            // Nothing passed along: each one's pieces are its own.
            for (id, p, merged) in entries.drain(..) {
                let set = sets.entry(id).or_insert_with(|| (Vec::new(), false));
                set.0.push(p);
                set.1 |= merged;
            }
            heap.clear();
        }
        while let Some((_, Reverse(at))) = heap.pop() {
            let (id, p, merged) = entries[at].clone();
            let k = counts[id];
            let set = sets.entry(id).or_insert_with(|| (Vec::new(), false));
            if set.0.iter().any(|q| covers(q, &p)) {
                continue;
            }
            set.0.retain(|q| !covers(&p, q));
            set.0.push(p.clone());
            set.1 |= merged;
            let (p, merged) = if set.0.len() > PIECES {
                let one = merge(&set.0, k);
                set.0 = vec![one.clone()];
                set.1 = true;
                (one, true)
            } else {
                (p, merged)
            };
            let piece = Form { pieces: vec![p], merged };
            for (from, args) in into.get(&id).into_iter().flatten() {
                let f = subst(&piece, args, counts[*from]);
                for q in f.pieces {
                    push(&mut entries, &mut heap, *from, q, f.merged);
                }
            }
        }
        for &id in &live {
            let (pieces, merged) = sets.remove(&id).unwrap_or_default();
            let deep = norm(pieces, counts[id], merged);
            if let Some(f) = self.forms[id].as_mut() {
                f.1 = deep;
            }
        }
        let over: Vec<usize> = live.iter().copied().filter(|&id| {
            let ones = vec![1; counts[id]];
            let d = self.forms[id].as_ref().expect("live").1.clone();
            eval(&d, &ones) >= OVER && (!d.merged || self.exact_deep(types, id, ones) >= OVER)
        }).collect();
        for id in over {
            large.push(id);
            self.refused.insert(id);
        }
        if !large.is_empty() {
            // Counted before these were refused, when they counted whole.
            self.exact.clear();
            self.exact_deep.clear();
        }
        large
    }
}
