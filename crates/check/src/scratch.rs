//! std.json's decoder scratch stack (ADR 0080, L3): three functions std
//! declares `= builtin` and calls from `read_array`, which keeps an
//! array's elements on a per-thread stack while it reads them and moves
//! them into an array of exactly their count at `]`. Not exported.
use crate::builtins::Known;
use crate::hir::*;
use crate::*;

impl Checker<'_> {
    /// The scratch function `idx` is, if it is one.
    pub(crate) fn scratch_fn(&self, idx: usize) -> Option<Known> {
        self.known_as(idx).filter(|k| matches!(k, Known::ScratchMark | Known::ScratchPush | Known::ScratchTake))
    }

    /// `scratch_mark()`, `scratch_push(x)` and `scratch_take(T, mark)`.
    pub(crate) fn scratch_call(&mut self, cx: &mut FnCx, k: Known, recv: Option<HExpr>, given: &args::Args, span: Span) -> (HExprKind, Ty) {
        let err = (HExprKind::Int(0), Ty::Error);
        if recv.is_some() || !given.named.is_empty() {
            self.err(span, "std.json's scratch functions take their arguments by position", "");
            return err;
        }
        match (k, given.positional.as_slice()) {
            (Known::ScratchMark, []) => (HExprKind::Builtin(Builtin::ScratchMark, vec![]), Ty::Int),
            (Known::ScratchPush, [x]) => {
                let x = self.expr(cx, x, None);
                (HExprKind::Builtin(Builtin::ScratchPush, vec![x]), Ty::Unit)
            }
            (Known::ScratchTake, [Expr { kind: ast::ExprKind::Name(name), span: tspan }, mark]) => {
                let elem = self.resolve_type(&ast::TypeExpr::Name(name.clone(), *tspan));
                let mark = self.expr(cx, mark, Some(&Ty::Int));
                if elem.has_error() || mark.ty.has_error() {
                    return err;
                }
                (HExprKind::Builtin(Builtin::ScratchTake, vec![mark]), Ty::Array(Box::new(elem)))
            }
            _ => {
                self.err(span, "this call to std.json's scratch stack has the wrong arguments", "");
                err
            }
        }
    }
}
