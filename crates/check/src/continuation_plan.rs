//! Experimental planning only. Unsupported bodies must not be lowered.
use crate::hir::*;
use crate::visit::by_ref::{walk_stmt, Node};
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub struct Boundary {
    pub statement: usize,
    pub resume_statement: usize,
    pub frame_locals: Vec<LocalId>,
}

/// The supplied predicate identifies trusted suspension primitives.
/// Only standalone, unit-returning calls are accepted as boundaries.
/// Retain all initialized owned locals until scope exit, even if unread.
pub fn plan(f: &HFn, suspends: impl Fn(usize) -> bool) -> Option<Vec<Boundary>> {
    plan_impl(f, suspends, false)
}

/// Owned-result research subset: an explicit typed failure may be the final
/// statement. Nested propagation and effectful handlers remain unsupported.
pub fn plan_with_failures(f: &HFn, suspends: impl Fn(usize) -> bool) -> Option<Vec<Boundary>> {
    plan_impl(f, suspends, true)
}

fn plan_impl(f: &HFn, suspends: impl Fn(usize) -> bool, failures: bool) -> Option<Vec<Boundary>> {
    if f.params.iter().any(|&id| id >= f.locals.len()) { return None; }
    // A `mut` parameter points into the caller's frame (ADR 0073).
    if f.params.iter().any(|&id| f.locals[id].by_ref) { return None; }
    if f.ret != Ty::Unit || (!failures && f.errs.is_some()) || f.is_generic() {
        return None;
    }
    let mut initialized: BTreeSet<_> = f.params.iter().copied().collect();
    if initialized.len() != f.params.len() { return None; }
    let mut boundaries = Vec::new();
    for (i, stmt) in f.body.stmts.iter().enumerate() {
        let failure = matches!(&stmt.kind, HStmtKind::Raise(value)
            if failures && i + 1 == f.body.stmts.len()
                && f.errs.as_ref().is_some_and(|errs| errs.contains(&value.ty)));
        if !failure && !matches!(stmt.kind, HStmtKind::Let { .. } | HStmtKind::Expr(_) | HStmtKind::Return(None)) {
            return None;
        }
        if matches!(stmt.kind, HStmtKind::Return(None)) && i + 1 != f.body.stmts.len() {
            return None;
        }
        let mut calls = 0;
        let mut unsupported = false;
        walk_stmt(stmt, &mut |node| match node {
            Node::Expr(e) => match &e.kind {
                HExprKind::Local(id) if !initialized.contains(id) || f.locals.get(*id).is_none_or(|local| local.ty != e.ty) => unsupported = true,
                HExprKind::Call(id, _) if suspends(*id) => calls += 1,
                HExprKind::Push(..) | HExprKind::Append(..) | HExprKind::Pop(..) | HExprKind::Truncate(..) | HExprKind::Sort(..) | HExprKind::Remove(..)
                | HExprKind::WriteBytes { .. } | HExprKind::CallParam(..) | HExprKind::Try(_) | HExprKind::Catch { .. }
                | HExprKind::Match { .. } | HExprKind::Inline { .. } | HExprKind::Each { .. }
                | HExprKind::Lambda(_) => unsupported = true,
                _ => {}
            },
            Node::Stmt(_) => {}
        });
        if unsupported { return None; }
        if calls != 0 {
            if calls != 1 || !matches!(&stmt.kind, HStmtKind::Expr(HExpr { kind: HExprKind::Call(id, _), ty: Ty::Unit }) if suspends(*id)) {
                return None;
            }
            // Preserve all initialized locals, including place-based accesses
            // and owned values whose destruction is still owed.
            boundaries.push(Boundary {
                statement: i,
                resume_statement: i + 1,
                frame_locals: initialized.iter().copied().collect(),
            });
        }
        if let HStmtKind::Let { local, value } = &stmt.kind {
            if f.locals.get(*local).is_none_or(|binding| binding.ty != value.ty) || !initialized.insert(*local) { return None; }
        }
    }
    Some(boundaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> HFn {
        HFn { site: None,
            name: "work".into(), instance: 0, params: vec![0], ret: Ty::Unit,
            errs: None, locals: vec![Local { name: "value".into(), ty: Ty::Str,
                kind: LocalKind::Param, mutable: false, borrow: None, by_ref: false, value: false, site: None }],
            body: HBlock { stmts: vec![HStmt { line: 1, kind: HStmtKind::Expr(
                HExpr { kind: HExprKind::Call(1, vec![]), ty: Ty::Unit }) }], end_line: 2 },
            line: 1,
        }
    }
    #[test]
    fn preserves_owned_parameter_at_boundary() {
        assert_eq!(plan(&fixture(), |id| id == 1), Some(vec![Boundary {
            statement: 0, resume_statement: 1, frame_locals: vec![0],
        }]));
    }
    #[test]
    fn rejects_nested_suspension() {
        let mut f = fixture();
        f.body.stmts[0].kind = HStmtKind::Expr(HExpr {
            kind: HExprKind::Call(2, vec![HExpr { kind: HExprKind::Call(1, vec![]), ty: Ty::Unit }]),
            ty: Ty::Unit,
        });
        assert!(plan(&f, |id| id == 1).is_none());
    }
}

#[cfg(test)]
#[test]
fn rejects_invalid_frame_local_ids() {
    let mut f = HFn { site: None,
        name: "invalid".into(), instance: 0, params: vec![1], ret: Ty::Unit,
        errs: None, locals: vec![], body: HBlock { stmts: vec![], end_line: 1 }, line: 1,
    };
    assert!(plan(&f, |_| false).is_none());
    f.params.clear();
    f.body.stmts.push(HStmt { line: 1, kind: HStmtKind::Let {
        local: 0, value: HExpr { kind: HExprKind::Int(1), ty: Ty::Int },
    }});
    assert!(plan(&f, |_| false).is_none());
}

#[cfg(test)]
#[test]
fn rejects_uninitialized_and_mistyped_reads() {
    let mut f = HFn { site: None,
        name: "invalid".into(), instance: 0, params: vec![], ret: Ty::Unit,
        errs: None, locals: vec![Local { name: "x".into(), ty: Ty::Int, kind: LocalKind::Var, mutable: false, borrow: None, by_ref: false, value: false, site: None }],
        body: HBlock { end_line: 2, stmts: vec![HStmt { line: 1, kind: HStmtKind::Expr(HExpr { kind: HExprKind::Local(0), ty: Ty::Int }) }] }, line: 1,
    };
    assert!(plan(&f, |_| false).is_none());
    f.params.push(0);
    f.body.stmts[0].kind = HStmtKind::Expr(HExpr { kind: HExprKind::Local(0), ty: Ty::Str });
    assert!(plan(&f, |_| false).is_none());
    f.params.push(0);
    assert!(plan(&f, |_| false).is_none());
}

#[cfg(test)]
#[test]
fn repeated_boundaries_preserve_initialized_prefixes() {
    let src = "fn timer_marker(_ms: int) {}\nfn main() {\n first = 7\n timer_marker(1)\n print(first)\n second = 9\n timer_marker(second)\n print(second)\n}\n";
    let (ast, errors) = fastc_syntax::parse(src);
    assert!(errors.is_empty(), "{errors:?}");
    let file = fastc_syntax::SourceFile::new("boundaries.fc", src.to_owned());
    let program = crate::check(&ast, &file).unwrap();
    let boundaries = plan(&program.fns[program.main], |id| id == 0).unwrap();
    assert_eq!(boundaries, vec![
        Boundary { statement: 1, resume_statement: 2, frame_locals: vec![0] },
        Boundary { statement: 4, resume_statement: 5, frame_locals: vec![0, 1] },
    ]);
}

#[cfg(test)]
#[test]
fn typed_failure_requires_an_explicit_terminal_error() {
    let source = "type Broken(text: str)\nfn timer_marker(_ms: int) {}\nfn work() -> ! Broken {\ntext = \"owned\"\ntimer_marker(1)\nreturn Broken(text: text)\n}\nfn main() {}\n";
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty());
    let p = crate::check(&ast, &fastc_syntax::SourceFile::new("failure.fc", source.to_owned())).unwrap();
    assert!(plan(&p.fns[1], |id| id == 0).is_none());
    assert_eq!(plan_with_failures(&p.fns[1], |id| id == 0).unwrap().len(), 1);
    let mut f = p.fns[1].clone();
    f.body.stmts.push(HStmt { line: 8, kind: HStmtKind::Return(None) });
    assert!(plan_with_failures(&f, |id| id == 0).is_none());
}
