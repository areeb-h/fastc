//! The slots of function values. A function value is compiled as a sum
//! type whose variants hold the values each lambda reads (`defunc`), in
//! place, so it holds as many slots as its largest lambda's captures, and
//! a record or tuple holding it holds those too. Once every type is a
//! copy, with no type parameters, each is counted exactly.

use super::forms::OVER;
use super::parts;
use crate::hir::{FnSite, HProgram, HType, Ty};
use crate::types::held_by_value;

/// The slots of a value of type `t` held in place, each declaration's in
/// `sizes`.
fn size_in(t: &Ty, sizes: &[u64]) -> u64 {
    let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
    let mut got: Vec<u64> = Vec::new();
    while let Some((t, left)) = todo.pop() {
        match (t, left) {
            (Ty::Opt(_) | Ty::Tuple(_), false) => {
                todo.push((t, true));
                todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
            }
            (Ty::Opt(_) | Ty::Tuple(_), true) => {
                let mine = got.split_off(got.len() - parts(t).len());
                got.push(mine.iter().fold(1u64, |a, b| a.saturating_add(*b)).min(OVER));
            }
            (Ty::Record(r) | Ty::Sum(r), _) => got.push(sizes.get(r.id).copied().unwrap_or(1)),
            _ => got.push(1),
        }
    }
    got.pop().unwrap_or(1)
}

/// Each type's slots: one, and its largest variant's fields, each after
/// those it holds in place, on a list. A type met again while it is
/// counted would hold itself, and counts as too large.
fn sizes(types: &[HType]) -> Vec<u64> {
    let n = types.len();
    let mut size = vec![OVER; n];
    let mut state = vec![0u8; n];
    for root in 0..n {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![root];
        while let Some(&id) = stack.last() {
            if types[id].template {
                size[id] = 1;
            } else {
                let next = types[id].variants.iter().flat_map(|v| &v.fields).flat_map(|(_, f)| held_by_value(f)).find(|&d| d < n && state[d] == 0);
                if let Some(d) = next {
                    state[d] = 1;
                    stack.push(d);
                    continue;
                }
                let most = types[id].variants.iter().map(|v| v.fields.iter().fold(0u64, |a, (_, f)| a.saturating_add(size_in(f, &size)))).max().unwrap_or(0);
                size[id] = most.saturating_add(1).min(OVER);
            }
            state[id] = 2;
            stack.pop();
        }
    }
    size
}

/// The lambdas of `prog`, whose function types became the sum types from
/// `first_type` on with a variant at each of `sites`, that capture too
/// much: each whose variant holds more than the limit in place, or else,
/// for each value too large for the function values it holds in place,
/// the lambda capturing most among them.
pub(crate) fn captured_too_much(prog: &HProgram, first_type: usize, sites: &[Vec<FnSite>]) -> Vec<FnSite> {
    let sizes = sizes(&prog.types);
    let variant = |id: usize, tag: usize| prog.types[id].variants[tag].fields.iter().fold(1u64, |a, (_, f)| a.saturating_add(size_in(f, &sizes))).min(OVER);
    let mut blamed: Vec<FnSite> = Vec::new();
    let blame = |blamed: &mut Vec<FnSite>, site: &FnSite| {
        if !blamed.iter().any(|b| b.span == site.span && b.module == site.module) {
            blamed.push(*site);
        }
    };
    for (k, ss) in sites.iter().enumerate() {
        for (tag, site) in ss.iter().enumerate() {
            if variant(first_type + k, tag) >= OVER {
                blame(&mut blamed, site);
            }
        }
    }
    if !blamed.is_empty() {
        return blamed;
    }
    let mut values: Vec<Ty> = Vec::new();
    for f in prog.fns.iter().filter(|f| !f.is_generic()) {
        values.push(f.ret.clone());
        values.extend(f.locals.iter().map(|l| l.ty.clone()));
        crate::visit::by_ref::walk_block(&f.body, &mut |n| {
            if let crate::visit::by_ref::Node::Expr(e) = n {
                values.push(e.ty.clone());
            }
        });
    }
    let large_types: Vec<Ty> = (0..prog.types.len()).filter(|&id| sizes[id] >= OVER && !prog.types[id].template)
        .map(|id| Ty::Record(crate::hir::TyRef { id, name: String::new(), c: String::new(), drop: false, args: Vec::new() })).collect();
    for t in large_types.iter().chain(values.iter().filter(|t| size_in(t, &sizes) >= OVER)) {
        // The function values it holds in place, and their largest lambda.
        let mut todo = held_by_value(t);
        let mut seen = std::collections::HashSet::new();
        let mut best: Option<(u64, &FnSite)> = None;
        while let Some(id) = todo.pop() {
            if id >= prog.types.len() || !seen.insert(id) {
                continue;
            }
            if let Some(ss) = id.checked_sub(first_type).and_then(|k| sites.get(k)) {
                for (tag, site) in ss.iter().enumerate() {
                    let v = variant(id, tag);
                    if best.is_none_or(|(b, _)| v > b) {
                        best = Some((v, site));
                    }
                }
            }
            todo.extend(prog.types[id].variants.iter().flat_map(|v| &v.fields).flat_map(|(_, f)| held_by_value(f)));
        }
        if let Some((_, site)) = best {
            blame(&mut blamed, site);
        }
    }
    blamed
}

/// The std.par calls, each listed with its work functions' sites and the
/// types of the values each captures, whose environment holds more than
/// the limit in place: the captures of all its work functions together,
/// each held whole. For each, the work function capturing most.
pub(crate) fn par_captured_too_much(prog: &HProgram, calls: &[Vec<(FnSite, Vec<Ty>)>]) -> Vec<FnSite> {
    if calls.is_empty() {
        return Vec::new();
    }
    let sizes = sizes(&prog.types);
    let mut blamed = Vec::new();
    for works in calls {
        let each: Vec<u64> = works.iter().map(|(_, caps)| caps.iter().fold(0u64, |a, t| a.saturating_add(size_in(t, &sizes)))).collect();
        if each.iter().fold(1u64, |a, b| a.saturating_add(*b)) < OVER {
            continue;
        }
        let most = (0..works.len()).fold(0, |m, i| if each[i] > each[m] { i } else { m });
        blamed.push(works[most].0);
    }
    blamed
}
