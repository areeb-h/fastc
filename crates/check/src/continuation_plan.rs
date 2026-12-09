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
    if f.ret != Ty::Unit || f.errs.is_some() || f.is_generic() {
        return None;
    }
    let mut initialized: BTreeSet<_> = f.params.iter().copied().collect();
    let mut boundaries = Vec::new();
    for (i, stmt) in f.body.stmts.iter().enumerate() {
        if !matches!(stmt.kind, HStmtKind::Let { .. } | HStmtKind::Expr(_) | HStmtKind::Return(None)) {
            return None;
        }
        if matches!(stmt.kind, HStmtKind::Return(None)) && i + 1 != f.body.stmts.len() {
            return None;
        }
        let mut calls = 0;
        let mut unsupported = false;
        walk_stmt(stmt, &mut |node| match node {
            Node::Expr(e) => match &e.kind {
                HExprKind::Call(id, _) if suspends(*id) => calls += 1,
                HExprKind::CallParam(..) | HExprKind::Try(_) | HExprKind::Catch { .. }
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
            let mut needed = BTreeSet::new();
            for later in &f.body.stmts[i + 1..] {
                walk_stmt(later, &mut |node| {
                    if let Node::Expr(HExpr { kind: HExprKind::Local(id), .. }) = node {
                        needed.insert(*id);
                    }
                });
            }
            // Place-based accesses are not represented as Local expressions.
            // Conservatively preserve every initialized local for now.
            needed.extend(initialized.iter().copied());
            boundaries.push(Boundary {
                statement: i,
                resume_statement: i + 1,
                frame_locals: initialized.intersection(&needed).copied().collect(),
            });
        }
        if let HStmtKind::Let { local, .. } = &stmt.kind {
            initialized.insert(*local);
        }
    }
    Some(boundaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> HFn {
        HFn {
            name: "work".into(), instance: 0, params: vec![0], ret: Ty::Unit,
            errs: None, locals: vec![Local { name: "value".into(), ty: Ty::Str,
                kind: LocalKind::Param, mutable: false }],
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
