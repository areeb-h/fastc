//! C text helpers: types, literals, operators.

use super::*;

impl Gen<'_> {
    /// Whether optional `c`, of type `t`, holds a value.
    pub(crate) fn opt_has(&self, t: &Ty, c: &str) -> String {
        if niche(t) { format!("(({c}).v != NULL)") } else { format!("(({c}).tag != 0u)") }
    }

    /// Whether optional `c`, of type `t`, is `none`.
    pub(crate) fn opt_none(&self, t: &Ty, c: &str) -> String {
        if niche(t) { format!("(({c}).v == NULL)") } else { format!("(({c}).tag == 0u)") }
    }

    /// An optional of type `t` holding `x`.
    pub(crate) fn opt_some(&self, t: &Ty, x: &str) -> String {
        let ct = self.ctype(t);
        match t {
            Ty::Opt(inner) if niche(t) => format!("({ct}){{ .v = ({})fc_some_ptr({x}, FC_LOC) }}", self.ctype(inner)),
            _ => format!("({ct}){{ .tag = 1u, .v = {x} }}"),
        }
    }

    /// Optional `t`, of type `ty`, filled by `call`: a runtime function
    /// that writes the value through `&t.v` and returns whether it did.
    pub(crate) fn opt_fill(&self, ty: &Ty, t: &str, call: &str) -> String {
        if niche(ty) { format!("if (!({call})) {t}.v = NULL;") } else { format!("{t}.tag = ({call}) ? 1u : 0u;") }
    }

    pub(crate) fn ctype(&self, t: &Ty) -> String {
        match t {
            Ty::Int => "int64_t".into(),
            Ty::Fixed(f) => fixed_c(*f).into(),
            Ty::Float => "double".into(),
            Ty::Decimal(d) => if d.wide() { "fc_dec" } else { "int64_t" }.into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "FcStr *".into(),
            Ty::Array(_) => "FcArr *".into(),
            Ty::Map(..) => "FcMap *".into(),
            Ty::Handle(_) => "FcHandle *".into(),
            Ty::Block(_) => "FcBlock".into(),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_t", r.c),
            Ty::Opt(_) | Ty::Errs(_) | Ty::Fail(..) | Ty::Tuple(_) => format!("{}_t", self.anon(t)),
            Ty::Unit => "void".into(),
            Ty::Error | Ty::Fn(..) | Ty::Param(_) => unreachable!("{} reached codegen", t.name()),
        }
    }

    pub(crate) fn zero(&self, t: &Ty) -> String {
        match t {
            Ty::Int | Ty::Fixed(_) | Ty::Decimal(_) => "0".into(),
            Ty::Float => "0.0".into(),
            Ty::Bool => "false".into(),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_zero", r.c),
            Ty::Opt(_) | Ty::Errs(_) | Ty::Tuple(_) => format!("{}_zero", self.anon(t)),
            Ty::Block(_) => "(FcBlock){0}".into(),
            _ => "NULL".into(),
        }
    }

    pub(crate) fn is_secret(&self, t: &Ty) -> bool {
        if self.force_secret {
            // Every type the wiping code is written for (FASTC_FORCE_SECRET).
            return matches!(t, Ty::Record(_) | Ty::Sum(_) | Ty::Opt(_) | Ty::Tuple(_) | Ty::Errs(_) | Ty::Fail(..));
        }
        t.is_secret(&self.prog.types)
    }

    pub(crate) fn release(&self, t: &Ty, c: &str) -> String {
        match t {
            Ty::Str => format!("fc_str_release({c});"),
            Ty::Array(_) => format!("fc_arr_release({c});"),
            Ty::Map(..) => format!("fc_map_release({c});"),
            Ty::Handle(_) => format!("fc_handle_release({c});"),
            Ty::Record(r) | Ty::Sum(r) => {
                if self.is_secret(t) {
                    format!("{}_rel({c}); fc_wipe(&({c}), sizeof({c}));", r.c)
                } else {
                    format!("{}_rel({c});", r.c)
                }
            }
            Ty::Opt(_) | Ty::Errs(_) | Ty::Tuple(_) => {
                let n = self.anon(t);
                if self.is_secret(t) {
                    format!("{n}_rel({c}); fc_wipe(&({c}), sizeof({c}));")
                } else {
                    format!("{n}_rel({c});")
                }
            }
            // A formatting buffer still being filled (`pend_buf`).
            Ty::Unit => format!("fc_buf_drop(&{c});"),
            // A moved-out temporary or borrowed binding holding a `Secret[T]`:
            // wipe its stack slot without releasing refcounts.
            Ty::Error => format!("fc_wipe(&({c}), sizeof({c}));"),
            _ => unreachable!(),
        }
    }

    pub(crate) fn retain(&self, t: &Ty, c: &str) -> String {
        match t {
            Ty::Str => format!("fc_str_retain({c})"),
            Ty::Array(_) => format!("fc_arr_retain({c})"),
            Ty::Map(..) => format!("fc_map_retain({c})"),
            Ty::Handle(_) => format!("fc_handle_retain({c})"),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_ret({c})", r.c),
            Ty::Opt(_) | Ty::Errs(_) | Ty::Tuple(_) => format!("{}_ret({c})", self.anon(t)),
            _ => unreachable!(),
        }
    }

    pub(crate) fn compare(&self, op: Cmp, t: &Ty, a: &str, b: &str) -> String {
        let sym = match op {
            Cmp::Eq => "==",
            Cmp::Ne => "!=",
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
        };
        match t {
            Ty::Int | Ty::Fixed(_) | Ty::Decimal(_) | Ty::Bool => format!("(({a}) {sym} ({b}))"),
            Ty::Float => match op {
                Cmp::Eq | Cmp::Ne => format!("(({a}) {sym} ({b}))"),
                Cmp::Lt => format!("fc_flt({a}, {b}, FC_LOC)"),
                Cmp::Le => format!("fc_fle({a}, {b}, FC_LOC)"),
                Cmp::Gt => format!("fc_fgt({a}, {b}, FC_LOC)"),
                Cmp::Ge => format!("fc_fge({a}, {b}, FC_LOC)"),
            },
            Ty::Str => match op {
                Cmp::Eq => format!("fc_str_eq({a}, {b})"),
                Cmp::Ne => format!("(!fc_str_eq({a}, {b}))"),
                _ => format!("(fc_str_cmp({a}, {b}) {sym} 0)"),
            },
            Ty::Array(_) => match op {
                Cmp::Eq => format!("fc_arr_eq({a}, {b})"),
                _ => format!("(!fc_arr_eq({a}, {b}))"),
            },
            Ty::Map(..) => match op {
                Cmp::Eq => format!("fc_map_eq({a}, {b})"),
                _ => format!("(!fc_map_eq({a}, {b}))"),
            },
            Ty::Tuple(_) if !matches!(op, Cmp::Eq | Cmp::Ne) => format!("({}_cmp({a}, {b}, FC_LOC) {sym} 0)", self.anon(t)),
            Ty::Record(r) if !matches!(op, Cmp::Eq | Cmp::Ne) => format!("({}_cmp({a}, {b}, FC_LOC) {sym} 0)", r.c),
            Ty::Record(_) | Ty::Sum(_) | Ty::Opt(_) | Ty::Errs(_) | Ty::Tuple(_) => {
                let n = match t {
                    Ty::Record(r) | Ty::Sum(r) => r.c.clone(),
                    _ => self.anon(t),
                };
                match op {
                    Cmp::Eq => format!("{n}_eq({a}, {b})"),
                    _ => format!("(!{n}_eq({a}, {b}))"),
                }
            }
            _ => unreachable!(),
        }
    }
}

/// A record field's C name. The suffix keeps clear of C keywords and macros.
pub(crate) fn field_c(name: &str) -> String {
    format!("{name}_")
}

/// A C string literal; anything outside a conservative safe set is an octal escape.
pub(crate) fn c_str(s: &str) -> String {
    let mut out = String::from("\"");
    for b in s.bytes() {
        // `FC_LOC` stands for a source location in a generated line
        // (`Gen::line`), so the text never holds it: its `L` is escaped.
        let token = b == b'L' && out.ends_with("FC_");
        if !token && (b.is_ascii_alphanumeric() || b" ,.:;!#$%&'()*+-/<=>@[]^_`{|}~".contains(&b)) {
            out.push(b as char);
        } else {
            let _ = write!(out, "\\{:03o}", b);
        }
    }
    out.push('"');
    out
}

pub(crate) fn c_path(p: &str) -> String {
    let mut out = String::from("\"");
    for ch in p.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            // A newline would end the `#line` directive holding the path.
            c if c.is_ascii_control() => { let _ = write!(out, "\\{:03o}", c as u32); }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn c_float(v: f64) -> String {
    // C has no literal for these; `<math.h>`, which the runtime includes,
    // names them.
    if v.is_nan() {
        return "NAN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "INFINITY".into() } else { "(-INFINITY)".into() };
    }
    let s = format!("{v:?}");
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        format!("{s}.0")
    }
}

/// C names never collide because each kind has its own shape:
/// - locals: `{name}_{id}`, always ending in `_{digits}`;
/// - temporaries, string literals, array descriptors, key comparisons:
///   `t3`, `s0`, `ty1`, `kcmp0`, with no `_`;
/// - unnamed types: `opt0`, `errs1`, `res2`, with the kinds below (`opt0_t`,
///   `opt0_rel`), lowercase where type names are uppercase;
/// - functions, types and variants: `{name}_{kind}`, where the kind is a
///   fixed word (`fib_fn`, `Point_t`, `Point_ty`, `Point_zero`,
///   `Point_fields`, `Point_rel`, `Point_ret`, `Point_eq`, `Shape_variants`,
///   `Circle_new`, and `Circle_v` inside a sum's union), numbered for a
///   function's copies (`twice_fn2`). Two of these can only be equal if
///   the name and the kind both match, and type and variant names never
///   repeat.
pub(crate) fn fn_name(f: &HFn) -> String {
    match f.instance {
        0 => format!("{}_fn", f.name),
        n => format!("{}_fn{n}", f.name),
    }
}

pub(crate) fn local_name(f: &HFn, id: LocalId) -> String {
    // The names an `assert` binds have a `.`, which C doesn't take.
    format!("{}_{id}", f.locals[id].name.replace('.', "_"))
}

/// The C type of an exact-width integer.
pub(crate) fn fixed_c(f: Fixed) -> &'static str {
    match f {
        Fixed::I8 => "int8_t",
        Fixed::I16 => "int16_t",
        Fixed::I32 => "int32_t",
        Fixed::Byte => "uint8_t",
        Fixed::U16 => "uint16_t",
        Fixed::U32 => "uint32_t",
        Fixed::U64 => "uint64_t",
    }
}

/// The runtime's name for an integer type's checked operations:
/// `fc_add` for `int`, `fc_add_i32` for an `i32`.
pub(crate) fn int_suffix(t: &Ty) -> String {
    match t {
        Ty::Fixed(f) => format!("_{}", f.name()),
        _ => String::new(),
    }
}

/// An integer literal of type `t`.
pub(crate) fn int_lit(v: i64, t: &Ty) -> String {
    match t {
        // A `u64` past `int`'s range is held as a negative `i64`: written
        // unsigned, so C never sees a constant too large for its type.
        Ty::Fixed(Fixed::U64) => format!("UINT64_C({})", v as u64),
        Ty::Fixed(f) => format!("(({})INT64_C({v}))", fixed_c(*f)),
        // -9223372036854775808 isn't a C literal: its digits have no
        // signed type, so a compiler may read them as unsigned.
        _ if v == i64::MIN => "INT64_MIN".into(),
        _ => format!("INT64_C({v})"),
    }
}

/// `a op b` with `a` of type `t` and `b` of type `bt`, which differs from
/// `t` only for a shift's amount.
pub(crate) fn arith(op: Arith, t: &Ty, bt: &Ty, a: &str, b: &str) -> String {
    let n = int_suffix(t);
    let shift = |dir: &str| {
        let name = match t {
            Ty::Fixed(f) => f.name(),
            _ => "int",
        };
        let amount = match bt {
            Ty::Fixed(Fixed::U64) => format!("fc_shamt_u({b}, FC_LOC)"),
            _ => format!("(int64_t)({b})"),
        };
        format!("fc_{dir}_{name}({a}, {amount}, FC_LOC)")
    };
    let cast = |e: String| match t {
        Ty::Fixed(f) => format!("(({})({e}))", fixed_c(*f)),
        _ => format!("({e})"),
    };
    match op {
        Arith::IntAdd => format!("fc_add{n}({a}, {b}, FC_LOC)"),
        Arith::IntSub => format!("fc_sub{n}({a}, {b}, FC_LOC)"),
        Arith::IntMul => format!("fc_mul{n}({a}, {b}, FC_LOC)"),
        Arith::IntDiv => format!("fc_idiv{n}({a}, {b}, FC_LOC)"),
        Arith::IntMod => format!("fc_mod{n}({a}, {b}, FC_LOC)"),
        Arith::IntDivFloat => format!("((double)({a}) / (double)({b}))"),
        Arith::FloatAdd => format!("(({a}) + ({b}))"),
        Arith::FloatSub => format!("(({a}) - ({b}))"),
        Arith::FloatMul => format!("(({a}) * ({b}))"),
        Arith::FloatDiv => format!("(({a}) / ({b}))"),
        Arith::BitAnd => cast(format!("({a}) & ({b})")),
        Arith::BitOr => cast(format!("({a}) | ({b})")),
        Arith::BitXor => cast(format!("({a}) ^ ({b})")),
        Arith::Shl => shift("shl"),
        Arith::Shr => shift("shr"),
    }
}

/// Strips one pair of parentheses that wraps the whole expression, so
/// `if ((a) == (b))` doesn't trip clang's -Wparentheses-equality.
pub(crate) fn bare(c: &str) -> &str {
    let b = c.as_bytes();
    if b.first() != Some(&b'(') || b.last() != Some(&b')') {
        return c;
    }
    let mut depth = 0;
    for (i, &ch) in b.iter().enumerate() {
        match ch {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 && i != b.len() - 1 {
                    return c; // the first paren closes early: `(a) == (b)`
                }
            }
            _ => {}
        }
    }
    &c[1..c.len() - 1]
}

/// Whether `t` is a `T?` stored as T's pointer alone, NULL for none
/// (ADR 0080, L4): an optional string, array or map. Such a value is never
/// NULL when present.
pub(crate) fn niche(t: &Ty) -> bool {
    matches!(t, Ty::Opt(inner) if matches!(**inner, Ty::Str | Ty::Array(_) | Ty::Map(..)))
}

#[test]
fn floats_are_written_as_c_spells_them() {
    assert_eq!(c_float(2.0), "2.0");
    assert_eq!(c_float(0.25), "0.25");
    assert_eq!(c_float(1e300), "1e300");
    assert_eq!(c_float(f64::INFINITY), "INFINITY");
    assert_eq!(c_float(f64::NEG_INFINITY), "(-INFINITY)");
    assert_eq!(c_float(f64::NAN), "NAN");
}
