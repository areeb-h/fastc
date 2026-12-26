//! `decimal[P, S]` (ADR 0086, slice DE1): exact base-10 numbers.
//!
//! A decimal is an integer count of 10^-S. The types carry the digits, so
//! `+`, `-` and `*` give a type wide enough for every result and need no
//! check when the program runs; a result that would need more than
//! `Dec::MAX` digits doesn't compile. Digits are only ever lost by
//! `.round` and `.div`, which name their rounding, and a value is only
//! narrowed by `.fit`, which is checked.

use super::*;
use crate::hir::{Dec, DecOp, Rounding};
use fastc_syntax::lexer::Exact;

/// An argument of a decimal's method: its name, if written, and value.
pub(crate) struct Part<'e> {
    pub label: Option<(&'e str, Span)>,
    pub value: &'e Expr,
}

const REFUSED: (HExprKind, Ty) = (HExprKind::Int(0), Ty::Error);

/// The digits of `v`, leading zeros aside: 0 for 0.
fn digits(v: i128) -> u32 {
    v.unsigned_abs().checked_ilog10().map_or(0, |n| n + 1)
}

/// The smallest type holding `units` at `scale`: `0.075` is `decimal[3, 3]`.
fn smallest(units: i128, scale: u32) -> Dec {
    Dec { digits: digits(units).max(scale).max(1), scale }
}

/// The decimal type holding every value of an integer type.
fn of_integer(t: &Ty) -> Option<Dec> {
    let digits = match t {
        Ty::Int => 19,
        Ty::Fixed(f) if f.signed() => digits(1i128 << (f.bits() - 1)),
        Ty::Fixed(f) => digits((1i128 << f.bits()) - 1),
        _ => return None,
    };
    Some(Dec { digits, scale: 0 })
}

/// The type holding every value of `a` and of `b`, with room for `carry`
/// more digits; it may have more than `Dec::MAX`.
fn joined(a: Dec, b: Dec, carry: u32) -> Dec {
    let scale = a.scale.max(b.scale);
    Dec { digits: a.whole().max(b.whole()) + scale + carry, scale }
}

fn holds(outer: Dec, inner: Dec) -> bool {
    inner.scale <= outer.scale && inner.whole() <= outer.whole()
}

/// A literal here is read as a decimal: one, or an optional one, is expected.
pub(crate) fn wants(expected: &Ty) -> bool {
    match expected {
        Ty::Opt(t) => matches!(**t, Ty::Decimal(_)),
        t => matches!(t, Ty::Decimal(_)),
    }
}

fn op(o: DecOp, args: Vec<HExpr>, ty: Ty) -> HExpr {
    HExpr { kind: HExprKind::Builtin(Builtin::Decimal(o), args), ty }
}

/// `v`, a decimal or an integer, in a type that holds every value of its
/// own.
fn widen(v: HExpr, to: Dec) -> HExpr {
    let ty = Ty::Decimal(to);
    if v.ty == ty {
        return v;
    }
    if let (HExprKind::Decimal(n), Ty::Decimal(from)) = (&v.kind, &v.ty) {
        // Holds: `to` has room for the digits this adds.
        return HExpr { kind: HExprKind::Decimal(n * 10i128.pow(to.scale - from.scale)), ty };
    }
    op(DecOp::Widen, vec![v], ty)
}

impl Checker<'_> {
    /// `decimal[P, S]`, written as a type.
    pub(crate) fn decimal_type(&mut self, args: &[TypeExpr], span: Span) -> Ty {
        let [TypeExpr::Size(p, at), TypeExpr::Size(s, scale_at)] = args else {
            self.err(span, "`decimal` takes its digits and its scale, two numbers", "like `decimal[18, 2]`: 18 digits, 2 of them after the point");
            return Ty::Error;
        };
        match self.dec(*p, *s, *at, *scale_at) {
            Some(d) => Ty::Decimal(d),
            None => Ty::Error,
        }
    }

    /// A number written where a type is expected.
    pub(crate) fn size_type(&mut self, n: i128, span: Span) -> Ty {
        self.err(span, format!("`{n}` isn't a type"), "only `decimal[18, 2]` is written with numbers");
        Ty::Error
    }

    fn dec(&mut self, p: i128, s: i128, at: Span, scale_at: Span) -> Option<Dec> {
        if !(1..=i128::from(Dec::MAX)).contains(&p) {
            self.err(at, format!("a decimal has 1 to {} digits, not {p}", Dec::MAX), "like `decimal[18, 2]`: 18 digits, 2 of them after the point");
            return None;
        }
        if !(0..=p).contains(&s) {
            self.err(scale_at, format!("a decimal of {p} digits has 0 to {p} of them after the point, not {s}"), "the first number counts every digit, the second those after the point");
            return None;
        }
        Some(Dec { digits: p as u32, scale: s as u32 })
    }

    /// A literal as a decimal: in the type expected here, or the smallest
    /// that holds what is written.
    fn exact(&mut self, units: i128, scale: u32, expected: Option<Dec>, span: Span) -> (HExprKind, Ty) {
        let own = smallest(units, scale);
        let Some(want) = expected else {
            return (HExprKind::Decimal(units), Ty::Decimal(own));
        };
        if holds(want, own) || units == 0 && scale <= want.scale {
            return (HExprKind::Decimal(units * 10i128.pow(want.scale - scale)), Ty::Decimal(want));
        }
        if scale > want.scale {
            let places = if want.scale == 1 { "digit" } else { "digits" };
            self.err(span, format!("this has {scale} digits after the point, and {} holds {}", want.name(), want.scale),
                format!("write at most {} {places} after the point, or round a `d` literal: `1.2345d.round(scale: {}, mode: HalfEven)`", want.scale, want.scale));
        } else {
            self.err(span, format!("this has {} digits before the point, and {} holds {}", own.whole(), want.name(), want.whole()), "declare a decimal with more digits");
        }
        REFUSED
    }

    /// A number written with a point or a `d`.
    pub(crate) fn point_literal(&mut self, v: f64, exact: Exact, negative: bool, expected: Option<&Ty>, span: Span) -> (HExprKind, Ty) {
        let want = match expected {
            Some(Ty::Decimal(d)) => Some(*d),
            Some(Ty::Opt(t)) => if let Ty::Decimal(d) = **t { Some(d) } else { None },
            _ => None,
        };
        if !exact.suffix && want.is_none() {
            return (HExprKind::Float(if negative { -v } else { v }), Ty::Float);
        }
        let Some(units) = exact.units else {
            // With a `d`, the lexer said so.
            if !exact.suffix {
                self.err(span, format!("this isn't written as a decimal of at most {} digits", Dec::MAX), "write the digits out, without an exponent");
            }
            return REFUSED;
        };
        self.exact(if negative { -units } else { units }, exact.scale, want, span)
    }

    /// An integer literal where a decimal is expected.
    pub(crate) fn whole_literal(&mut self, v: i128, want: Dec, span: Span) -> (HExprKind, Ty) {
        self.exact(v, 0, Some(want), span)
    }

    /// `e`, a number literal with or without a minus, beside a decimal:
    /// the smallest decimal that holds it, whatever the other side's
    /// scale. None when it isn't one.
    pub(crate) fn literal_beside(&mut self, e: &Expr) -> Option<HExpr> {
        let (inner, negative) = match &e.kind {
            ExprKind::Unary(UnOp::Neg, x) => (&**x, true),
            _ => (e, false),
        };
        let (kind, ty) = match inner.kind {
            ExprKind::Int(v) => self.exact(if negative { -v } else { v }, 0, None, e.span),
            ExprKind::Float(v, exact) => self.point_literal(v, Exact { suffix: true, ..exact }, negative, None, e.span),
            _ => return None,
        };
        if ty.has_error() {
            self.err(e.span, format!("this isn't written as a decimal of at most {} digits", Dec::MAX), "write the digits out, without an exponent");
        }
        Some(HExpr { kind, ty })
    }

    /// `e`, a number literal with or without a minus, as a constant's
    /// value: of the type the constant is declared with, if it is one.
    /// None when it isn't a decimal's.
    pub(crate) fn constant_literal(&mut self, e: &Expr, want: Option<Dec>) -> Option<(HExprKind, Ty)> {
        let (inner, negative) = match &e.kind {
            ExprKind::Unary(UnOp::Neg, x) => (&**x, true),
            _ => (e, false),
        };
        match (&inner.kind, want) {
            (ExprKind::Int(v), Some(d)) => Some(self.whole_literal(if negative { -v } else { *v }, d, e.span)),
            (ExprKind::Float(v, exact), _) if exact.suffix || want.is_some() => Some(self.point_literal(*v, *exact, negative, want.map(Ty::Decimal).as_ref(), e.span)),
            _ => None,
        }
    }

    /// `v`, a decimal, where decimal `want` is expected: widened, when
    /// every value of its type fits. Otherwise as it was, for the caller
    /// to refuse.
    pub(crate) fn decimal_fit(&mut self, v: HExpr, want: Dec) -> HExpr {
        match v.ty {
            Ty::Decimal(have) if holds(want, have) => widen(v, want),
            _ => v,
        }
    }

    /// Whether a result type has a representation; reports why not.
    fn within(&mut self, d: Dec, what: &str, span: Span) -> bool {
        if d.digits <= Dec::MAX {
            return true;
        }
        self.err(span, format!("{what} would need {}, and a decimal holds {} digits", d.name(), Dec::MAX),
            "narrow a side first: `.fit(18, 2)` checks that a value fits, and `.round(scale: 2, mode: HalfEven)` drops digits");
        false
    }

    /// `a op b` where either is a decimal.
    pub(crate) fn decimal_binary(&mut self, o: BinOp, a: HExpr, b: HExpr, span: Span) -> (HExprKind, Ty) {
        let sym = o.text();
        match o {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {}
            BinOp::Div => {
                self.err(span, "`/` on decimals must say how to round", "write `a.div(b, scale: 2, mode: HalfEven)`");
                return REFUSED;
            }
            _ => {
                self.err(span, format!("`{sym}` doesn't work on {} and {}", a.ty.name(), b.ty.name()), "");
                return REFUSED;
            }
        }
        let side = |v: &HExpr| match (&v.ty, &v.kind) {
            (Ty::Decimal(d), _) => Some(*d),
            // A constant's digits; a variable's are those of its type.
            (t, HExprKind::Int(n)) if of_integer(t).is_some() && *t != Ty::Fixed(Fixed::U64) => Some(smallest(i128::from(*n), 0)),
            (t, _) => of_integer(t),
        };
        let (Some(da), Some(db)) = (side(&a), side(&b)) else {
            let other = if matches!(a.ty, Ty::Decimal(_)) { &b.ty } else { &a.ty };
            let help = match other {
                Ty::Float => "a float isn't exact, so it never becomes a decimal by itself: write an exact literal, like `0.08d`",
                Ty::Opt(_) => "it may be `none`: use `?`, `catch`, `if let` or `match`",
                _ => "",
            };
            self.err(span, format!("can't mix {} and {} in `{sym}`", a.ty.name(), b.ty.name()), help);
            return REFUSED;
        };
        let (d, what) = match o {
            BinOp::Mul => (Dec { digits: da.digits + db.digits, scale: da.scale + db.scale }, "this product"),
            BinOp::Add => (joined(da, db, 1), "this sum"),
            _ => (joined(da, db, 1), "this difference"),
        };
        if !self.within(d, what, span) {
            return REFUSED;
        }
        let e = match o {
            BinOp::Mul => op(DecOp::Mul, vec![a, b], Ty::Decimal(d)),
            BinOp::Add => op(DecOp::Add, vec![widen(a, d), widen(b, d)], Ty::Decimal(d)),
            _ => op(DecOp::Sub, vec![widen(a, d), widen(b, d)], Ty::Decimal(d)),
        };
        (e.kind, e.ty)
    }

    /// A comparison's sides when one is a decimal and the other a decimal
    /// or an integer: both in the type that holds them. Other sides are
    /// given back as they are.
    pub(crate) fn decimals_compared(&mut self, a: HExpr, b: HExpr, span: Span) -> (HExpr, HExpr) {
        let (da, db) = match (&a.ty, &b.ty) {
            (Ty::Decimal(da), Ty::Decimal(db)) => (Some(*da), Some(*db)),
            (Ty::Decimal(da), t) => (Some(*da), of_integer(t)),
            (t, Ty::Decimal(db)) => (of_integer(t), Some(*db)),
            _ => return (a, b),
        };
        let (Some(da), Some(db)) = (da, db) else { return (a, b) };
        if a.ty == b.ty {
            return (a, b);
        }
        let d = joined(da, db, 0);
        if !self.within(d, "comparing these", span) {
            let e = HExpr { kind: REFUSED.0, ty: REFUSED.1 };
            return (e.clone(), e);
        }
        (widen(a, d), widen(b, d))
    }

    /// `-d`.
    pub(crate) fn decimal_neg(&self, v: HExpr) -> (HExprKind, Ty) {
        let ty = v.ty.clone();
        match v.kind {
            HExprKind::Decimal(n) => (HExprKind::Decimal(-n), ty),
            _ => (op(DecOp::Neg, vec![v], ty.clone()).kind, ty),
        }
    }

    /// An argument that must be a number known when compiling, since it
    /// decides a type.
    fn static_size(&mut self, cx: &mut FnCx, e: &Expr, what: &str) -> Option<i128> {
        let v = self.expr(cx, e, Some(&Ty::Int));
        match (&v.kind, &v.ty) {
            (_, Ty::Error) => None,
            (HExprKind::Int(n), Ty::Int) => Some(i128::from(*n)),
            _ => {
                self.err(e.span, format!("{what} decides the result's type, so it is a number written here or a constant"), "");
                None
            }
        }
    }

    /// `scale:` and `mode:`, both required.
    fn rounding(&mut self, cx: &mut FnCx, args: &[Part<'_>], name: &str, span: Span) -> Option<(i128, Span, Rounding)> {
        let form = if name == "round" { "`x.round(scale: 2, mode: HalfEven)`" } else { "`a.div(b, scale: 2, mode: HalfEven)`" };
        let (mut scale, mut mode) = (None, None);
        for a in args {
            match a.label.map(|(l, _)| l) {
                Some("scale") if scale.is_none() => scale = Some((self.static_size(cx, a.value, "`scale:`")?, a.value.span)),
                Some("mode") if mode.is_none() => {
                    let found = match &a.value.kind {
                        ExprKind::Name(n) => Rounding::ALL.iter().find(|(m, _)| m == n).map(|(_, r)| *r),
                        _ => None,
                    };
                    if found.is_none() {
                        self.err(a.value.span, "`mode:` names a rounding", "one of `HalfEven`, `HalfUp`, `HalfDown`, `Up`, `Down`, `Ceiling` and `Floor`");
                        return None;
                    }
                    mode = found;
                }
                _ => {
                    self.err(a.value.span, format!("`.{name}()` on a decimal takes `scale:` and `mode:`, each once"), format!("write {form}"));
                    return None;
                }
            }
        }
        match (scale, mode) {
            (Some((s, at)), Some(m)) => Some((s, at, m)),
            _ => {
                self.err(span, format!("`.{name}()` on a decimal must say `scale:` and `mode:`: there is no default rounding"), format!("write {form}"));
                None
            }
        }
    }

    /// The methods of decimals, `[decimal].sum()`, and `.to_decimal(P, S)`
    /// on integers and strings. None for any other call.
    pub(crate) fn decimal_method(&mut self, cx: &mut FnCx, r: HExpr, name: &str, args: &[Part<'_>], span: Span) -> Option<(HExprKind, Ty)> {
        let done = |e: HExpr| Some((e.kind, e.ty));
        let from = match (&r.ty, name) {
            (Ty::Array(t), "sum") => {
                let Ty::Decimal(d) = **t else { return None };
                self.no_args(args, name, span)?;
                let ty = Ty::Decimal(Dec { digits: (d.digits + 19).min(Dec::MAX), scale: d.scale });
                return done(op(DecOp::Sum, vec![r], ty));
            }
            (Ty::Str, "to_decimal") => None,
            (t, "to_decimal") if of_integer(t).is_some() => of_integer(t),
            (Ty::Decimal(d), "round" | "div" | "checked_div" | "fit" | "checked_fit" | "to_float" | "units" | "abs") => Some(*d),
            _ => return None,
        };
        let refused = Some(REFUSED);
        match name {
            "to_decimal" | "fit" | "checked_fit" => {
                let [p, s] = args else {
                    self.err(span, format!("`.{name}()` takes the digits and the scale of the result"), format!("like `x.{name}(18, 2)`"));
                    return refused;
                };
                if let Some((_, at)) = p.label.or(s.label) {
                    self.err(at, format!("`.{name}()` takes its two numbers without names"), format!("like `x.{name}(18, 2)`"));
                    return refused;
                }
                let (Some(np), Some(ns)) = (self.static_size(cx, p.value, "this"), self.static_size(cx, s.value, "this")) else { return refused };
                let Some(to) = self.dec(np, ns, p.value.span, s.value.span) else { return refused };
                let ty = Ty::Decimal(to);
                let opt = Ty::Opt(Box::new(ty.clone()));
                match (from, name) {
                    (None, _) => done(op(DecOp::Read, vec![r], opt)),
                    (Some(_), "checked_fit") => done(op(DecOp::Fit { checked: true }, vec![r], opt)),
                    (Some(have), _) if holds(to, have) => done(widen(r, to)),
                    _ => done(op(DecOp::Fit { checked: false }, vec![r], ty)),
                }
            }
            "round" => {
                let have = from?;
                let Some((s, at, mode)) = self.rounding(cx, args, name, span) else { return refused };
                if !(0..=i128::from(have.scale)).contains(&s) {
                    self.err(at, format!("{} has {} digits after the point, so it can't be rounded to {s}", have.name(), have.scale), "a decimal with fewer digits is accepted as it is where more are expected");
                    return refused;
                }
                let s = s as u32;
                if s == have.scale {
                    return done(r);
                }
                done(op(DecOp::Round(mode), vec![r], Ty::Decimal(Dec { digits: have.whole() + 1 + s, scale: s })))
            }
            "div" | "checked_div" => {
                let have = from?;
                let Some((by, rest)) = args.split_first().filter(|(b, _)| b.label.is_none()) else {
                    self.err(span, format!("`.{name}()` takes the divisor, then `scale:` and `mode:`"), "write `a.div(b, scale: 2, mode: HalfEven)`");
                    return refused;
                };
                let b = match self.literal_beside(by.value) {
                    Some(b) => b,
                    None => self.expr(cx, by.value, None),
                };
                if b.ty.has_error() {
                    return refused;
                }
                let divisor = match &b.ty {
                    Ty::Decimal(d) => Some(*d),
                    t => of_integer(t),
                };
                let Some(divisor) = divisor else {
                    self.err(by.value.span, format!("can't divide {} by {}", have.name(), b.ty.name()), "divide by a decimal or an integer");
                    return refused;
                };
                if matches!(b.kind, HExprKind::Decimal(0) | HExprKind::Int(0)) {
                    self.err(by.value.span, "dividing by zero always panics", "");
                    return refused;
                }
                let Some((s, at, mode)) = self.rounding(cx, rest, name, span) else { return refused };
                if !(0..=i128::from(Dec::MAX)).contains(&s) {
                    self.err(at, format!("a decimal has 0 to {} digits after the point, not {s}", Dec::MAX), "");
                    return refused;
                }
                let s = s as u32;
                let d = Dec { digits: have.whole() + divisor.scale + s + 1, scale: s };
                if !self.within(d, "this quotient", span) {
                    return refused;
                }
                let ty = Ty::Decimal(d);
                let checked = name == "checked_div";
                let ty = if checked { Ty::Opt(Box::new(ty)) } else { ty };
                done(op(DecOp::Div { mode, checked }, vec![r, b], ty))
            }
            _ => {
                self.no_args(args, name, span)?;
                let have = from?;
                match name {
                    "to_float" => done(op(DecOp::ToFloat, vec![r], Ty::Float)),
                    "units" if have.wide() => {
                        self.err(span, format!("the units of {} may not fit an int", have.name()), "narrow it to at most 18 digits first: `.fit(18, 2)`");
                        refused
                    }
                    "units" => done(op(DecOp::Units, vec![r], Ty::Int)),
                    _ => {
                        let ty = r.ty.clone();
                        done(op(DecOp::Abs, vec![r], ty))
                    }
                }
            }
        }
    }

    /// Reports arguments given to a method that takes none; the call goes
    /// on without them.
    fn no_args(&mut self, args: &[Part<'_>], name: &str, span: Span) -> Option<()> {
        if !args.is_empty() {
            self.err(span, format!("`.{name}()` takes no arguments"), "");
        }
        Some(())
    }
}

/// The help for a decimal where another type is wanted, or the other way.
pub(crate) fn decimal_help(found: &Ty, expected: &Ty) -> Option<String> {
    Some(match (found, expected) {
        (Ty::Decimal(a), Ty::Decimal(b)) if a.scale > b.scale =>
            format!("it has more digits after the point: round it, `.round(scale: {}, mode: HalfEven)`{}", b.scale,
                if a.whole() + 1 > b.whole() { format!(", then `.fit({}, {})`", b.digits, b.scale) } else { String::new() }),
        (Ty::Decimal(_), Ty::Decimal(b)) => format!("it may have too many digits: write `(…).fit({}, {})`, which panics when it does", b.digits, b.scale),
        (Ty::Decimal(_), Ty::Float) => "convert with `.to_float()`, which isn't exact".into(),
        (Ty::Decimal(_), t) if t.is_integer() => "round it to a scale of 0 and take `.units()`".into(),
        (Ty::Float, Ty::Decimal(_)) => "a float isn't exact, so it never becomes a decimal by itself: write exact literals, like `0.08d`".into(),
        (t, Ty::Decimal(d)) if t.is_integer() || *t == Ty::Str => format!("convert with `.to_decimal({}, {})`{}", d.digits, d.scale, if *t == Ty::Str { ", which gives none when it doesn't fit" } else { "" }),
        _ => return None,
    })
}
