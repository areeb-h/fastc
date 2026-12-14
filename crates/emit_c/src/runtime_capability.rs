//! Initial closed-world proof. Unrecognized HIR always requires the heap.
use fastc_check::hir::*;

fn scalar(t: &Ty) -> bool {
    match t {
        Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool | Ty::Unit => true,
        Ty::Tuple(items) | Ty::Errs(items) => items.iter().all(scalar),
        Ty::Fail(ok, errs) => scalar(ok) && errs.iter().all(scalar),
        Ty::Opt(inner) => scalar(inner),
        Ty::Record(r) | Ty::Sum(r) => !r.drop,
        _ => false,
    }
}

fn pattern(p: &HPat) -> bool {
    match p {
        HPat::Wild | HPat::Bind(_) | HPat::Int(_) | HPat::Range { .. }
        | HPat::Bool(_) | HPat::None => true,
        HPat::Some(inner) => pattern(inner),
        HPat::Variant { fields, .. } => fields.iter().all(|(_, p)| pattern(p)),
        HPat::Or(items) => items.iter().all(pattern),
        _ => false,
    }
}

fn expr(e: &HExpr, calls: &mut Vec<usize>) -> bool {
    if !scalar(&e.ty) { return false; }
    use HExprKind::*;
    match &e.kind {
        Int(_) | Float(_) | Bool(_) | Local(_) | None => true,
        Some(value) => expr(value, calls),
        IntNeg(x) | FloatNeg(x) | BitNot(x) | Not(x) => expr(x, calls),
        Arith(_, a, b) | And(a, b) | Or(a, b) => expr(a, calls) && expr(b, calls),
        Cmp(op, a, b) => (matches!(a.ty, Ty::Int | Ty::Fixed(_) | Ty::Float | Ty::Bool)
            || (matches!(op, fastc_check::hir::Cmp::Eq | fastc_check::hir::Cmp::Ne)
                && matches!(a.ty, Ty::Tuple(_) | Ty::Record(_) | Ty::Sum(_) | Ty::Opt(_))))
            && expr(a, calls) && expr(b, calls),
        Tuple(items) => items.iter().all(|e| expr(e, calls)),
        Record { spread, fields } => spread.as_ref().is_none_or(|e| expr(e, calls))
            && fields.iter().all(|(_, e)| expr(e, calls)),
        Field(base, _) => expr(base, calls),
        Variant { fields, .. } => fields.iter().all(|(_, e)| expr(e, calls)),
        Match { scrut, arms } => expr(scrut, calls) && arms.iter().all(|arm| {
            pattern(&arm.pat)
                && arm.guard.as_ref().is_none_or(|e| expr(e, calls))
                && match &arm.body {
                    HArmBody::Expr(e) => expr(e, calls),
                    HArmBody::Block(body) => block(body, calls),
                    HArmBody::Valued(body, e) => block(body, calls) && expr(e, calls),
                }
        }),
        Try(value) => matches!(value.ty, Ty::Opt(_) | Ty::Fail(..)) && expr(value, calls),
        Catch { value, handler, .. } => matches!(value.ty, Ty::Opt(_) | Ty::Fail(..)) && expr(value, calls)
            && match handler.as_ref() {
                HHandler::Value(e) => expr(e, calls),
                HHandler::Jump(s) => stmt(s, calls),
                HHandler::Block(body, e) => block(body, calls) && e.as_ref().is_none_or(|e| expr(e, calls)),
            },
        IfElse(a, b, c) => expr(a, calls) && expr(b, calls) && expr(c, calls),
        Call(index, args) => { calls.push(*index); args.iter().all(|e| expr(e, calls)) },
        Builtin(b, args) => {
            let supported = match b {
                fastc_check::hir::Builtin::Print(_) => args.len() == 1 && args[0].ty == Ty::Int,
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
        PlaceSet { place, value } | PlaceCompound { place, value, .. } =>
            place.path.iter().all(|step| matches!(step, Step::Field(_))) && expr(value, calls),
        If { cond, then, els } => expr(cond, calls) && block(then, calls) && els.as_ref().is_none_or(|b| block(b, calls)),
        IfLet { value, then, els, .. } => expr(value, calls) && block(then, calls)
            && els.as_ref().is_none_or(|b| block(b, calls)),
        While { cond, body } => expr(cond, calls) && block(body, calls),
        ForRange { start, end, body, .. } => expr(start, calls) && expr(end, calls) && block(body, calls),
        Raise(value) => expr(value, calls),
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
        if f.is_generic() || (index == p.main && f.errs.is_some())
            || f.errs.as_ref().is_some_and(|errs| !errs.iter().all(scalar)) || !scalar(&f.ret)
            || !f.locals.iter().all(|l| scalar(&l.ty)) || !block(&f.body, &mut pending) {
            return false;
        }
    }
    true
}
