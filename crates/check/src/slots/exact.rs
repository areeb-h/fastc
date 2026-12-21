//! Exact counts, for a merged formula (`forms`) that says too large: the
//! slots of one declaration for its arguments' slots, counted through the
//! declarations it holds, and the most slots of any type it reaches,
//! behind arrays too. Declarations whose formulas were never merged are
//! counted by them.
//!
//! Each count starts afresh, with its own budget (`BUDGET`) and its own
//! list of what it has counted, so its answer depends only on the type
//! counted: past the budget it is too large. Counts together stop at the
//! program's ceiling (`CEILING`); the program is then refused as a whole
//! (`take_stopped`), and nothing counted after is too large, nor kept.

use std::collections::{HashMap, HashSet};

use super::forms::{eval, uses, OVER};
use super::{parts, Slots};
use crate::hir::{HType, Ty};

/// The most steps one count may take.
pub(super) const BUDGET: usize = 1_000_000;

/// The most steps all counts of one program may take.
pub(super) const CEILING: usize = 32_000_000;

/// A declaration and the slots of its type arguments.
pub(super) type Key = (usize, Vec<u64>);

/// One count: what it has counted, and the steps it took.
#[derive(Default)]
struct Count {
    slots: HashMap<Key, u64>,
    spent: usize,
}

/// Why counting stopped: a merged declaration to count first, the
/// count's budget spent, or the program's ceiling reached.
enum Need {
    Count(Key),
    Spent,
    Stopped,
}

/// Takes one step from the count's budget, then from the program's
/// (`spent`, `stopped`).
fn step(spent: &mut usize, stopped: &mut bool, cx: &mut Count) -> Result<(), Need> {
    if cx.spent >= BUDGET {
        return Err(Need::Spent);
    }
    if *stopped || *spent >= CEILING {
        *stopped = true;
        return Err(Need::Stopped);
    }
    cx.spent += 1;
    *spent += 1;
    Ok(())
}

impl Slots {
    fn spend(&mut self, cx: &mut Count) -> Result<(), Need> {
        step(&mut self.spent, &mut self.stopped, cx)
    }

    /// Whether counting reached the program's ceiling, true once: the
    /// checker then refuses the program (`refuse_stopped`).
    pub(crate) fn take_stopped(&mut self) -> bool {
        if self.stopped && !self.told {
            self.told = true;
            return true;
        }
        false
    }

    /// The slots of a value of type `t` held in place, its type parameters
    /// standing for values of `env` slots.
    fn exact_in_place(&mut self, cx: &mut Count, t: &Ty, env: &[u64]) -> Result<u64, Need> {
        let Slots { forms, refused, spent, stopped, .. } = self;
        let slots_of = |id: usize| if refused.contains(&id) { None } else { forms.get(id).and_then(Option::as_ref).map(|f| &f.0) };
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<u64> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            step(spent, stopped, cx)?;
            let user = match t {
                Ty::Record(r) | Ty::Sum(r) => Some(r),
                _ => None,
            };
            let slots = user.and_then(|r| slots_of(r.id));
            if !left {
                match t {
                    Ty::Param(p) => got.push(env.get(p.index).copied().unwrap_or(1)),
                    Ty::Opt(_) | Ty::Tuple(_) => {
                        todo.push((t, true));
                        todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                    }
                    Ty::Record(r) | Ty::Sum(r) => {
                        todo.push((t, true));
                        if let Some(s) = &slots {
                            todo.extend(r.args.iter().enumerate().rev().filter(|&(i, _)| uses(s, i)).map(|(_, a)| (a, false)));
                        }
                    }
                    _ => got.push(1),
                }
                continue;
            }
            let v = match (user, slots) {
                (Some(r), Some(s)) => {
                    let mut args = vec![1; r.args.len()];
                    for i in (0..r.args.len()).rev() {
                        if uses(s, i) {
                            args[i] = got.pop().unwrap_or(1);
                        }
                    }
                    if !s.merged {
                        eval(s, &args)
                    } else {
                        match cx.slots.get(&(r.id, args.clone())) {
                            Some(&v) => v,
                            None => return Err(Need::Count((r.id, args))),
                        }
                    }
                }
                (Some(_), None) => 1,
                _ => {
                    let mine = got.split_off(got.len() - parts(t).len());
                    mine.iter().fold(1u64, |a, b| a.saturating_add(*b)).min(OVER)
                }
            };
            got.push(v);
        }
        Ok(got.pop().unwrap_or(1))
    }

    /// The slots of declaration `id` with arguments of `args` slots, in
    /// count `cx`: by its formula, or counted, those it holds first, on a
    /// list.
    fn count_slots(&mut self, cx: &mut Count, types: &[HType], id: usize, args: Vec<u64>) -> Result<u64, Need> {
        let Some(s) = self.forms_of(id).map(|f| f.0.clone()) else { return Ok(1) };
        if !s.merged {
            return Ok(eval(&s, &args));
        }
        let want = (id, args);
        let mut stack = vec![want.clone()];
        let mut on: HashSet<Key> = HashSet::from([want.clone()]);
        while let Some(key) = stack.last().cloned() {
            if cx.slots.contains_key(&key) {
                stack.pop();
                on.remove(&key);
                continue;
            }
            let mut most = 0u64;
            let mut need = None;
            'variants: for v in &types[key.0].variants {
                let mut n = 0u64;
                for (_, f) in &v.fields {
                    match self.exact_in_place(cx, f, &key.1) {
                        Ok(x) => n = n.saturating_add(x),
                        Err(e) => {
                            need = Some(e);
                            break 'variants;
                        }
                    }
                }
                most = most.max(n);
            }
            match need {
                None => {
                    cx.slots.insert(key.clone(), most.saturating_add(1).min(OVER));
                    stack.pop();
                    on.remove(&key);
                }
                Some(Need::Count(k)) => {
                    // Nothing holds itself in place; this would be refused.
                    if !on.insert(k.clone()) {
                        return Err(Need::Spent);
                    }
                    stack.push(k);
                }
                Some(e) => return Err(e),
            }
        }
        Ok(cx.slots.get(&want).copied().unwrap_or(OVER))
    }

    /// A count's answer: too large past its budget, none once the program
    /// is stopped.
    fn answer(r: Result<u64, Need>) -> u64 {
        match r {
            Ok(v) => v,
            Err(Need::Stopped) => 0,
            Err(_) => OVER,
        }
    }

    /// The slots of declaration `id` with arguments of `args` slots: by
    /// its formula, or by a count of its own.
    pub(super) fn exact_slots(&mut self, types: &[HType], id: usize, args: Vec<u64>) -> u64 {
        let Some(s) = self.forms_of(id).map(|f| f.0.clone()) else { return 1 };
        if !s.merged {
            return eval(&s, &args);
        }
        if let Some(&v) = self.exact.get(&(id, args.clone())) {
            return v;
        }
        let r = self.count_slots(&mut Count::default(), types, id, args.clone());
        let stopped = matches!(r, Err(Need::Stopped));
        let v = Self::answer(r);
        if !stopped {
            self.exact.insert((id, args), v);
        }
        v
    }

    /// The most slots of declaration `id` with arguments of `args` slots,
    /// or of any type it reaches, behind arrays too: by its formula, or by
    /// a count of its own visiting each declaration and arguments it
    /// reaches once.
    pub(super) fn exact_deep(&mut self, types: &[HType], id: usize, args: Vec<u64>) -> u64 {
        let Some(d) = self.forms_of(id).map(|f| f.1.clone()) else { return 1 };
        if !d.merged {
            return eval(&d, &args);
        }
        if let Some(&v) = self.exact_deep.get(&(id, args.clone())) {
            return v;
        }
        let r = self.count_deep(&mut Count::default(), types, id, args.clone());
        let stopped = matches!(r, Err(Need::Stopped));
        let v = Self::answer(r);
        if !stopped {
            self.exact_deep.insert((id, args), v);
        }
        v
    }

    fn count_deep(&mut self, cx: &mut Count, types: &[HType], id: usize, args: Vec<u64>) -> Result<u64, Need> {
        let want = (id, args);
        let mut seen: HashSet<Key> = HashSet::from([want.clone()]);
        let mut queue = vec![want];
        let mut best = 0u64;
        while let Some((e, vals)) = queue.pop() {
            best = best.max(self.count_slots(cx, types, e, vals.clone())?);
            for (_, f) in types[e].variants.iter().flat_map(|v| &v.fields) {
                let mut todo: Vec<(&Ty, bool)> = vec![(f, false)];
                let mut got: Vec<u64> = Vec::new();
                while let Some((t, left)) = todo.pop() {
                    self.spend(cx)?;
                    if best >= OVER {
                        return Ok(OVER);
                    }
                    if !left {
                        if let Ty::Param(p) = t {
                            got.push(vals.get(p.index).copied().unwrap_or(1));
                        } else {
                            todo.push((t, true));
                            todo.extend(parts(t).into_iter().rev().map(|p| (p, false)));
                        }
                        continue;
                    }
                    let mine = got.split_off(got.len() - parts(t).len());
                    let v = match t {
                        Ty::Opt(_) | Ty::Tuple(_) => mine.iter().fold(1u64, |a, b| a.saturating_add(*b)).min(OVER),
                        Ty::Record(r) | Ty::Sum(r) => {
                            let v = self.count_slots(cx, types, r.id, mine.clone())?;
                            match self.forms_of(r.id).map(|f| f.1.clone()) {
                                Some(d) if !d.merged => best = best.max(eval(&d, &mine)),
                                Some(_) if seen.insert((r.id, mine.clone())) => queue.push((r.id, mine)),
                                _ => {}
                            }
                            v
                        }
                        _ => 1,
                    };
                    best = best.max(v);
                    got.push(v);
                }
            }
        }
        Ok(best.min(OVER))
    }
}
