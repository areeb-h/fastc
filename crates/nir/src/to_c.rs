//! NIR to C: one function definition, calling the same runtime checks as
//! the C backend (`fc_add`, `fc_idiv`, …) with the same lines, so panics
//! read the same.
//!
//! A proven arithmetic check is lowered to wrapping arithmetic on unsigned
//! values, never to an assumption the C compiler may exploit: a wrong fact
//! can give a wrong value, which the differential test sees, but no
//! undefined behaviour.
//!
//! A proven index ([`Rule::InBounds`]) is different: it becomes a plain
//! read, `data[i]`, and a wrong fact would read outside the array. Its
//! safety rests on [`crate::verify`] alone, which is why every such fact is
//! re-proved there and `tests/differential.rs` corrupts each part of it.
//! The same holds for a proven store and for [`Op::Release`], whose
//! placement [`crate::verify`] checks.

use crate::lower::c_name;
use crate::*;
use fastc_check::hir::HProgram;
use std::fmt::Write;

fn c_ty(t: NTy) -> &'static str {
    match t {
        NTy::I64 => "int64_t",
        NTy::Bool => "bool",
        NTy::F64 => "double",
        NTy::ArrI64 | NTy::ArrF64 | NTy::ArrBool | NTy::ArrStr => "FcArr *",
        NTy::Str => "FcStr *",
    }
}

/// The runtime's type descriptor for a scalar.
fn desc(t: NTy) -> &'static str {
    match t {
        NTy::I64 => "&fc_t_int",
        NTy::F64 => "&fc_t_float",
        NTy::Bool => "&fc_t_bool",
        NTy::Str => "&fc_t_str",
        _ => unreachable!("an element type"),
    }
}

/// A C string literal as the C backend writes one (`fastc_emit_c`'s
/// `c_str`): printable ASCII as is, every other byte in octal.
fn c_str(s: &str) -> String {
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

/// The C that appends register `r` (of type `t`) to buffer `buf`, with
/// the C backend's choice of call for each type and spec.
fn fmt_into(buf: &str, r: Reg, t: NTy, spec: Option<&Spec>) -> String {
    match (t, spec) {
        (NTy::Str, None) => format!("{{ FcStr *fs = {r}; fc_buf_add(&{buf}, fs->ptr, fs->len); }}"),
        (NTy::I64, None) => format!("fc_buf_int(&{buf}, {r});"),
        _ => {
            let spec = match spec {
                None => "NULL".to_owned(),
                Some(s) => format!(
                    "&(FcSpec){{ {}, {}, {} }}",
                    s.align.map(|c| format!("'{c}'")).unwrap_or_else(|| "0".into()),
                    s.width.map_or(-1, i64::from),
                    s.prec.map_or(-1, i64::from)
                ),
            };
            format!("{{ {} fv = {r}; fc_fmt(&{buf}, {}, &fv, {spec}); }}", c_ty(t), desc(t))
        }
    }
}

/// A float literal as the C backend writes it (`fastc_emit_c`'s
/// `c_float`): the shortest decimal that reads back as the same double.
fn c_float(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains(['.', 'e', 'E']) || s.contains("inf") || s.contains("NaN") { s } else { format!("{s}.0") }
}

/// The function's C definition, signature included, under the name the C
/// backend gives it.
pub fn to_c(f: &NFn, prog: &HProgram) -> String {
    let hf = &prog.fns[f.hir];
    let ret = f.ret.map_or("void", c_ty);
    let params: Vec<String> = f.params.iter().zip(&f.param_names).map(|(&p, n)| format!("{} {n}", c_ty(f.ty(p)))).collect();
    let params = if params.is_empty() { "void".to_owned() } else { params.join(", ") };
    let mut s = String::new();
    let _ = writeln!(s, "{ret} {}({params}) {{", c_name(hf));
    // Every register starts at zero: the verifier proves each is assigned
    // before it is read, and this keeps a lowering bug from reading garbage.
    for (i, &t) in f.regs.iter().enumerate() {
        let _ = writeln!(s, "    {} r{i} = 0;", c_ty(t));
    }
    for (&p, n) in f.params.iter().zip(&f.param_names) {
        let _ = writeln!(s, "    {p} = {n};");
    }
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(s, "b{bi}:;");
        for i in &b.insts {
            let rhs = op(f, i, prog);
            match i.dst {
                Some(d) => { let _ = writeln!(s, "    {d} = {rhs};"); }
                None => { let _ = writeln!(s, "    {rhs};"); }
            }
        }
        let t = match &b.term {
            Term::Jump(t) => format!("goto {t};"),
            Term::Branch(c, t, e) => format!("if ({c}) goto {t}; else goto {e};"),
            Term::Ret(Some(r)) => format!("return {r};"),
            Term::Ret(None) => "return;".to_owned(),
            Term::Unreachable => "__builtin_trap();".to_owned(),
        };
        let _ = writeln!(s, "    {t}");
    }
    s.push_str("}\n");
    s
}

fn op(f: &NFn, inst: &Inst, prog: &HProgram) -> String {
    let (op, line) = (&inst.op, inst.line);
    let at = format!("__FILE__, {line}");
    // The element type of an array register, as C.
    let et = |a: &Reg| c_ty(f.ty(*a).elem().expect("an array"));
    match op {
        Op::Float(v) => c_float(*v),
        Op::FBin(o, a, b) => {
            let o = match o { FOp::Add => "+", FOp::Sub => "-", FOp::Mul => "*", FOp::Div => "/" };
            format!("(({a}) {o} ({b}))")
        }
        Op::FNeg(a) => format!("(-({a}))"),
        Op::IntToFloat(a) => format!("((double)({a}))"),
        Op::FloatToInt(a) => format!("fc_to_int({a}, {at})"),
        Op::FAbs(a) => format!("fabs({a})"),
        Op::FSqrt(a) => format!("sqrt({a})"),
        Op::Print(fd, a) => format!(
            "{{ FcBuf pb = {{0}}; pb.ptr = pb.small; pb.cap = sizeof pb.small; {} fc_out_line(&pb, {fd}); }}",
            fmt_into("pb", *a, f.ty(*a), None)
        ),
        Op::Str(text) => format!(
            "({{ static FcStrX lit = {{ {{ {{ -1 }}, {}, {} }}, 0, NULL }}; &lit.s; }})",
            text.len(),
            c_str(text)
        ),
        Op::Interp(pieces) => {
            let mut s = String::from("({ FcBuf ib = {0}; ");
            for p in pieces {
                match p {
                    Piece::Lit(text) => {
                        let _ = write!(s, "fc_buf_add(&ib, {}, {}); ", c_str(text), text.len());
                    }
                    Piece::Val(r, spec) => {
                        let _ = write!(s, "{} ", fmt_into("ib", *r, f.ty(*r), spec.as_ref()));
                    }
                }
            }
            s.push_str("fc_buf_finish(&ib); })");
            s
        }
        Op::Text(t, args) => {
            let (name, loc) = t.c();
            let mut args: Vec<String> = args.iter().map(Reg::to_string).collect();
            if loc {
                args.push(at.clone());
            }
            format!("{name}({})", args.join(", "))
        }
        Op::Cmp(o, a, b) if f.ty(*a) == NTy::Str => match o {
            CmpOp::Eq => format!("fc_str_eq({a}, {b})"),
            CmpOp::Ne => format!("(!fc_str_eq({a}, {b}))"),
            _ => {
                let o = match o { CmpOp::Lt => "<", CmpOp::Le => "<=", CmpOp::Gt => ">", _ => ">=" };
                format!("(fc_str_cmp({a}, {b}) {o} 0)")
            }
        },
        Op::Cmp(o, a, b) if f.ty(*a) == NTy::F64 && !matches!(o, CmpOp::Eq | CmpOp::Ne) => {
            // An ordering comparison panics on NaN, as in the C backend.
            let name = match o { CmpOp::Lt => "flt", CmpOp::Le => "fle", CmpOp::Gt => "fgt", _ => "fge" };
            format!("fc_{name}({a}, {b}, {at})")
        }
        Op::Const(v) if *v == i64::MIN => "INT64_MIN".to_owned(),
        Op::Const(v) => format!("INT64_C({v})"),
        Op::Bool(b) => b.to_string(),
        Op::Copy(a) => a.to_string(),
        Op::Bin(o, a, b, c) => match (o, c) {
            (BinOp::Add, Check::Proven(_)) => format!("(int64_t)((uint64_t){a} + (uint64_t){b})"),
            (BinOp::Sub, Check::Proven(_)) => format!("(int64_t)((uint64_t){a} - (uint64_t){b})"),
            (BinOp::Mul, Check::Proven(_)) => format!("(int64_t)((uint64_t){a} * (uint64_t){b})"),
            (BinOp::Add, _) => format!("fc_add({a}, {b}, {at})"),
            (BinOp::Sub, _) => format!("fc_sub({a}, {b}, {at})"),
            (BinOp::Mul, _) => format!("fc_mul({a}, {b}, {at})"),
            // No rule proves these yet; a fact on them keeps the check.
            (BinOp::Div, _) => format!("fc_idiv({a}, {b}, {at})"),
            (BinOp::Mod, _) => format!("fc_mod({a}, {b}, {at})"),
            (BinOp::Shl, _) => format!("fc_shl_int({a}, {b}, {at})"),
            (BinOp::Shr, _) => format!("fc_shr_int({a}, {b}, {at})"),
            (BinOp::And, _) => format!("{a} & {b}"),
            (BinOp::Or, _) => format!("{a} | {b}"),
            (BinOp::Xor, _) => format!("{a} ^ {b}"),
        },
        Op::Neg(a, _) => format!("fc_neg({a}, {at})"),
        Op::BitNot(a) => format!("~{a}"),
        Op::Not(a) => format!("!{a}"),
        Op::Cmp(o, a, b) => {
            let o = match o { CmpOp::Eq => "==", CmpOp::Ne => "!=", CmpOp::Lt => "<", CmpOp::Le => "<=", CmpOp::Gt => ">", CmpOp::Ge => ">=" };
            format!("{a} {o} {b}")
        }
        Op::Call(index, args) => {
            let args: Vec<String> = args.iter().map(Reg::to_string).collect();
            format!("{}({})", c_name(&prog.fns[*index]), args.join(", "))
        }
        Op::PrintInt(fd, a) => format!("fc_out_int_line({a}, {fd})"),
        Op::ArrLen(a) => format!("(int64_t){a}->len"),
        // A string read from an array is a new reference.
        Op::ArrGet(a, i, _, Check::Proven(_)) if f.ty(*a) == NTy::ArrStr => format!("fc_str_retain(((FcStr **){a}->data)[{i}])"),
        Op::ArrGet(a, i, from_end, Check::Checked) if f.ty(*a) == NTy::ArrStr => {
            format!("fc_str_retain(((FcStr **){a}->data)[fc_idx({a}, {i}, {from_end}, {at})])")
        }
        Op::ArrGet(a, i, _, Check::Proven(_)) => format!("(({} *){a}->data)[{i}]", et(a)),
        Op::ArrGet(a, i, from_end, Check::Checked) => format!("(({} *){a}->data)[fc_idx({a}, {i}, {from_end}, {at})]", et(a)),
        Op::ArrNew => {
            let t = f.ty(inst.dst.expect("ArrNew has a result")).elem().expect("an array");
            format!("fc_arr_new({}, 0)", desc(t))
        }
        Op::ArrPush(a, v) => format!("FC_ARR_PUSH(&{a}, {}, {v})", et(a)),
        // The order of the C backend's store: the check, then the copy.
        // A string stored replaces one the (now unshared) array owned.
        Op::ArrSet(a, i, v, from_end, c) if f.ty(*a) == NTy::ArrStr => {
            let p = match c {
                Check::Proven(_) => format!("(usize){i}"),
                Check::Checked => format!("fc_idx({a}, {i}, {from_end}, {at})"),
            };
            format!("{{ usize p = {p}; fc_arr_unique(&{a}); FcStr **sd = (FcStr **){a}->data; FcStr *old = sd[p]; sd[p] = {v}; fc_str_release(old); }}")
        }
        Op::ArrSet(a, i, v, _, Check::Proven(_)) => format!("{{ fc_arr_unique(&{a}); (({} *){a}->data)[{i}] = {v}; }}", et(a)),
        Op::ArrSet(a, i, v, from_end, Check::Checked) => {
            format!("{{ usize p = fc_idx({a}, {i}, {from_end}, {at}); fc_arr_unique(&{a}); (({} *){a}->data)[p] = {v}; }}", et(a))
        }
        Op::ArrShare(a) if f.ty(*a) == NTy::Str => format!("fc_str_retain({a})"),
        Op::ArrShare(a) => format!("fc_arr_retain({a})"),
        Op::Move(a) => a.to_string(),
        Op::Release(a) if f.ty(*a) == NTy::Str => format!("fc_str_release({a})"),
        Op::Release(a) => format!("fc_arr_release({a})"),
    }
}
