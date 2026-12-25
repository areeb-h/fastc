//! Exact decimals (ADR 0086) in C: 64-bit integers up to 18 digits and
//! 128-bit ones up to 38. The checker's types hold every sum and product,
//! so those are plain C arithmetic; what rounds or may not fit calls the
//! runtime's dec.c.

use super::*;
use fastc_check::hir::{Dec, DecOp};

fn wide_literal(v: i128) -> String {
    let bits = v as u128;
    format!("FC_DEC(UINT64_C({}), UINT64_C({}))", (bits >> 64) as u64, bits as u64)
}

/// `v` units as a value of decimal type `t`.
pub(crate) fn literal(v: i128, t: &Ty) -> String {
    match t {
        Ty::Decimal(d) if d.wide() => wide_literal(v),
        _ => format!("INT64_C({v})"),
    }
}

/// A decimal's or an integer's scale.
fn scale(t: &Ty) -> u32 {
    if let Ty::Decimal(d) = t { d.scale } else { 0 }
}

fn wide(t: &Ty) -> bool {
    matches!(t, Ty::Decimal(d) if d.wide())
}

impl Gen<'_> {
    pub(crate) fn decimal(&mut self, op: DecOp, args: &[HExpr], ty: &Ty) -> V {
        let a = &args[0];
        let ct = self.ctype(ty);
        // The integer the operation is done in: no wider than its result.
        let work = if wide(ty) { "fc_i128" } else { "int64_t" };
        let binary = |g: &mut Self, sym: &str| {
            let x = g.operand(a, &args[1]);
            let y = g.expr(&args[1]);
            V::plain(format!("(({ct})(({work})({}) {sym} ({work})({})))", x.c, y.c))
        };
        // An optional filled by a runtime call that writes 128 bits.
        let optional = |g: &mut Self, call: &dyn Fn(&str) -> String| {
            let Ty::Opt(inner) = ty else { unreachable!("an optional") };
            let (t, r) = (g.tmp(), g.tmp());
            g.line(format!("{ct} {t} = {};", g.zero(ty)));
            g.line(format!("fc_i128 {r} = 0;"));
            let it = g.ctype(inner);
            g.line(format!("if ({}) {t} = ({ct}){{ .tag = 1u, .v = ({it}){r} }};", call(&r)));
            V::plain(t)
        };
        let of = |t: &Ty| match t {
            Ty::Decimal(d) => *d,
            Ty::Opt(t) => if let Ty::Decimal(d) = **t { d } else { unreachable!("a decimal") },
            _ => unreachable!("a decimal"),
        };
        match op {
            DecOp::Add => return binary(self, "+"),
            DecOp::Sub => return binary(self, "-"),
            DecOp::Mul => return binary(self, "*"),
            DecOp::Div { mode, checked } => {
                let b = &args[1];
                let Dec { scale: to, .. } = of(ty);
                let e = i64::from(to) - i64::from(scale(&a.ty)) + i64::from(scale(&b.ty));
                let x = self.operand(a, b);
                let y = self.expr(b);
                let mode = mode as u8;
                if checked {
                    return optional(self, &|r| format!("fc_dec_div({}, {}, {e}, {mode}, &{r})", x.c, y.c));
                }
                return V::plain(format!("(({ct})fc_dec_quotient({}, {}, {e}, {mode}, FC_LOC))", x.c, y.c));
            }
            _ => {}
        }
        let x = self.expr(a).c;
        V::plain(match op {
            DecOp::Widen => match scale(ty) - scale(&a.ty) {
                0 => format!("(({ct})({x}))"),
                by if wide(ty) => format!("(({ct})((fc_i128)({x}) * {}))", wide_literal(10i128.pow(by))),
                by => format!("(({ct})((int64_t)({x}) * INT64_C({})))", 10i128.pow(by)),
            },
            DecOp::Neg => format!("(({ct})-({work})({x}))"),
            DecOp::Abs => {
                let t = self.tmp();
                self.line(format!("{ct} {t} = {x};"));
                format!("(({ct})({t} < 0 ? -{t} : {t}))")
            }
            DecOp::Round(mode) => format!("(({ct})fc_dec_round({x}, {}, {}))", scale(&a.ty) - scale(ty), mode as u8),
            DecOp::Fit { checked } => {
                let Dec { digits, scale: s } = of(ty);
                let from = scale(&a.ty);
                if checked {
                    return optional(self, &|r| format!("fc_dec_fit({x}, {from}, {digits}, {s}, &{r})"));
                }
                format!("(({ct})fc_dec_fitted({x}, {from}, {digits}, {s}, FC_LOC))")
            }
            DecOp::Read => {
                let Dec { digits, scale } = of(ty);
                return optional(self, &|r| format!("fc_dec_read({x}, {digits}, {scale}, &{r})"));
            }
            DecOp::ToFloat => format!("fc_dec_to_float({x}, {})", scale(&a.ty)),
            DecOp::Units => format!("((int64_t)({x}))"),
            DecOp::Sum => {
                let Dec { digits, scale } = of(ty);
                format!("(({ct})fc_dec_sum({x}, {digits}, {scale}, FC_LOC))")
            }
            DecOp::Add | DecOp::Sub | DecOp::Mul | DecOp::Div { .. } => unreachable!("done above"),
        })
    }
}
