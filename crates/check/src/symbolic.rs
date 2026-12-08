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
