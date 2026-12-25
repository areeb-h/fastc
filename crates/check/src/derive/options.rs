//! What std.process needs to know about an options record (ADR 0099):
//! each option's key and kind, for `options_from` to split `argv`, and
//! its type and default as text, for `usage` (ADR 0099, amended).
use super::{text, Writer};
use crate::hir::*;

impl Writer<'_> {
    /// std.process's `option_fields` (ADR 0099): each key of record `t`
    /// with what kind of option it is: 1 a flag (`bool`), 2 an array, 0
    /// any other. Any type but a record is one entry, kind -1, which
    /// `options` refuses.
    pub(super) fn option_fields(&mut self, t: &Ty) -> HExpr {
        let pair = Ty::Tuple(vec![Ty::Str, Ty::Int]);
        let entry = |key: &str, kind: i64| HExpr { kind: HExprKind::Tuple(vec![text(key), HExpr { kind: HExprKind::Int(kind), ty: Ty::Int }]), ty: pair.clone() };
        let Ty::Record(r) = t else {
            return HExpr { kind: HExprKind::Array(vec![entry("", -1)]), ty: Ty::Array(Box::new(pair.clone())) };
        };
        let shape = self.d.shapes.get(&r.id).cloned();
        let mut out = Vec::new();
        for (i, (name, ft)) in self.fields(r, 0).into_iter().enumerate() {
            let key = match &shape {
                Some(s) => match s.keys[0].get(i).cloned().flatten() {
                    Some(k) => k,
                    None => continue, // skipped by `json(skip …)`
                },
                None => name,
            };
            out.push(entry(&key, option_kind(&ft)));
        }
        HExpr { kind: HExprKind::Array(out), ty: Ty::Array(Box::new(pair)) }
    }
}

impl Writer<'_> {
    /// std.process's `option_help` (ADR 0099, amended): for each key of
    /// record `t`, its kind (as `option_fields` gives it), the name of
    /// the type its value is read as (an array's element type), its
    /// default as text, and whether it must be given. A default is shown
    /// for a number, `bool`, `str` (quoted) or an array of those; any
    /// other default is "", with `required` false. Any type but a record
    /// is one entry of kind -1.
    pub(super) fn option_help(&mut self, t: &Ty) -> HExpr {
        let row = Ty::Tuple(vec![Ty::Str, Ty::Int, Ty::Str, Ty::Str, Ty::Bool]);
        let entry = |key: &str, kind: i64, ty: &str, default: HExpr, required: bool| HExpr {
            kind: HExprKind::Tuple(vec![text(key), HExpr { kind: HExprKind::Int(kind), ty: Ty::Int }, text(ty), default, HExpr { kind: HExprKind::Bool(required), ty: Ty::Bool }]),
            ty: row.clone(),
        };
        let Ty::Record(r) = t else {
            return HExpr { kind: HExprKind::Array(vec![entry("", -1, "", text(""), false)]), ty: Ty::Array(Box::new(row.clone())) };
        };
        let shape = self.d.shapes.get(&r.id).cloned();
        let mut out = Vec::new();
        for (i, (name, ft)) in self.fields(r, 0).into_iter().enumerate() {
            let key = match &shape {
                Some(s) => match s.keys[0].get(i).cloned().flatten() {
                    Some(k) => k,
                    None => continue, // skipped by `json(skip …)`
                },
                None => name,
            };
            let kind = option_kind(&ft);
            let read_as = match &ft {
                Ty::Array(x) if kind == 2 => x.name(),
                Ty::Opt(x) => x.name(),
                _ => ft.name(),
            };
            let default = self.default(r, 0, i, &ft);
            let required = default.is_none() && !matches!(ft, Ty::Opt(_));
            let shown = match default {
                Some(value) if shown_default(&ft) => {
                    let quote = matches!(ft, Ty::Str);
                    let mut pieces = Vec::new();
                    if quote {
                        pieces.push(HPiece::Lit("\"".into()));
                    }
                    pieces.push(HPiece::Hole(value, None));
                    if quote {
                        pieces.push(HPiece::Lit("\"".into()));
                    }
                    HExpr { kind: HExprKind::Interp(pieces), ty: Ty::Str }
                }
                _ => text(""),
            };
            out.push(entry(&key, kind, &read_as, shown, required));
        }
        HExpr { kind: HExprKind::Array(out), ty: Ty::Array(Box::new(row)) }
    }
}

/// What kind of option a field is: 1 a flag (`bool`), 2 an array (not
/// `[byte]`), 0 any other.
fn option_kind(t: &Ty) -> i64 {
    match t {
        Ty::Bool => 1,
        Ty::Array(x) if **x != Ty::Fixed(Fixed::Byte) => 2,
        _ => 0,
    }
}

/// Whether a default of type `t` is shown in the usage text: numbers,
/// `bool` and `str`, and arrays of them.
fn shown_default(t: &Ty) -> bool {
    match t {
        Ty::Int | Ty::Float | Ty::Decimal(_) | Ty::Bool | Ty::Str | Ty::Fixed(_) => true,
        Ty::Array(x) => matches!(**x, Ty::Int | Ty::Float | Ty::Decimal(_) | Ty::Bool | Ty::Str | Ty::Fixed(_)),
        _ => false,
    }
}
