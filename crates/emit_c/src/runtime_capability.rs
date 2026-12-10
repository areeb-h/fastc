//! Initial closed-world proof. Unrecognized HIR always requires the heap.
use fastc_check::hir::*;

fn scalar(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Unit)
}

fn expr(e: &HExpr) -> bool {
    if !scalar(&e.ty) { return false; }
    use HExprKind::*;
    match &e.kind {
        Int(_) | Float(_) | Bool(_) | Local(_) => true,
        IntNeg(x) | FloatNeg(x) | BitNot(x) | Not(x) => expr(x),
        Arith(_, a, b) | Cmp(_, a, b) | And(a, b) | Or(a, b) => expr(a) && expr(b),
        IfElse(a, b, c) => expr(a) && expr(b) && expr(c),
        Call(_, args) => args.iter().all(expr),
        Builtin(b, args) => {
            let supported = match b {
                fastc_check::hir::Builtin::Print => args.len() == 1 && args[0].ty == Ty::Int,
                fastc_check::hir::Builtin::IntToFloat | fastc_check::hir::Builtin::FloatToInt |
                fastc_check::hir::Builtin::IntAbs | fastc_check::hir::Builtin::FloatAbs |
                fastc_check::hir::Builtin::Sqrt | fastc_check::hir::Builtin::Trunc |
                fastc_check::hir::Builtin::Ceil | fastc_check::hir::Builtin::Floor |
                fastc_check::hir::Builtin::Round | fastc_check::hir::Builtin::IntTo |
                fastc_check::hir::Builtin::IntWrap => true,
                _ => false,
            };
            supported && args.iter().all(expr)
        }
        _ => false,
    }
}

fn stmt(s: &HStmt) -> bool {
    use HStmtKind::*;
    match &s.kind {
        Let { value, .. } | Assign { value, .. } | Compound { value, .. } | Expr(value) => expr(value),
        If { cond, then, els } => expr(cond) && block(then) && els.as_ref().is_none_or(block),
        While { cond, body } => expr(cond) && block(body),
        ForRange { start, end, body, .. } => expr(start) && expr(end) && block(body),
        Return(value) => value.as_ref().is_none_or(expr),
        Seq(stmts) => stmts.iter().all(stmt),
        Break | Continue => true,
        _ => false,
    }
}

fn block(b: &HBlock) -> bool { b.stmts.iter().all(stmt) }

/// All functions are checked, including unreachable ones. This deliberately
/// sacrifices opportunities rather than requiring a call-graph proof.
pub(super) fn heap_free(p: &HProgram) -> bool {
    p.fns.iter().all(|f| !f.is_generic() && f.errs.is_none()
        && scalar(&f.ret) && f.locals.iter().all(|l| scalar(&l.ty)) && block(&f.body))
}
