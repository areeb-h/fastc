//! std.property's `generate` (ADR 0101 section 2): a value of each type a
//! property's parameter has, drawn from the seeded generator. Containers
//! and the scalars are std's `gen_*` functions; a tuple, record or sum is
//! built here, each part by `generate` for its own type, so a recursive
//! type is a call, not an endless expansion.
use super::{arm, int, Writer};
use crate::builtins::Known;
use crate::hir::*;

impl Writer<'_> {
    pub(super) fn generate(&mut self, t: &Ty) -> HExpr {
        let ty = t.clone();
        match t {
            Ty::Int => self.helper(Known::GenInt, vec![number(i64::MIN), number(i64::MAX)], vec![]),
            Ty::Fixed(f) => {
                let (lo, hi) = range(*f);
                let v = self.helper(Known::GenInt, vec![number(lo), number(hi)], vec![]);
                HExpr { kind: HExprKind::Builtin(Builtin::IntTo, vec![v]), ty }
            }
            Ty::Float => self.helper(Known::GenFloat, vec![], vec![]),
            // Its text, which always fits the type, then read (ADR 0086).
            Ty::Decimal(d) => {
                let text = self.helper(Known::GenDecimal, vec![int(d.digits as usize), int(d.scale as usize)], vec![]);
                let read = HExpr { kind: HExprKind::Builtin(Builtin::Decimal(DecOp::Read), vec![text]), ty: Ty::Opt(Box::new(ty.clone())) };
                self.helper(Known::GenRead, vec![read], vec![ty])
            }
            Ty::Bool => self.helper(Known::GenBool, vec![], vec![]),
            Ty::Str => self.helper(Known::GenStr, vec![], vec![]),
            Ty::Array(x) => self.helper(Known::GenArray, vec![], vec![(**x).clone()]),
            Ty::Opt(x) => self.helper(Known::GenOptional, vec![], vec![(**x).clone()]),
            Ty::Map(k, v) => self.helper(Known::GenMap, vec![], vec![(**k).clone(), (**v).clone()]),
            Ty::Tuple(ts) => {
                let parts = ts.iter().map(|p| self.generated_part(p)).collect();
                HExpr { kind: HExprKind::Tuple(parts), ty }
            }
            Ty::Record(r) => {
                let fields = self.fields(r, 0).into_iter().enumerate().map(|(i, (_, ft))| (i, self.generated_part(&ft))).collect();
                HExpr { kind: HExprKind::Record { spread: None, fields }, ty }
            }
            Ty::Sum(r) => {
                let count = self.d.types[r.id].variants.len();
                let base = (0..count).find(|&v| !self.fields(r, v).iter().any(|(_, ft)| self.holds(ft, r.id, &mut Vec::new()))).unwrap_or(0);
                let tag = self.helper(Known::GenVariant, vec![int(count), int(base)], vec![]);
                let mut arms: Vec<HArm> = (0..count).map(|v| {
                    let fields = self.fields(r, v).into_iter().enumerate().map(|(i, (_, ft))| (i, self.generated_part(&ft))).collect();
                    let pat = if v == base { HPat::Wild } else { HPat::Int(v as i64) };
                    arm(pat, HExpr { kind: HExprKind::Variant { tag: v, fields }, ty: ty.clone() })
                }).collect();
                // The base variant last, as the match's `_`.
                let last = arms.remove(base);
                arms.push(last);
                let value = HExpr { kind: HExprKind::Match { scrut: Box::new(tag), arms }, ty: ty.clone() };
                self.helper(Known::GenLeave, vec![value], vec![ty])
            }
            // The checker refuses every other type where the parameter is
            // written (`Checker::generated`), so no copy is made for one.
            _ => HExpr { kind: HExprKind::Int(0), ty: Ty::Error },
        }
    }

    /// A part of a tuple, record or sum: `generate` for its type.
    fn generated_part(&mut self, t: &Ty) -> HExpr {
        self.helper(Known::Generate, vec![], vec![t.clone()])
    }

    /// Whether a value of `t` can hold one of type `id`.
    fn holds(&self, t: &Ty, id: usize, seen: &mut Vec<usize>) -> bool {
        match t {
            Ty::Array(x) | Ty::Opt(x) => self.holds(x, id, seen),
            Ty::Map(k, v) => self.holds(k, id, seen) || self.holds(v, id, seen),
            Ty::Tuple(ts) => ts.iter().any(|x| self.holds(x, id, seen)),
            Ty::Record(r) | Ty::Sum(r) => {
                if r.id == id {
                    return true;
                }
                if seen.contains(&r.id) {
                    return false;
                }
                seen.push(r.id);
                (0..self.d.types[r.id].variants.len()).any(|v| self.fields(r, v).iter().any(|(_, ft)| self.holds(ft, id, seen)))
            }
            _ => false,
        }
    }
}

fn number(n: i64) -> HExpr {
    HExpr { kind: HExprKind::Int(n), ty: Ty::Int }
}

/// The values of integer type `f` an `int` can hold: a `u64` is generated
/// up to `int`'s largest.
fn range(f: Fixed) -> (i64, i64) {
    match f {
        Fixed::I8 => (i8::MIN.into(), i8::MAX.into()),
        Fixed::I16 => (i16::MIN.into(), i16::MAX.into()),
        Fixed::I32 => (i32::MIN.into(), i32::MAX.into()),
        Fixed::Byte => (0, u8::MAX.into()),
        Fixed::U16 => (0, u16::MAX.into()),
        Fixed::U32 => (0, u32::MAX.into()),
        Fixed::U64 => (0, i64::MAX),
    }
}
