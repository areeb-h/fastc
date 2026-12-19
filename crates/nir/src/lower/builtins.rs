//! Builtin methods with a scalar or an array result: rounding, `abs`,
//! `min` and `max`, `sum`, `contains`, `repeat`, `take` and slices.
//! Arguments are evaluated in order, as the C backend evaluates them.

use super::*;

impl Lower<'_> {
    /// A builtin with a scalar result, or `None` when `b` isn't one of
    /// these.
    pub(super) fn scalar_builtin(&mut self, b: Builtin, args: &[HExpr], t: NTy) -> R<Option<Reg>> {
        let rounding = match b {
            Builtin::Trunc => Some(Rounding::Trunc),
            Builtin::Ceil => Some(Rounding::Ceil),
            Builtin::Floor => Some(Rounding::Floor),
            Builtin::Round => Some(Rounding::Round),
            _ => None,
        };
        Ok(Some(match (b, args) {
            (_, [x]) if rounding.is_some() && x.ty == Ty::Float => {
                let x = self.expr(x)?;
                self.def(t, Op::FRound(rounding.expect("matched"), x))
            }
            (Builtin::IntAbs, [x]) if x.ty == Ty::Int => {
                let x = self.expr(x)?;
                self.def(t, Op::IAbs(x))
            }
            (Builtin::Min | Builtin::Max, [x, y]) if matches!(x.ty, Ty::Int | Ty::Float) && x.ty == y.ty => {
                let (x, y) = (self.expr(x)?, self.expr(y)?);
                self.def(t, Op::MinMax(b == Builtin::Max, x, y))
            }
            (Builtin::SumInt | Builtin::SumFloat, [xs]) if matches!(&xs.ty, Ty::Array(e) if matches!(**e, Ty::Int | Ty::Float)) => {
                let xs = self.arr_expr(xs)?;
                let r = self.def(t, Op::ArrSum(xs.reg));
                self.done(xs);
                r
            }
            (Builtin::ArrContains, [xs, x]) if matches!(&xs.ty, Ty::Array(e) if matches!(**e, Ty::Int | Ty::Float | Ty::Bool | Ty::Str)) => {
                let xs = self.arr_expr(xs)?;
                let (x, held) = if x.ty == Ty::Str {
                    let v = self.arr_expr(x)?;
                    (v.reg, Some(v))
                } else {
                    (self.expr(x)?, None)
                };
                let r = self.def(t, Op::ArrHas(xs.reg, x));
                if let Some(v) = held {
                    self.done(v);
                }
                self.done(xs);
                r
            }
            _ => return Ok(None),
        }))
    }

    /// A builtin with an array result, as a new owned array, or `None`
    /// when `b` isn't one of these.
    pub(super) fn array_builtin(&mut self, b: Builtin, args: &[HExpr], t: NTy) -> R<Option<Reg>> {
        let (xs, rest) = match args.split_first() {
            Some((xs, rest)) if matches!(b, Builtin::ArrayRepeat | Builtin::Take | Builtin::ArraySlice | Builtin::ArraySliceFrom) => (xs, rest),
            _ => return Ok(None),
        };
        if !matches!(xs.ty, Ty::Array(_)) || rest.iter().any(|n| n.ty != Ty::Int) {
            return Ok(None);
        }
        let xs = self.arr_expr(xs)?;
        let mut ns = vec![];
        for n in rest {
            ns.push(self.expr(n)?);
        }
        let op = match (b, ns.as_slice()) {
            (Builtin::ArrayRepeat, [n]) => Op::ArrRepeat(xs.reg, *n),
            (Builtin::Take, [n]) => Op::ArrTake(xs.reg, *n),
            (Builtin::ArraySlice, [lo, hi]) => Op::ArrSlice(xs.reg, *lo, Some(*hi)),
            (Builtin::ArraySliceFrom, [lo]) => Op::ArrSlice(xs.reg, *lo, None),
            _ => return no(format!("{b:?} with {} arguments", args.len())),
        };
        let r = self.def(t, op);
        self.done(xs);
        Ok(Some(r))
    }
}
