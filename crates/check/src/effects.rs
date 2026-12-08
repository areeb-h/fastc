//! Syntactic may-effects, not a proof of purity or termination.
//! All branches and deferred bodies are included conservatively.
use crate::hir::*;
use crate::visit::by_ref::{walk_stmt, Node};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub reads: BTreeSet<LocalId>,
    pub writes: BTreeSet<LocalId>,
    pub defines: BTreeSet<LocalId>,
    pub may_allocate: bool,
    pub may_fail: bool,
    pub may_output: bool,
    pub unknown_call: bool,
    pub control: bool,
}

impl Effects {
    pub fn references(&self, id: LocalId) -> bool {
        self.reads.contains(&id) || self.writes.contains(&id)
    }

    fn place(&mut self, p: &Place) {
        self.reads.insert(p.local);
        self.writes.insert(p.local);
        self.may_allocate = true; // COW
        self.may_fail = true;
    }

    fn pattern(&mut self, p: &HPat) {
        match p {
            HPat::Bind(id) => { self.defines.insert(*id); }
            HPat::Variant { fields, .. } => {
                for (_, p) in fields { self.pattern(p); }
            }
            HPat::Or(ps) => {
                for p in ps { self.pattern(p); }
            }
            HPat::Some(p) | HPat::Member(_, p) => self.pattern(p),
            HPat::Wild | HPat::Int(_) | HPat::Range { .. } |
            HPat::Bool(_) | HPat::Str(_) | HPat::None => {}
        }
    }

    fn expr(&mut self, e: &HExpr) {
        use HExprKind::*;
        match &e.kind {
            Local(id) => { self.reads.insert(*id); }
            Int(_) | Float(_) | Bool(_) | Str(_) | None | Tuple(_) |
            Record { .. } | Variant { .. } | Some(_) | Field(..) |
            BitNot(_) | Not(_) | And(..) | Or(..) | IfElse(..) => {}
            Array(_) | Map(_) | Interp(_) => {
                self.may_allocate = true;
                self.may_fail = true;
            }
            IntNeg(_) | FloatNeg(_) | Arith(..) | Cmp(..) | Index { .. } | Key { .. } => {
                self.may_fail = true;
            }
            Call(..) | CallParam(..) => {
                self.unknown_call = true;
                self.may_allocate = true;
                self.may_fail = true;
                self.may_output = true;
                self.control = true;
                if let CallParam(id, _) = &e.kind { self.reads.insert(*id); }
            }
            Lambda(l) => self.defines.extend(l.params.iter().copied()),
            Inline { binds, .. } => self.defines.extend(binds.iter().map(|(id, _)| *id)),
            Each { lambda, .. } => {
                self.defines.extend(lambda.params.iter().copied());
                self.may_allocate = true;
                self.may_fail = true;
                self.control = true;
            }
            Builtin(b, _) => match b {
                crate::hir::Builtin::Print => {
                    self.may_output = true;
                    self.may_allocate = true;
                    self.may_fail = true;
                }
                crate::hir::Builtin::ArrCount | crate::hir::Builtin::IntWrap => {}
                crate::hir::Builtin::SumInt | crate::hir::Builtin::SumFloat |
                crate::hir::Builtin::IntToFloat | crate::hir::Builtin::FloatToInt |
                crate::hir::Builtin::IntAbs | crate::hir::Builtin::FloatAbs |
                crate::hir::Builtin::Sqrt | crate::hir::Builtin::IntTo |
                crate::hir::Builtin::Panic => self.may_fail = true,
                crate::hir::Builtin::Enumerate | crate::hir::Builtin::Take |
                crate::hir::Builtin::Map(_) | crate::hir::Builtin::Text(_) => {
                    self.may_allocate = true;
                    self.may_fail = true;
                }
            },
            Push(p, _) | Pop(p) | Remove(p, _) => self.place(p),
            Match { arms, .. } => {
                self.control = true;
                for arm in arms { self.pattern(&arm.pat); }
            }
            Catch { bind, .. } => {
                self.defines.extend(bind.iter().copied());
                self.control = true;
                self.may_fail = true;
            }
            Try(_) => {
                self.control = true;
                self.may_fail = true;
            }
        }
    }

    fn stmt(&mut self, s: &HStmt) {
        use HStmtKind::*;
        match &s.kind {
            Let { local, .. } => { self.defines.insert(*local); }
            Assign { local, .. } => { self.writes.insert(*local); }
            Compound { local, .. } => {
                self.reads.insert(*local);
                self.writes.insert(*local);
                self.may_fail = true;
            }
            PlaceSet { place, .. } | PlaceCompound { place, .. } => self.place(place),
            Expr(_) | Seq(_) | If { .. } => {}
            IfLet { local, .. } => { self.defines.insert(*local); }
            ForRange { var, .. } | ForArray { var, .. } => {
                self.defines.extend(var.iter().copied());
                self.control = true;
            }
            While { .. } | Return(_) | Raise(_) | Break | Continue => self.control = true,
        }
    }
}

pub fn summarize(s: &HStmt) -> Effects {
    let mut effects = Effects::default();
    walk_stmt(s, &mut |node| match node {
        Node::Expr(e) => effects.expr(e),
        Node::Stmt(s) => effects.stmt(s),
    });
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_roots_and_nested_effects_are_visible() {
        let src = "fn main() {\n    mut a: [int] = [1]\n    mut total = 0\n    for i in 0..1 {\n        a[i] = 2\n        total += a[i]\n        print(total)\n    }\n}\n";
        let (ast, errors) = fastc_syntax::parse(src);
        assert!(errors.is_empty(), "{errors:?}");
        let file = fastc_syntax::SourceFile::new("effects.fc", src.to_owned());
        let prog = crate::check(&ast, &file).unwrap();
        let f = &prog.fns[prog.main];
        let a = f.locals.iter().position(|l| l.name == "a").unwrap();
        let total = f.locals.iter().position(|l| l.name == "total").unwrap();
        let e = summarize(&f.body.stmts[2]);
        assert!(e.reads.contains(&a) && e.writes.contains(&a));
        assert!(e.reads.contains(&total) && e.writes.contains(&total));
        assert!(e.may_allocate && e.may_fail && e.may_output && e.control);
        assert!(!e.unknown_call);
    }
}
