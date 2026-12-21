//! Formulas for the slots of a type, in the slots of its type arguments:
//! the most of a few sums `c + m1·a1 + m2·a2 + …`, each number stopping
//! just past the limit. A sum another is at least everywhere is dropped;
//! past `PIECES` the sums are merged into one taking each number's most,
//! which counts no fewer slots, as are the two sides of a sum of formulas
//! with too many pairs of pieces, and the formula is marked `merged`: a
//! merged formula that says too large is confirmed by counting exactly.

use crate::types::TYPE_PARTS_LIMIT;

/// Just past the limit: every number in a formula stops here.
pub(super) const OVER: u64 = TYPE_PARTS_LIMIT as u64 + 1;

/// The most sums a formula keeps before merging them.
pub(super) const PIECES: usize = 64;

/// `c + m1·a1 + m2·a2 + …`, in the slots of the type arguments.
pub(super) type Piece = (u64, Vec<u64>);

/// The most of its pieces, and whether a merge may make it count more
/// than there are.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Form {
    pub(super) pieces: Vec<Piece>,
    pub(super) merged: bool,
}

pub(super) fn konst(c: u64, k: usize) -> Form {
    Form { pieces: vec![(c.min(OVER), vec![0; k])], merged: false }
}

pub(super) fn param(i: usize, k: usize) -> Form {
    let mut m = vec![0; k];
    if i < k {
        m[i] = 1;
    }
    Form { pieces: vec![(0, m)], merged: false }
}

/// Whether `p` is at least `q` wherever they are evaluated.
pub(super) fn covers(p: &Piece, q: &Piece) -> bool {
    p.0 >= q.0 && p.1.iter().zip(&q.1).all(|(a, b)| a >= b)
}

fn total(p: &Piece) -> u64 {
    p.1.iter().fold(p.0, |a, b| a.saturating_add(*b))
}

/// Each number of the pieces' most.
pub(super) fn merge(ps: &[Piece], k: usize) -> Piece {
    let mut one = (0, vec![0; k]);
    for p in ps {
        one.0 = one.0.max(p.0);
        one.1.iter_mut().zip(&p.1).for_each(|(a, b)| *a = (*a).max(*b));
    }
    one
}

/// Clamps, drops the pieces another covers, merges past `PIECES`, and
/// sorts. Pieces are taken largest first, so only one taken before can
/// cover the next; once more than `PIECES` are kept the answer is their
/// merge, which is every piece's, as each piece dropped is covered by
/// one kept. So each piece is compared with at most `PIECES` others.
pub(super) fn norm(mut ps: Vec<Piece>, k: usize, merged: bool) -> Form {
    for p in &mut ps {
        p.0 = p.0.min(OVER);
        p.1.iter_mut().for_each(|m| *m = (*m).min(OVER));
    }
    if ps.iter().any(|p| p.0 >= OVER) {
        return Form { pieces: vec![(OVER, vec![0; k])], merged };
    }
    let mut by: Vec<(u64, Piece)> = ps.into_iter().map(|p| (total(&p), p)).collect();
    by.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut kept: Vec<Piece> = Vec::new();
    for (_, p) in &by {
        if !kept.iter().any(|q| covers(q, p)) {
            if kept.len() == PIECES {
                let all: Vec<Piece> = by.into_iter().map(|(_, p)| p).collect();
                return Form { pieces: vec![merge(&all, k)], merged: true };
            }
            kept.push(p.clone());
        }
    }
    kept.sort_unstable();
    Form { pieces: kept, merged }
}

pub(super) fn add(a: &Form, b: &Form, k: usize) -> Form {
    if a.pieces.len() * b.pieces.len() > 2 * PIECES {
        // Every pair would be too many to sort through: the sum of each
        // side's merged piece counts no fewer slots.
        let (p, q) = (merge(&a.pieces, k), merge(&b.pieces, k));
        let sum = (p.0.saturating_add(q.0), p.1.iter().zip(&q.1).map(|(x, y)| x.saturating_add(*y)).collect());
        return norm(vec![sum], k, true);
    }
    let mut ps = Vec::new();
    for p in &a.pieces {
        for q in &b.pieces {
            ps.push((p.0.saturating_add(q.0), p.1.iter().zip(&q.1).map(|(x, y)| x.saturating_add(*y)).collect()));
        }
    }
    norm(ps, k, a.merged || b.merged)
}

pub(super) fn most(a: &Form, b: &Form, k: usize) -> Form {
    // One side covering the other, as a constant often is, is the most.
    let within = |x: &Form, y: &Form| y.pieces.iter().all(|q| x.pieces.iter().any(|p| covers(p, q)));
    if within(a, b) {
        return Form { pieces: a.pieces.clone(), merged: a.merged || b.merged };
    }
    if within(b, a) {
        return Form { pieces: b.pieces.clone(), merged: a.merged || b.merged };
    }
    norm(a.pieces.iter().chain(&b.pieces).cloned().collect(), k, a.merged || b.merged)
}

/// `f`, a declaration's formula, for arguments of the slots `args` give;
/// an argument no piece multiplies may be missing.
pub(super) fn subst(f: &Form, args: &[Option<Form>], k: usize) -> Form {
    // Every piece's sum, gathered and put in order once.
    let mut all: Vec<Piece> = Vec::new();
    let mut merged = f.merged;
    for (c, m) in &f.pieces {
        let used: Vec<(usize, u64)> = m.iter().copied().enumerate().filter(|&(i, mi)| mi > 0 && matches!(args.get(i), Some(Some(_)))).collect();
        let arg = |i: usize| args[i].as_ref().expect("used");
        if used.iter().all(|&(i, _)| arg(i).pieces.len() == 1) {
            // Each argument one piece: the sum is one piece too.
            let mut one: Piece = (*c, vec![0; k]);
            for &(i, mi) in &used {
                let a = arg(i);
                merged |= a.merged;
                let (ac, am) = &a.pieces[0];
                one.0 = one.0.saturating_add(ac.saturating_mul(mi));
                one.1.iter_mut().zip(am).for_each(|(x, y)| *x = x.saturating_add(y.saturating_mul(mi)));
            }
            all.push(one);
        } else {
            let mut sum = konst(*c, k);
            for &(i, mi) in &used {
                let a = arg(i);
                let scaled: Vec<Piece> = a.pieces.iter().map(|(ac, am)| (ac.saturating_mul(mi), am.iter().map(|x| x.saturating_mul(mi)).collect())).collect();
                sum = add(&sum, &norm(scaled, k, a.merged), k);
            }
            merged |= sum.merged;
            all.extend(sum.pieces);
        }
    }
    if all.is_empty() {
        let mut out = konst(0, k);
        out.merged = merged;
        return out;
    }
    norm(all, k, merged)
}

/// The slots `f` gives for arguments of `xs` slots.
pub(super) fn eval(f: &Form, xs: &[u64]) -> u64 {
    f.pieces.iter().map(|(c, m)| {
        m.iter().zip(xs).fold(*c, |acc, (mi, x)| acc.saturating_add(mi.saturating_mul(*x)).min(OVER))
    }).max().unwrap_or(0)
}

/// Whether some piece of `f` multiplies argument `i`.
pub(super) fn uses(f: &Form, i: usize) -> bool {
    f.pieces.iter().any(|p| p.1.get(i).is_some_and(|&m| m > 0))
}
