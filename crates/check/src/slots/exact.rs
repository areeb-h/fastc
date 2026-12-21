//! Exact counts, for a merged formula (`forms`) that says too large: the
//! slots of one declaration for its arguments' slots, counted through the
//! declarations it holds, and the most slots of any type it reaches,
//! behind arrays too. Declarations whose formulas were never merged are
//! counted by them. All of it shares one budget (`BUDGET`), past which
//! the answer is too large.

use std::collections::HashSet;

use super::forms::{eval, uses, OVER};
use super::{parts, Slots};
use crate::hir::{HType, Ty};

/// The most steps exact counting may take in one program.
pub(super) const BUDGET: usize = 1_000_000;

/// A declaration and the slots of its type arguments.
pub(super) type Key = (usize, Vec<u64>);

/// Why counting a type stopped: a merged declaration to count first, or
/// the budget spent.
enum Need {
    Count(Key),
    Spent,
}

impl Slots {
    /// Takes one step from the budget; false once it is spent.
    fn spend(&mut self) -> bool {
        if self.spent >= BUDGET {
            return false;
        }
        self.spent += 1;
        true
    }

    /// The slots of a value of type `t` held in place, its type parameters
    /// standing for values of `env` slots.
    fn exact_in_place(&mut self, t: &Ty, env: &[u64]) -> Result<u64, Need> {
        let mut todo: Vec<(&Ty, bool)> = vec![(t, false)];
        let mut got: Vec<u64> = Vec::new();
        while let Some((t, left)) = todo.pop() {
            if !self.spend() {
                return Err(Need::Spent);
            }
            let user = match t {
                Ty::Record(r) | Ty::Sum(r) => Some(r),
                _ => None,
            };
            let slots = user.and_then(|r| self.forms_of(r.id)).map(|f| f.0.clone());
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
                        if uses(&s, i) {
                            args[i] = got.pop().unwrap_or(1);
                        }
                    }
                    if !s.merged {
                        eval(&s, &args)
                    } else {
                        match self.exact.get(&(r.id, args.clone())) {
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

    /// The slots of declaration `id` with arguments of `args` slots: by
    /// its formula, or counted, those it holds first, on a list.
    pub(super) fn exact_slots(&mut self, types: &[HType], id: usize, args: Vec<u64>) -> u64 {
        let Some(s) = self.forms_of(id).map(|f| f.0.clone()) else { return 1 };
        if !s.merged {
            return eval(&s, &args);
        }
        let want = (id, args);
        let mut stack = vec![want.clone()];
        let mut on: HashSet<Key> = HashSet::from([want.clone()]);
        while let Some(key) = stack.last().cloned() {
            if self.exact.contains_key(&key) {
                stack.pop();
                on.remove(&key);
                continue;
            }
            let mut most = 0u64;
            let mut need = None;
            'variants: for v in &types[key.0].variants {
                let mut n = 0u64;
                for (_, f) in &v.fields {
                    match self.exact_in_place(f, &key.1) {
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
                    self.exact.insert(key.clone(), most.saturating_add(1).min(OVER));
                    stack.pop();
                    on.remove(&key);
                }
                Some(Need::Spent) => return OVER,
                Some(Need::Count(k)) => {
                    // Nothing holds itself in place; this would be refused.
                    if !on.insert(k.clone()) {
                        return OVER;
                    }
                    stack.push(k);
                }
            }
        }
        self.exact.get(&want).copied().unwrap_or(OVER)
    }

    /// The most slots of declaration `id` with arguments of `args` slots,
    /// or of any type it reaches, behind arrays too: by its formula, or by
    /// visiting each declaration and arguments it reaches once.
    pub(super) fn exact_deep(&mut self, types: &[HType], id: usize, args: Vec<u64>) -> u64 {
        let Some(d) = self.forms_of(id).map(|f| f.1.clone()) else { return 1 };
        if !d.merged {
            return eval(&d, &args);
        }
        if let Some(&v) = self.exact_deep.get(&(id, args.clone())) {
            return v;
        }
        let want = (id, args);
        let mut seen: HashSet<Key> = HashSet::from([want.clone()]);
        let mut queue = vec![want.clone()];
        let mut best = 0u64;
        while let Some((e, vals)) = queue.pop() {
            best = best.max(self.exact_slots(types, e, vals.clone()));
            for (_, f) in types[e].variants.iter().flat_map(|v| &v.fields) {
                let mut todo: Vec<(&Ty, bool)> = vec![(f, false)];
                let mut got: Vec<u64> = Vec::new();
                while let Some((t, left)) = todo.pop() {
                    if !self.spend() || best >= OVER {
                        self.exact_deep.insert(want, OVER);
                        return OVER;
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
                            let v = self.exact_slots(types, r.id, mine.clone());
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
        let best = best.min(OVER);
        self.exact_deep.insert(want, best);
        best
    }
}
