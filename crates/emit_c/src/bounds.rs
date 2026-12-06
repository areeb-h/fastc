//! Checks hoisted out of loops: bounds checks and copy-on-write.
//!
//! In `for i in a..b`, the index `xs[i]` is in bounds on every iteration if
//! `a >= 0` and `b <= xs.count()`, provided nothing in the loop changes the
//! length of `xs`. The same holds for an index that doesn't change during
//! the loop (an immutable int declared before it) once it is checked. Such
//! a loop is emitted twice, once without those checks, and one test before
//! it picks which copy runs: the program behaves exactly as with the checks.
//!
//! Only the innermost loop that qualifies is copied, so the C grows at
//! most twofold. A loop that calls functions isn't copied: next to a call a
//! bounds check costs little, and two copies of the call cost the C
//! compiler's inlining (measured: 30% slower on bench/errors).

use super::*;

/// An index the copy without checks can trust: `(array, index)` locals.
pub(crate) type Trusted = (LocalId, LocalId);

impl Gen<'_> {
    /// The indexes a `for` loop over `var` can trust once a guard passes,
    /// or nothing if the loop shouldn't be copied.
    pub(crate) fn trusted(&self, var: LocalId, body: &HBlock) -> Vec<Trusted> {
        let found = self.trusted_here(var, body);
        if found.is_empty() {
            return found;
        }
        // Leave it to an inner loop that qualifies.
        let mut inner = false;
        walk_block(body, &mut |n| {
            if let Node::Stmt(HStmt { kind: HStmtKind::ForRange { var: Some(v), body, .. }, .. }) = n {
                inner |= !self.trusted_here(*v, body).is_empty();
            }
        });
        if inner {
            Vec::new()
        } else {
            found
        }
    }

    fn trusted_here(&self, var: LocalId, body: &HBlock) -> Vec<Trusted> {
        let mut found: Vec<Trusted> = Vec::new();
        let mut changed: Vec<LocalId> = Vec::new();
        let mut calls = false;
        walk_block(body, &mut |n| match n {
            Node::Expr(HExpr { kind: HExprKind::Index { arr, index, from_end: false }, .. }) => {
                if let (HExprKind::Local(a), HExprKind::Local(x)) = (&arr.kind, &index.kind) {
                    // Locals are numbered in order of declaration, so ones
                    // below the loop variable exist before the loop starts.
                    let steady = *x == var || (*x < var && !self.local_mut[*x] && self.local_tys[*x] == Ty::Int);
                    if *a < var && steady && !found.contains(&(*a, *x)) {
                        found.push((*a, *x));
                    }
                }
            }
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Pop(p), .. }) if p.path.is_empty() => changed.push(p.local),
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => changed.push(*local),
            Node::Expr(HExpr { kind: HExprKind::Call(..), .. }) => calls = true,
            _ => {}
        });
        if calls {
            return Vec::new();
        }
        found.retain(|(a, _)| !changed.contains(a));
        found
    }

    /// The C test that makes every trusted index in bounds, for a loop
    /// from `ts` to `te`.
    pub(crate) fn guard(&self, trusted: &[Trusted], var: LocalId, ts: &str, te: &str, inclusive: bool) -> String {
        let mut conds = vec![format!("{ts} >= 0")];
        for &(a, x) in trusted {
            let len = format!("(int64_t){}->len", self.names[a]);
            if x == var {
                conds.push(format!("{te} {} {len}", if inclusive { "<" } else { "<=" }));
            } else {
                let xn = &self.names[x];
                conds.push(format!("{xn} >= 0 && {xn} < {len}"));
            }
        }
        conds.dedup();
        conds.join(" && ")
    }
}

impl Gen<'_> {
    /// Arrays a loop writes to that nothing in it can share: it only reads
    /// them by index, writes through them, and lends them to builtins. One
    /// copy-on-write check before the loop then covers every write in it.
    /// `head` is what the loop evaluates besides its body (a condition, a
    /// range, the array it walks).
    pub(crate) fn kept_unique(&self, head: &[&HExpr], body: &HBlock) -> Vec<LocalId> {
        let mut written: Vec<LocalId> = Vec::new();
        let mut uses: Vec<LocalId> = Vec::new();
        let mut lent: Vec<LocalId> = Vec::new();
        let mut visit = |n: Node| match n {
            Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => written.push(place.local),
            Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Pop(p), .. }) => written.push(p.local),
            // Assigning a whole new array may share it with another.
            Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) => uses.push(*local),
            Node::Expr(HExpr { kind: HExprKind::Local(x), .. }) => uses.push(*x),
            Node::Expr(HExpr { kind: HExprKind::Index { arr, .. }, .. }) => {
                if let HExprKind::Local(x) = arr.kind {
                    lent.push(x);
                }
            }
            Node::Expr(HExpr { kind: HExprKind::Builtin(_, args), .. }) => lent.extend(args.iter().filter_map(|a| match a.kind {
                HExprKind::Local(x) => Some(x),
                _ => None,
            })),
            _ => {}
        };
        for e in head {
            walk_expr(e, &mut visit);
        }
        walk_block(body, &mut visit);
        let count = |xs: &[LocalId], a: LocalId| xs.iter().filter(|&&x| x == a).count();
        let mut out: Vec<LocalId> = written
            .iter()
            .copied()
            .filter(|&a| matches!(self.local_tys[a], Ty::Array(_)) && !self.unique.contains(&a) && count(&uses, a) == count(&lent, a))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

pub(crate) enum Node<'a> {
    Stmt(&'a HStmt),
    Expr(&'a HExpr),
}

/// Calls `f` on every statement and expression inside `b`, outermost first.
pub(crate) fn walk_block<'a>(b: &'a HBlock, f: &mut dyn FnMut(Node<'a>)) {
    for s in &b.stmts {
        walk_stmt(s, f);
    }
}

fn walk_place<'a>(p: &'a Place, f: &mut dyn FnMut(Node<'a>)) {
    for step in &p.path {
        if let Step::Index { index, .. } = step {
            walk_expr(index, f);
        }
    }
}

fn walk_stmt<'a>(s: &'a HStmt, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Stmt(s));
    match &s.kind {
        HStmtKind::Let { value, .. } | HStmtKind::Assign { value, .. } | HStmtKind::Compound { value, .. } => walk_expr(value, f),
        HStmtKind::PlaceSet { place, value } | HStmtKind::PlaceCompound { place, value, .. } => {
            walk_place(place, f);
            walk_expr(value, f);
        }
        HStmtKind::Expr(e) | HStmtKind::Raise(e) | HStmtKind::Return(Some(e)) => walk_expr(e, f),
        HStmtKind::If { cond, then, els } => {
            walk_expr(cond, f);
            walk_block(then, f);
            if let Some(b) = els {
                walk_block(b, f);
            }
        }
        HStmtKind::While { cond, body } => {
            walk_expr(cond, f);
            walk_block(body, f);
        }
        HStmtKind::ForRange { start, end, body, .. } => {
            walk_expr(start, f);
            walk_expr(end, f);
            walk_block(body, f);
        }
        HStmtKind::ForArray { arr, body, .. } => {
            walk_expr(arr, f);
            walk_block(body, f);
        }
        HStmtKind::IfLet { value, then, els, .. } => {
            walk_expr(value, f);
            walk_block(then, f);
            if let Some(b) = els {
                walk_block(b, f);
            }
        }
        HStmtKind::Return(None) | HStmtKind::Break | HStmtKind::Continue => {}
    }
}

pub(crate) fn walk_expr<'a>(e: &'a HExpr, f: &mut dyn FnMut(Node<'a>)) {
    f(Node::Expr(e));
    let mut each = |xs: &mut dyn Iterator<Item = &'a HExpr>| xs.for_each(|x| walk_expr(x, f));
    match &e.kind {
        HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_) | HExprKind::Local(_) | HExprKind::None => {}
        HExprKind::Interp(pieces) => each(&mut pieces.iter().filter_map(|p| match p {
            HPiece::Hole(h, _) => Some(h),
            HPiece::Lit(_) => None,
        })),
        HExprKind::Array(xs) | HExprKind::Call(_, xs) | HExprKind::Builtin(_, xs) => each(&mut xs.iter()),
        HExprKind::IntNeg(x) | HExprKind::FloatNeg(x) | HExprKind::Not(x) | HExprKind::Some(x) | HExprKind::Try(x) | HExprKind::Field(x, _) => walk_expr(x, f),
        HExprKind::Arith(_, a, b) | HExprKind::Cmp(_, a, b) | HExprKind::And(a, b) | HExprKind::Or(a, b) => {
            walk_expr(a, f);
            walk_expr(b, f);
        }
        HExprKind::Index { arr, index, .. } => {
            walk_expr(arr, f);
            walk_expr(index, f);
        }
        HExprKind::IfElse(c, a, b) => {
            walk_expr(c, f);
            walk_expr(a, f);
            walk_expr(b, f);
        }
        HExprKind::Push(p, x) => {
            walk_place(p, f);
            walk_expr(x, f);
        }
        HExprKind::Pop(p) => walk_place(p, f),
        HExprKind::Record { spread, fields } => {
            if let Some(s) = spread {
                walk_expr(s, f);
            }
            fields.iter().for_each(|(_, x)| walk_expr(x, f));
        }
        HExprKind::Variant { fields, .. } => fields.iter().for_each(|(_, x)| walk_expr(x, f)),
        HExprKind::Match { scrut, arms } => {
            walk_expr(scrut, f);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    walk_expr(g, f);
                }
                match &arm.body {
                    HArmBody::Expr(x) => walk_expr(x, f),
                    HArmBody::Block(b) => walk_block(b, f),
                }
            }
        }
        HExprKind::Catch { value, handler, .. } => {
            walk_expr(value, f);
            match handler.as_ref() {
                HHandler::Value(x) => walk_expr(x, f),
                HHandler::Jump(s) => walk_stmt(s, f),
            }
        }
    }
}
