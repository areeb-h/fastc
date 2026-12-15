//! Backward liveness over the tree `lower` builds: a use is the last when
//! no path from it reaches another use before the local is written again
//! or the function ends. Loops are iterated to a fixed point, bounded by
//! the budget.
use super::lower::{Arm, Node};
use super::Use;
use crate::hir::LocalId;

/// A set of locals.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Set(Vec<u64>);

impl Set {
    pub fn empty(n: usize) -> Self {
        Set(vec![0; n.div_ceil(64)])
    }
    fn contains(&self, id: LocalId) -> bool {
        self.0[id / 64] >> (id % 64) & 1 == 1
    }
    fn insert(&mut self, id: LocalId) {
        self.0[id / 64] |= 1 << (id % 64);
    }
    fn remove(&mut self, id: LocalId) {
        self.0[id / 64] &= !(1 << (id % 64));
    }
    fn union(&mut self, other: &Set) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a |= b;
        }
    }
}

pub(super) struct Live<'a> {
    pub uses: &'a mut [Use],
    pub locals: usize,
    pub iterations: usize,
    /// For each enclosing fallible block, the locals live after it: where
    /// an error raised inside goes.
    pub fails: Vec<Set>,
}

impl Live<'_> {
    /// The locals live before `n`, given those live after it, after a
    /// `break` and before the loop's next iteration.
    pub fn live(&mut self, n: &Node, after: &Set, brk: &Set, cont: &Set) -> Result<Set, String> {
        Ok(match n {
            Node::Use(u) => {
                let local = self.uses[*u].local;
                self.uses[*u].last = !after.contains(local);
                let mut s = after.clone();
                s.insert(local);
                s
            }
            Node::Def(id) => {
                let mut s = after.clone();
                s.remove(*id);
                s
            }
            Node::Seq(nodes) => {
                let mut s = after.clone();
                for node in nodes.iter().rev() {
                    s = self.live(node, &s, brk, cont)?;
                }
                s
            }
            Node::Branch(alts) => {
                let mut s = Set::empty(self.locals);
                for alt in alts {
                    s.union(&self.live(alt, after, brk, cont)?);
                }
                s
            }
            Node::Loop(body) => {
                // Live at the top of the loop: what the body needs, given
                // that its end and `continue` lead back here.
                let mut head = Set::empty(self.locals);
                for _ in 0..self.iterations {
                    let next = self.live(body, &head, after, &head)?;
                    if next == head {
                        return Ok(head);
                    }
                    head.union(&next);
                }
                return Err(format!("a loop needed more than {} passes", self.iterations));
            }
            Node::Repeat(body) => {
                let mut before = after.clone();
                for _ in 0..self.iterations {
                    let mut next = self.live(body, &before, brk, cont)?;
                    next.union(after);
                    if next == before {
                        return Ok(before);
                    }
                    before = next;
                }
                return Err(format!("a repeated lambda needed more than {} passes", self.iterations));
            }
            Node::Arms(arms) => self.arms(arms, after, brk, cont)?,
            Node::Break => brk.clone(),
            Node::Continue => cont.clone(),
            Node::Exit => Set::empty(self.locals),
            Node::Attempt(body) => {
                self.fails.push(after.clone());
                let s = self.live(body, after, brk, cont);
                self.fails.pop();
                s?
            }
            Node::Fail => self.fails.last().cloned().unwrap_or_else(|| Set::empty(self.locals)),
        })
    }

    /// Arms are tried in order: one whose pattern or guard fails goes on to
    /// the next, so what the later arms need is live through its guard.
    fn arms(&mut self, arms: &[Arm], after: &Set, brk: &Set, cont: &Set) -> Result<Set, String> {
        let mut rest = Set::empty(self.locals);
        for arm in arms.iter().rev() {
            let body = self.live(&arm.body, after, brk, cont)?;
            let mut pre_after = body;
            if arm.guarded {
                pre_after.union(&rest);
            }
            let mut here = self.live(&arm.pre, &pre_after, brk, cont)?;
            here.union(&rest);
            rest = here;
        }
        Ok(rest)
    }
}
