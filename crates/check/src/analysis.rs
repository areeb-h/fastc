//! Backend-independent conservative integer range analysis.
use crate::hir::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub fn wide(lo: i128, hi: i128) -> Option<Self> {
        Some(Self { lo: i64::try_from(lo).ok()?, hi: i64::try_from(hi).ok()? })
    }

    pub fn arithmetic(self, op: Arith, rhs: Self) -> Option<Self> {
        let (a, b, c, d) = (i128::from(self.lo), i128::from(self.hi), i128::from(rhs.lo), i128::from(rhs.hi));
        match op {
            Arith::IntAdd => Self::wide(a + c, b + d),
            Arith::IntSub => Self::wide(a - d, b - c),
            Arith::IntMul => {
                let products = [a * c, a * d, b * c, b * d];
                Self::wide(*products.iter().min()?, *products.iter().max()?)
            }
            Arith::IntMod if rhs.lo == rhs.hi && rhs.lo > 0 => Self::wide(0, d - 1),
            _ => None,
        }
    }
}


/// Whole-function invariant for local integer arrays initialized by a
/// literal and subsequently only appended to or popped. No flow-sensitive
/// facts are used: every possible inserted value must satisfy the bound.
pub fn collection_invariants(f: &HFn, local_mut: &[bool]) -> std::collections::HashMap<LocalId, Interval> {
    collection_invariants_with_pipelines(f, local_mut, false)
}

fn collection_invariants_with_pipelines(f: &HFn, local_mut: &[bool], pipelines: bool) -> std::collections::HashMap<LocalId, Interval> {
    use crate::visit::by_ref::{walk_block, Node};

    fn inserted(e: &HExpr, extended: bool) -> Option<Interval> {
        if e.ty != Ty::Int {
            return None;
        }
        match &e.kind {
            HExprKind::Int(v) => Some(Interval { lo: *v, hi: *v }),
            HExprKind::Arith(Arith::IntMod, _, b) => match b.kind {
                HExprKind::Int(k) if k > 0 => Some(Interval { lo: 0, hi: k - 1 }),
                _ => None,
            },
            HExprKind::Arith(op @ (Arith::IntAdd | Arith::IntSub | Arith::IntMul), a, b) if extended =>
                inserted(a, extended)?.arithmetic(*op, inserted(b, extended)?),
            _ => None,
        }
    }

    let mut candidates = std::collections::HashMap::<LocalId, Interval>::new();
    for s in &f.body.stmts {
        if let HStmtKind::Let { local, value } = &s.kind {
            if local_mut[*local] && matches!(&value.ty, Ty::Array(t) if **t == Ty::Int) {
                if let HExprKind::Array(items) = &value.kind {
                    // An empty array satisfies [0, 0] vacuously.
                    let mut b = Interval { lo: 0, hi: 0 };
                    if items.iter().all(|x| {
                        if let Some(v) = inserted(x, pipelines) {
                            b.lo = b.lo.min(v.lo);
                            b.hi = b.hi.max(v.hi);
                            true
                        } else {
                            false
                        }
                    }) {
                        candidates.insert(*local, b);
                    }
                }
            }
        }
    }
    walk_block(&f.body, &mut |n| match n {
        Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => {
            candidates.remove(local);
        }
        Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => {
            candidates.remove(&place.local);
        }
        Node::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) => {
            if let Some(v) = inserted(x, pipelines).filter(|_| p.path.is_empty()) {
                if let Some(b) = candidates.get_mut(&p.local) {
                    b.lo = b.lo.min(v.lo);
                    b.hi = b.hi.max(v.hi);
                }
            } else {
                candidates.remove(&p.local);
            }
        }
        Node::Expr(HExpr { kind: HExprKind::Remove(p, _) | HExprKind::Append(p, _), .. }) => {
            candidates.remove(&p.local);
        }
        // Until interprocedural and inline binding effects are modeled,
        // decline this proof for functions containing these constructs.
        Node::Expr(HExpr { kind: HExprKind::Inline { .. } | HExprKind::Call(..) | HExprKind::ExternCall(..) | HExprKind::CallParam(..) , .. }) => {
            candidates.clear();
        }
        Node::Expr(HExpr { kind: HExprKind::Each { .. }, .. }) if !pipelines => candidates.clear(),
        _ => {}
    });
    candidates
}


/// Physical storage only: loads must widen to the logical signed i64 type.
/// This does not authorize narrowing arithmetic or changing an array ABI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntStorage {
    U8, I8, U16, I16, U32, I32, I64,
}

impl Interval {
    /// Smallest byte-addressable representation containing the entire range.
    /// Prefer unsigned storage for nonnegative values at equal width.
    pub fn storage(self) -> IntStorage {
        use IntStorage::*;
        if self.lo > self.hi { return I64; }
        if self.lo >= 0 && self.hi <= i64::from(u8::MAX) { U8 }
        else if self.lo >= i64::from(i8::MIN) && self.hi <= i64::from(i8::MAX) { I8 }
        else if self.lo >= 0 && self.hi <= i64::from(u16::MAX) { U16 }
        else if self.lo >= i64::from(i16::MIN) && self.hi <= i64::from(i16::MAX) { I16 }
        else if self.lo >= 0 && self.hi <= i64::from(u32::MAX) { U32 }
        else if self.lo >= i64::from(i32::MIN) && self.hi <= i64::from(i32::MAX) { I32 }
        else { I64 }
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    #[test]
    fn storage_boundaries() {
        use IntStorage::*;
        for (lo, hi, want) in [
            (0, 255, U8), (-128, 127, I8), (0, 256, U16),
            (-129, 127, I16), (0, 65535, U16), (0, 65536, U32),
            (-32768, 32767, I16), (-32769, 32767, I32),
            (0, 4294967295, U32), (0, 4294967296, I64),
            (-2147483648, 2147483647, I32),
            (-2147483649, 2147483647, I64),
            (i64::MIN, i64::MAX, I64), (1, 0, I64),
        ] {
            assert_eq!(Interval { lo, hi }.storage(), want);
        }
    }
}

/// Initial layout-specialization eligibility: only direct indexed reads and
/// direct pushes are supported. Any other value use rejects the candidate.
/// This is a whitelist, not a general escape analysis.
pub fn narrow_local_arrays(f: &HFn, local_mut: &[bool]) -> std::collections::HashMap<LocalId, IntStorage> {
    narrow_local_arrays_with_pipelines(f, local_mut, false)
}

pub fn narrow_local_arrays_with_pipelines(f: &HFn, local_mut: &[bool], pipelines: bool) -> std::collections::HashMap<LocalId, IntStorage> {
    use crate::visit::by_ref::{walk_block, Node};
    let mut candidates = collection_invariants_with_pipelines(f, local_mut, pipelines);
    let mut uses = std::collections::HashMap::<LocalId, usize>::new();
    let mut indexed = std::collections::HashMap::<LocalId, usize>::new();
    walk_block(&f.body, &mut |node| match node {
        Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) => {
            *uses.entry(*id).or_default() += 1;
        }
        Node::Expr(HExpr { kind: HExprKind::Index { arr, .. }, .. }) => {
            if let HExprKind::Local(id) = arr.kind {
                *indexed.entry(id).or_default() += 1;
            }
        }
        Node::Expr(HExpr { kind: HExprKind::Each { op: Each::Reduce, arr, init: Some(init), lambda }, ty: Ty::Int, .. }) if pipelines => {
            if let Some(plan) = crate::semantic::pipeline_reduce(arr, init, lambda) {
                if let HExprKind::Local(id) = plan.source.kind {
                    *indexed.entry(id).or_default() += 1;
                }
            }
        }
        Node::Expr(HExpr { kind: HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _), .. }) => {
            candidates.remove(&p.local);
        }
        // Closures may capture locals; decline until captures are modeled.
        Node::Expr(HExpr { kind: HExprKind::Lambda(_), .. }) => candidates.clear(),
        _ => {}
    });
    candidates.into_iter().filter_map(|(id, bound)| {
        let storage = bound.storage();
        (uses.get(&id) == indexed.get(&id) && storage != IntStorage::I64)
            .then_some((id, storage))
    }).collect()
}

#[cfg(test)]
mod eligibility_tests {
    use super::*;

    fn layouts(body: &str) -> Vec<IntStorage> {
        layouts_with_pipelines(body, false)
    }

    fn layouts_with_pipelines(body: &str, enabled: bool) -> Vec<IntStorage> {
        let src = format!("fn main() {{\n    mut a: [int] = []\n{body}\n}}\n");
        let (ast, errors) = fastc_syntax::parse(&src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("layout.fc", src);
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        let mutable: Vec<_> = f.locals.iter().map(|l| l.mutable).collect();
        narrow_local_arrays_with_pipelines(f, &mutable, enabled).into_values().collect()
    }

    #[test]
    fn pipeline_layout_eligibility() {
        let chain = "print(a.filter(it >= 0 and it < 100).map(it * 2).reduce(0, (acc, x) => acc + x))";
        let body = format!("    a.push(99)\n    {chain}\n    {chain}");
        assert_eq!(layouts_with_pipelines(&body, true), vec![IntStorage::U8]);
        assert!(layouts(&body).is_empty());
        let body = format!("    for i in 0..10 {{\n        a.push(i % 200 - 50)\n    }}\n    {chain}");
        assert_eq!(layouts_with_pipelines(&body, true), vec![IntStorage::I16]);
        for extra in ["    b = a\n    print(b[0])", "    print(a.count())", "    a[0] = 1", "    print(a.map(it * 2))"] {
            let body = format!("    a.push(99)\n    {chain}\n{extra}");
            assert!(layouts_with_pipelines(&body, true).is_empty(), "{extra}");
        }
    }

    #[test]
    fn narrow_array_eligibility() {
        assert_eq!(layouts("    a.push(255)\n    print(a[0])"), vec![IntStorage::U8]);
        assert_eq!(layouts("    a.push(256)\n    print(a[0])"), vec![IntStorage::U16]);
        assert_eq!(layouts("    for i in 0..10 {\n        a.push(i % 1000)\n    }\n    print(a[0])"), vec![IntStorage::U16]);
        assert!(layouts("    a.push(4294967296)\n    print(a[0])").is_empty());
        assert!(layouts("    a.push(1)\n    b = a\n    print(b[0])").is_empty());
        assert!(layouts("    a.push(1)\n    a[0] = 2\n    print(a[0])").is_empty());
        assert!(layouts("    a.push(1)\n    print(a.count())").is_empty());
    }
}
