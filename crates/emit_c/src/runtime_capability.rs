//! Initial closed-world proof. Unrecognized HIR always requires the heap.
use fastc_check::hir::*;

fn scalar(t: &Ty) -> bool {
    matches!(t, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Unit)
}

fn expr(e: &HExpr, calls: &mut Vec<usize>) -> bool {
    if !scalar(&e.ty) { return false; }
    use HExprKind::*;
    match &e.kind {
        Int(_) | Float(_) | Bool(_) | Local(_) => true,
        IntNeg(x) | FloatNeg(x) | BitNot(x) | Not(x) => expr(x, calls),
        Arith(_, a, b) | Cmp(_, a, b) | And(a, b) | Or(a, b) => expr(a, calls) && expr(b, calls),
        IfElse(a, b, c) => expr(a, calls) && expr(b, calls) && expr(c, calls),
        Call(index, args) => { calls.push(*index); args.iter().all(|e| expr(e, calls)) },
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
            supported && args.iter().all(|e| expr(e, calls))
        }
        _ => false,
    }
}

fn stmt(s: &HStmt, calls: &mut Vec<usize>) -> bool {
    use HStmtKind::*;
    match &s.kind {
        Let { value, .. } | Assign { value, .. } | Compound { value, .. } | Expr(value) => expr(value, calls),
        If { cond, then, els } => expr(cond, calls) && block(then, calls) && els.as_ref().is_none_or(|b| block(b, calls)),
        While { cond, body } => expr(cond, calls) && block(body, calls),
        ForRange { start, end, body, .. } => expr(start, calls) && expr(end, calls) && block(body, calls),
        Return(value) => value.as_ref().is_none_or(|e| expr(e, calls)),
        Seq(stmts) => stmts.iter().all(|s| stmt(s, calls)),
        Break | Continue => true,
        _ => false,
    }
}

fn block(b: &HBlock, calls: &mut Vec<usize>) -> bool { b.stmts.iter().all(|s| stmt(s, calls)) }

/// Traverse only direct, resolved calls from the executable entry point.
/// Unknown operations fail closed; cycles are visited once.
pub(super) fn heap_free(p: &HProgram) -> bool {
    let mut pending = vec![p.main];
    let mut seen = vec![false; p.fns.len()];
    while let Some(index) = pending.pop() {
        let Some(f) = p.fns.get(index) else { return false; };
        if seen[index] { continue; }
        seen[index] = true;
        if f.is_generic() || f.errs.is_some() || !scalar(&f.ret)
            || !f.locals.iter().all(|l| scalar(&l.ty)) || !block(&f.body, &mut pending) {
            return false;
        }
    }
    true
}
