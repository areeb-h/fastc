//! C text helpers: types, literals, operators.

use super::*;

impl Gen<'_> {
    pub(crate) fn ctype(&self, t: &Ty) -> String {
        match t {
            Ty::Int => "int64_t".into(),
            Ty::Float => "double".into(),
            Ty::Bool => "bool".into(),
            Ty::Str => "FcStr *".into(),
            Ty::Array(_) => "FcArr *".into(),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_t", r.name),
            Ty::Opt(_) | Ty::Errs(_) | Ty::Fail(..) => format!("{}_t", self.anon(t)),
            Ty::Unit => "void".into(),
            Ty::Error => unreachable!("error type reached codegen"),
        }
    }

    pub(crate) fn zero(&self, t: &Ty) -> String {
        match t {
            Ty::Int => "0".into(),
            Ty::Float => "0.0".into(),
            Ty::Bool => "false".into(),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_zero", r.name),
            Ty::Opt(_) | Ty::Errs(_) => format!("{}_zero", self.anon(t)),
            _ => "NULL".into(),
        }
    }

    pub(crate) fn release(&self, t: &Ty, c: &str) -> String {
        match t {
            Ty::Str => format!("fc_str_release({c});"),
            Ty::Array(_) => format!("fc_arr_release({c});"),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_rel({c});", r.name),
            Ty::Opt(_) | Ty::Errs(_) => format!("{}_rel({c});", self.anon(t)),
            _ => unreachable!(),
        }
    }

    pub(crate) fn retain(&self, t: &Ty, c: &str) -> String {
        match t {
            Ty::Str => format!("fc_str_retain({c})"),
            Ty::Array(_) => format!("fc_arr_retain({c})"),
            Ty::Record(r) | Ty::Sum(r) => format!("{}_ret({c})", r.name),
            Ty::Opt(_) | Ty::Errs(_) => format!("{}_ret({c})", self.anon(t)),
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
            Ty::Int | Ty::Bool => format!("(({a}) {sym} ({b}))"),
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
            Ty::Record(_) | Ty::Sum(_) | Ty::Opt(_) | Ty::Errs(_) => {
                let n = match t {
                    Ty::Record(r) | Ty::Sum(r) => r.name.clone(),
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
        if b.is_ascii_alphanumeric() || b" ,.:;!#$%&'()*+-/<=>@[]^_`{|}~".contains(&b) {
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
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn c_float(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains(['.', 'e', 'E']) || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

/// C names never collide because each kind has its own shape:
/// - locals: `{name}_{id}`, always ending in `_{digits}`;
/// - temporaries, string literals, array descriptors: `t3`, `s0`, `ty1`, with no `_`;
/// - unnamed types: `opt0`, `errs1`, `res2`, with the kinds below (`opt0_t`,
///   `opt0_rel`), lowercase where type names are uppercase;
/// - functions, types and variants: `{name}_{kind}`, where the kind is a
///   fixed word (`fib_fn`, `Point_t`, `Point_ty`, `Point_zero`,
///   `Point_fields`, `Point_rel`, `Point_ret`, `Point_eq`, `Shape_variants`,
///   `Circle_new`, and `Circle_v` inside a sum's union). Two of these can
///   only be equal if the name and the kind both match, and type and
///   variant names never repeat.
pub(crate) fn local_name(f: &HFn, id: LocalId) -> String {
    format!("{}_{id}", f.locals[id].name)
}

pub(crate) fn arith(op: Arith, a: &str, b: &str) -> String {
    match op {
        Arith::IntAdd => format!("fc_add({a}, {b}, FC_LOC)"),
        Arith::IntSub => format!("fc_sub({a}, {b}, FC_LOC)"),
        Arith::IntMul => format!("fc_mul({a}, {b}, FC_LOC)"),
        Arith::IntDiv => format!("fc_idiv({a}, {b}, FC_LOC)"),
        Arith::IntMod => format!("fc_mod({a}, {b}, FC_LOC)"),
        Arith::IntDivFloat => format!("((double)({a}) / (double)({b}))"),
        Arith::FloatAdd => format!("(({a}) + ({b}))"),
        Arith::FloatSub => format!("(({a}) - ({b}))"),
        Arith::FloatMul => format!("(({a}) * ({b}))"),
        Arith::FloatDiv => format!("(({a}) / ({b}))"),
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
