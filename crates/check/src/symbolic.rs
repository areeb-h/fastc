//! Typed recognition of pure unordered pair-distance reductions.
//! Recognition is structural only; bounds, lifetime and arithmetic proofs
//! are separate obligations before any backend may transform the loop.
use crate::hir::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairDistance {
    pub array: LocalId,
    pub total: LocalId,
    pub end: LocalId,
}

fn local(e: &HExpr) -> Option<LocalId> {
    if let HExprKind::Local(id) = e.kind { Some(id) } else { None }
}

fn indexed(e: &HExpr, i: LocalId) -> Option<LocalId> {
    let HExprKind::Index { arr, index, from_end: false } = &e.kind else { return None };
    if e.ty != Ty::Int || local(index)? != i || !matches!(&arr.ty, Ty::Array(t) if **t == Ty::Int) {
        return None;
    }
    local(arr)
}

/// Initial whitelist: zero-based exclusive outer range, inner i+1..end,
/// exactly one total += abs(a[i]-a[j]) statement. End must be immutable.
/// This returns a candidate, not permission to eliminate checked execution.
pub fn pair_distance(s: &HStmt, mutable: &[bool]) -> Option<PairDistance> {
    let HStmtKind::ForRange { var: Some(i), start, end, inclusive: false, body } = &s.kind else { return None };
    if !matches!(start.kind, HExprKind::Int(0)) { return None; }
    let end = local(end)?;
    let [inner] = body.stmts.as_slice() else { return None };
    let HStmtKind::ForRange { var: Some(j), start, end: stop, inclusive: false, body } = &inner.kind else { return None };
    if local(stop)? != end { return None; }
    let HExprKind::Arith(Arith::IntAdd, a, b) = &start.kind else { return None };
    if local(a)? != *i || !matches!(b.kind, HExprKind::Int(1)) { return None; }
    let [add] = body.stmts.as_slice() else { return None };
    let HStmtKind::Compound { local: total, op: Arith::IntAdd, value } = &add.kind else { return None };
    let HExprKind::Builtin(Builtin::IntAbs, args) = &value.kind else { return None };
    let [arg] = args.as_slice() else { return None };
    let HExprKind::Arith(Arith::IntSub, a, b) = &arg.kind else { return None };
    let array = indexed(a, *i)?;
    if indexed(b, *j)? != array || array >= *i || *total >= *i || end >= *i
        || *total == end || *mutable.get(end)? || !*mutable.get(*total)?
        || *mutable.get(*i)? || *mutable.get(*j)? {
        return None;
    }
    Some(PairDistance { array, total: *total, end })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recognizes(body: &str) -> bool {
        let src = format!("fn main() {{\n    n = 10\n    mut a: [int] = [1, 2]\n    mut total = 0\n{body}\n    print(total)\n}}\n");
        let (ast, errors) = fastc_syntax::parse(&src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("symbolic.fc", src);
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        let mutable: Vec<_> = f.locals.iter().map(|l| l.mutable).collect();
        f.body.stmts.iter().any(|s| pair_distance(s, &mutable).is_some())
    }

    #[test]
    fn pair_shape() {
        let base = "    for i in 0..n {\n        for j in i + 1..n {\n            total += (a[i] - a[j]).abs()\n        }\n    }";
        assert!(recognizes(base));
        assert!(!recognizes(&base.replace("i + 1..n", "i..n")));
        assert!(!recognizes(&base.replace("0..n", "0..=n")));
        assert!(!recognizes(&base.replace(".abs()", "")));
        assert!(!recognizes(&base.replace("total +=", "total -=")));
        assert!(!recognizes(&base.replace("        }", "            a.push(1)\n        }")));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeriodicDot {
    pub end: LocalId,
    pub total: LocalId,
    pub initial: i64,
    pub p: i64,
    pub q: i64,
}

fn empty_array(s: &HStmt) -> Option<LocalId> {
    let HStmtKind::Let { local, value } = &s.kind else { return None };
    if matches!(&value.ty, Ty::Array(t) if **t == Ty::Int)
        && matches!(&value.kind, HExprKind::Array(xs) if xs.is_empty()) {
        Some(*local)
    } else { None }
}

fn zero_range(s: &HStmt) -> Option<(LocalId, LocalId, &HBlock)> {
    let HStmtKind::ForRange { var: Some(i), start, end, inclusive: false, body } = &s.kind else { return None };
    matches!(start.kind, HExprKind::Int(0)).then_some((*i, local(end)?, body))
}

fn remainder_push(s: &HStmt, i: LocalId, array: LocalId) -> Option<i64> {
    let HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) = &s.kind else { return None };
    if p.local != array || !p.path.is_empty() { return None; }
    let HExprKind::Arith(Arith::IntMod, a, b) = &x.kind else { return None };
    if local(a)? != i { return None; }
    let HExprKind::Int(k) = b.kind else { return None };
    (1..=65536).contains(&k).then_some(k)
}

/// Match a top-level five-statement region. Reject all other uses of its
/// arrays, including mutation targets which are not Local expression nodes.
pub fn periodic_dot(f: &HFn, at: usize) -> Option<PeriodicDot> {
    use crate::visit::by_ref::{walk_stmt, Node};
    let [sa, sb, producer, init, consumer] = f.body.stmts.get(at..at.checked_add(5)?)? else { return None };
    let (a, b) = (empty_array(sa)?, empty_array(sb)?);
    let (i, end, prod) = zero_range(producer)?;
    let (j, stop, cons) = zero_range(consumer)?;
    if a == b || stop != end || end >= a || end >= b || f.locals.get(end)?.mutable
        || f.locals.get(i)?.mutable || f.locals.get(j)?.mutable { return None; }
    let [pa, pb] = prod.stmts.as_slice() else { return None };
    let (p, q) = (remainder_push(pa, i, a)?, remainder_push(pb, i, b)?);
    let HStmtKind::Let { local: total, value } = &init.kind else { return None };
    let initial = match &value.kind {
        HExprKind::Int(x) => *x,
        HExprKind::IntNeg(x) => match x.kind { HExprKind::Int(v) => v.checked_neg()?, _ => return None },
        _ => return None,
    };
    if value.ty != Ty::Int || !f.locals.get(*total)?.mutable { return None; }
    let [add] = cons.stmts.as_slice() else { return None };
    let HStmtKind::Compound { local: target, op: Arith::IntAdd, value } = &add.kind else { return None };
    if target != total { return None; }
    let HExprKind::Arith(Arith::IntMul, x, y) = &value.kind else { return None };
    if indexed(x, j)? != a || indexed(y, j)? != b { return None; }
    let mut escaped = false;
    let is_array = |id| id == a || id == b;
    for (pos, stmt) in f.body.stmts.iter().enumerate() {
        if (at..at+5).contains(&pos) { continue; }
        walk_stmt(stmt, &mut |node| {
            escaped |= match node {
                Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) => is_array(*id),
                Node::Expr(HExpr { kind: HExprKind::Push(p, _) | HExprKind::Pop(p) | HExprKind::Remove(p, _), .. }) => is_array(p.local),
                Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => is_array(*local),
                Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => is_array(place.local),
                _ => false,
            };
        });
    }
    if escaped { return None; }
    Some(PeriodicDot { end, total: *total, initial, p, q })
}

#[cfg(test)]
mod periodic_tests {
    use super::*;

    fn recognizes(src: &str) -> bool {
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("periodic.fc", src.to_owned());
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        (0..f.body.stmts.len()).any(|at| periodic_dot(f, at).is_some())
    }

    #[test]
    fn periodic_region_eligibility() {
        let base = "fn main() {\n    n = 20\n    mut a: [int] = []\n    mut b: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n        b.push(i % 5)\n    }\n    mut total = 0\n    for j in 0..n {\n        total += a[j] * b[j]\n    }\n    print(total)\n}\n";
        assert!(recognizes(base));
        assert!(!recognizes(&base.replace("print(total)", "print(total, a[0])")));
        assert!(!recognizes(&base.replace("print(total)", "a.push(1)\n    print(total)")));
        assert!(!recognizes(&base.replace("print(total)", "a[0] = 1\n    print(total)")));
        assert!(!recognizes(&base.replace("n = 20", "mut n = 20")));
        assert!(!recognizes(&base.replace("for j in 0..n", "for j in 1..n")));
        assert!(!recognizes(&base.replace("a[j] * b[j]", "a[j] + b[j]")));
        assert!(!recognizes(&base.replace("a.push(i % 3)", "a.push(i % 3)\n        a.push(i % 3)")));
    }
}
