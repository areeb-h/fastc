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

/// A type's C name, as the C backend spells it.
fn c_ty(prog: &HProgram, t: NTy) -> String {
    match t {
        NTy::I64 => "int64_t".into(),
        NTy::Bool => "bool".into(),
        NTy::F64 => "double".into(),
        NTy::ArrI64 | NTy::ArrF64 | NTy::ArrBool | NTy::ArrStr | NTy::ArrRec(_) | NTy::ArrTup(_) | NTy::ArrNarrow(_) => "FcArr *".into(),
        NTy::Str => "FcStr *".into(),
        NTy::Rec(id) => format!("{}_t", rec_c(prog, id)),
        NTy::Res(index) => res_c(prog, index as usize),
        NTy::Tup(id) => format!("{}_t", tup_c(id)),
        NTy::Opt(t) => format!("struct nir_opt_{}", opt_name(t)),
        NTy::Map(..) => "FcMap *".into(),
    }
}

/// The stem of an optional's C struct, `struct nir_opt_i64` and so on.
fn opt_name(t: Scalar) -> &'static str {
    match t {
        Scalar::I64 => "i64",
        Scalar::F64 => "f64",
        Scalar::Bool => "bool",
        Scalar::Str => unreachable!("verified: no optional string"),
    }
}

/// The C type of what `prog.fns[index]` (which can fail) returns: the C
/// backend names it after the order it meets result types in, so it is
/// written as the type of a call (never evaluated) to the function,
/// declared earlier in the C backend's output.
fn res_c(prog: &HProgram, index: usize) -> String {
    format!("__typeof__({})", call_c(prog, index))
}

/// A call to `prog.fns[index]` with zero arguments, never evaluated: for
/// `__typeof__`, to name the C backend's types for what it returns.
fn call_c(prog: &HProgram, index: usize) -> String {
    let f = &prog.fns[index];
    let zeros: Vec<String> = f
        .params
        .iter()
        .map(|&p| match crate::lower::param_ty(prog, &f.locals[p].ty).expect("callable") {
            t @ (NTy::Rec(_) | NTy::Tup(_)) => format!("({}){{0}}", c_ty(prog, t)),
            _ => "0".to_owned(),
        })
        .collect();
    format!("{}({})", c_name(f), zeros.join(", "))
}

thread_local! {
    /// The C backend's names for the program [`to_c`] is writing, while
    /// it writes a function with tuples in it.
    static NAMES: std::cell::RefCell<Option<fastc_emit_c::Names>> = const { std::cell::RefCell::new(None) };
}

/// A tuple type's C stem, as the C backend names it (in the order it
/// meets tuple types): `tup0` for `tup0_t`, `tup0_ret`, `tup0_rel` and
/// `tup0_ty`.
fn tup_c(id: u32) -> String {
    let t = tup_ty(id).expect("verified");
    NAMES.with(|n| n.borrow().as_ref().and_then(|n| n.anon.get(&t).cloned())).expect("the C backend names every tuple type it meets")
}

/// The C backend's descriptor of an array type, for `fc_fmt`: `&ty0`
/// and so on, in the order it meets them. Records have one type each,
/// so at most one HIR type is the NIR type `t`.
fn arr_desc(prog: &HProgram, t: NTy) -> String {
    NAMES.with(|n| {
        let n = n.borrow();
        let mut found: Vec<&String> = n.as_ref().expect("set by to_c").descs.iter().filter(|(ty, _)| matches!(ty, fastc_check::hir::Ty::Array(_)) && nir_ty(prog, ty) == Some(t)).map(|(_, d)| d).collect();
        found.sort();
        found.first().map(|d| d.to_string()).expect("the C backend describes every array type it prints")
    })
}

/// The C backend's comparison of `sort_by` keys of type `t`: `kcmp0`
/// and so on, in the order it meets key types.
fn key_cmp(t: NTy) -> String {
    use fastc_check::hir::Ty;
    let ty = match t {
        NTy::I64 => Ty::Int,
        NTy::F64 => Ty::Float,
        NTy::Bool => Ty::Bool,
        NTy::Str => Ty::Str,
        NTy::Tup(id) => tup_ty(id).expect("verified"),
        _ => unreachable!("verified: a key type"),
    };
    NAMES.with(|n| n.borrow().as_ref().and_then(|n| n.key_cmps.get(&ty).cloned())).expect("the C backend compares every key type it sorts by")
}

/// A record's C stem: `P` for `P_t`, `P_ret`, `P_rel` and `P_ty`.
fn rec_c(prog: &HProgram, id: u32) -> &str {
    &prog.types[id as usize].c
}

/// A record field's C member name (`fastc_emit_c`'s `field_c`).
fn field_c(prog: &HProgram, id: u32, k: usize) -> String {
    format!("{}_", prog.types[id as usize].fields()[k].0)
}

/// The runtime's type descriptor for an element type.
fn desc(prog: &HProgram, t: NTy) -> String {
    match t {
        NTy::I64 => "&fc_t_int".into(),
        NTy::F64 => "&fc_t_float".into(),
        NTy::Bool => "&fc_t_bool".into(),
        NTy::Str => "&fc_t_str".into(),
        NTy::Rec(id) => format!("&{}_ty", rec_c(prog, id)),
        NTy::Tup(id) => format!("&{}_ty", tup_c(id)),
        _ => unreachable!("an element type"),
    }
}

/// An array type's element C type and descriptor, as stored: a narrowed
/// `[int]` holds smaller integers.
fn stored(prog: &HProgram, t: NTy) -> (String, String) {
    match t {
        NTy::ArrNarrow(n) => (n.c().0.to_owned(), n.c().1.to_owned()),
        t => {
            let e = t.elem().expect("an array");
            (c_ty(prog, e), desc(prog, e))
        }
    }
}

/// The C that takes a new reference to `v`, an owned value of type `t`
/// (a record copy whose string and array fields are retained).
fn retain(prog: &HProgram, t: NTy, v: &str) -> String {
    match t {
        NTy::Str => format!("fc_str_retain({v})"),
        NTy::Rec(id) => format!("{}_ret({v})", rec_c(prog, id)),
        NTy::Map(..) => format!("fc_map_retain({v})"),
        NTy::Tup(id) => format!("{}_ret({v})", tup_c(id)),
        t if t.is_arr() => format!("fc_arr_retain({v})"),
        _ => v.to_owned(),
    }
}

/// The C that ends a reference to `v`.
fn release(prog: &HProgram, t: NTy, v: &str) -> String {
    match t {
        NTy::Str => format!("fc_str_release({v})"),
        NTy::Rec(id) => format!("{}_rel({v})", rec_c(prog, id)),
        NTy::Map(..) => format!("fc_map_release({v})"),
        NTy::Tup(id) => format!("{}_rel({v})", tup_c(id)),
        t if t.is_arr() => format!("fc_arr_release({v})"),
        _ => "(void)0".to_owned(),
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
/// The C that formats pieces into the buffer `buf`, in order.
fn pieces_into(f: &NFn, prog: &HProgram, buf: &str, pieces: &[Piece]) -> String {
    let mut s = String::new();
    for p in pieces {
        match p {
            Piece::Lit(text) => {
                let _ = write!(s, "fc_buf_add(&{buf}, {}, {}); ", c_str(text), text.len());
            }
            Piece::Val(r, spec) => {
                let _ = write!(s, "{} ", fmt_into(prog, buf, *r, f.ty(*r), spec.as_ref()));
            }
            Piece::Call(index, args) => {
                let args: Vec<String> = args.iter().map(Reg::to_string).collect();
                let _ = write!(s, "(void){}__into(&{buf}{}{}); ", c_name(&prog.fns[*index]), if args.is_empty() { "" } else { ", " }, args.join(", "));
            }
        }
    }
    s
}

fn fmt_into(prog: &HProgram, buf: &str, r: Reg, t: NTy, spec: Option<&Spec>) -> String {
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
            let (ct, d) = match t {
                NTy::I64 => ("int64_t", "&fc_t_int"),
                NTy::F64 => ("double", "&fc_t_float"),
                NTy::Bool => ("bool", "&fc_t_bool"),
                NTy::Str => ("FcStr *", "&fc_t_str"),
                // An array, with the C backend's descriptor.
                _ => return format!("{{ FcArr *fv = {r}; fc_fmt(&{buf}, {}, &fv, {spec}); }}", arr_desc(prog, t)),
            };
            format!("{{ {ct} fv = {r}; fc_fmt(&{buf}, {d}, &fv, {spec}); }}")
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
    let arr_piece = |ps: &[Piece]| ps.iter().any(|p| matches!(p, Piece::Val(r, _) if f.ty(*r).is_arr()));
    let tuples = f.regs.iter().any(|t| matches!(t, NTy::Tup(_) | NTy::ArrTup(_) | NTy::Res(_)))
        || f.blocks.iter().flat_map(|b| &b.insts).any(|i| match &i.op {
            Op::ArrSortBy(..) => true,
            Op::Interp(ps) | Op::PrintLine(_, ps) => arr_piece(ps),
            _ => false,
        });
    if tuples {
        NAMES.with(|n| *n.borrow_mut() = Some(fastc_emit_c::names(prog)));
    }
    let s = function(f, prog);
    if tuples {
        NAMES.with(|n| *n.borrow_mut() = None);
    }
    s
}

fn function(f: &NFn, prog: &HProgram) -> String {
    let hf = &prog.fns[f.hir];
    let res = f.err.map(|_| res_c(prog, f.hir));
    let ret = match &res {
        Some(r) => r.clone(),
        None => f.ret.map_or("void".to_owned(), |t| c_ty(prog, t)),
    };
    let params: Vec<String> = f.params.iter().zip(&f.param_names).map(|(&p, n)| format!("{} {n}", c_ty(prog, f.ty(p)))).collect();
    let params = if params.is_empty() { "void".to_owned() } else { params.join(", ") };
    let mut s = String::new();
    let _ = writeln!(s, "{ret} {}({params}) {{", c_name(hf));
    for t in [Scalar::I64, Scalar::F64, Scalar::Bool] {
        if f.regs.contains(&NTy::Opt(t)) {
            let _ = writeln!(s, "    struct nir_opt_{} {{ bool some; {} v; }};", opt_name(t), c_ty(prog, t.ty()));
        }
    }
    // Every register starts at zero: the verifier proves each is assigned
    // before it is read, and this keeps a lowering bug from reading garbage.
    for (i, &t) in f.regs.iter().enumerate() {
        let zero = if matches!(t, NTy::Rec(_) | NTy::Res(_) | NTy::Opt(_) | NTy::Tup(_)) { "{0}" } else { "0" };
        let _ = writeln!(s, "    {} r{i} = {zero};", c_ty(prog, t));
    }
    for (&p, n) in f.params.iter().zip(&f.param_names) {
        let _ = writeln!(s, "    {p} = {n};");
    }
    let lits = literals(f);
    for (bi, b) in f.blocks.iter().enumerate() {
        let _ = writeln!(s, "b{bi}:;");
        for i in &b.insts {
            let rhs = op(f, i, prog, &lits);
            match i.dst {
                Some(d) => { let _ = writeln!(s, "    {d} = {rhs};"); }
                None => { let _ = writeln!(s, "    {rhs};"); }
            }
        }
        let t = match &b.term {
            Term::Jump(t) => format!("goto {t};"),
            Term::Branch(c, t, e) => format!("if ({c}) goto {t}; else goto {e};"),
            Term::Ret(Some(r)) => match &res {
                Some(rt) => format!("return ({rt}){{ .tag = 0u, .u.ok = {r} }};"),
                None => format!("return {r};"),
            },
            Term::Ret(None) => match &res {
                Some(rt) => format!("return ({rt}){{ .tag = 0u }};"),
                None => "return;".to_owned(),
            },
            Term::Unreachable => "__builtin_trap();".to_owned(),
            Term::Split(x, t, e) if matches!(f.ty(*x), NTy::Opt(_)) => format!("if ({x}.some) goto {t}; else goto {e};"),
            Term::Split(x, t, e) => format!("if ({x}.tag == 0u) goto {t}; else goto {e};"),
            Term::Fail(r, start, line) => format!(
                "fc_trace_{}(__FILE__, {line}); return ({}){{ .tag = 1u, .u.err = {r} }};",
                if *start { "start" } else { "push" },
                res.as_deref().expect("verified: the function can fail")
            ),
        };
        let _ = writeln!(s, "    {t}");
    }
    s.push_str("}\n");
    s
}

/// String registers that only ever hold a literal: every definition is a
/// literal, or a move or share of such a register. A literal is never
/// freed and taking or ending a reference to one does nothing, so the C
/// backend writes neither, and nor does this (a share is a copy, a
/// release nothing): the runtime's retain and release counts agree.
fn literals(f: &NFn) -> std::collections::HashSet<Reg> {
    let mut set: std::collections::HashSet<Reg> =
        (0..f.regs.len() as u32).map(Reg).filter(|&r| f.ty(r) == NTy::Str && !f.params.contains(&r)).collect();
    loop {
        let before = set.len();
        for i in f.blocks.iter().flat_map(|b| &b.insts) {
            let Some(d) = i.dst.filter(|d| set.contains(d)) else { continue };
            let lit = match &i.op {
                Op::Str(_) => true,
                Op::Move(a) | Op::ArrShare(a) => set.contains(a),
                _ => false,
            };
            if !lit {
                set.remove(&d);
            }
        }
        if set.len() == before {
            return set;
        }
    }
}

fn op(f: &NFn, inst: &Inst, prog: &HProgram, lits: &std::collections::HashSet<Reg>) -> String {
    let (op, line) = (&inst.op, inst.line);
    let at = format!("__FILE__, {line}");
    // The element type of an array register, and its C name.
    let el = |a: &Reg| f.ty(*a).elem().expect("an array");
    let et = |a: &Reg| stored(prog, f.ty(*a)).0;
    let map_val = |m: Reg| match f.ty(m) {
        NTy::Map(_, v) => v.ty(),
        _ => unreachable!("verified: a map"),
    };
    // Read in place: no new reference ([`crate::lend`]).
    let lent = |i: &Inst| i.dst.is_some_and(|d| f.lent.contains(&d));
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
        Op::FRound(r, a) => format!("{}({a})", r.c()),
        Op::IAbs(a) => format!("fc_iabs({a}, {at})"),
        // Each side once (they are registers), `a` when equal, as the C
        // backend's `min` and `max`.
        Op::MinMax(max, a, b) => {
            let take_b = match (f.ty(*a), max) {
                (NTy::F64, false) => format!("fc_flt({b}, {a}, {at})"),
                (NTy::F64, true) => format!("fc_fgt({b}, {a}, {at})"),
                (_, false) => format!("{b} < {a}"),
                (_, true) => format!("{b} > {a}"),
            };
            format!("({take_b} ? {b} : {a})")
        }
        Op::ArrSum(a) if el(a) == NTy::F64 => format!("fc_arr_sum_float({a})"),
        Op::ArrSum(a) => format!("fc_arr_sum_int({a}, {at})"),
        Op::ArrHas(a, x) => {
            let t = et(a);
            let e = format!("(({t} *){a}->data)[hi]");
            let eq = if el(a) == NTy::Str { format!("fc_str_eq({e}, {x})") } else { format!("{e} == {x}") };
            format!("({{ bool has = false; for (size_t hi = 0; hi < {a}->len; hi++) if ({eq}) {{ has = true; break; }} has; }})")
        }
        Op::ArrRepeat(a, n) => format!("fc_arr_repeat({a}, {n}, {at})"),
        Op::ArrTake(a, n) => format!("fc_arr_take({a}, {n}, {at})"),
        Op::ArrSlice(a, lo, Some(hi)) => format!("fc_arr_slice({a}, {lo}, {hi}, {at})"),
        Op::ArrSlice(a, lo, None) => format!("fc_arr_slice_from({a}, {lo}, {at})"),
        Op::Print(fd, a) => format!(
            "{{ FcBuf pb = {{0}}; pb.ptr = pb.small; pb.cap = sizeof pb.small; {} fc_out_line(&pb, {fd}); }}",
            fmt_into(prog, "pb", *a, f.ty(*a), None)
        ),
        Op::Str(text) => format!(
            "({{ static FcStrX lit = {{ {{ {{ -1 }}, {}, {} }}, 0, NULL }}; &lit.s; }})",
            text.len(),
            c_str(text)
        ),
        Op::Interp(pieces) => format!("({{ FcBuf ib = {{0}}; {}fc_buf_finish(&ib); }})", pieces_into(f, prog, "ib", pieces)),
        Op::PrintLine(fd, pieces) => format!(
            "{{ FcBuf pb = {{0}}; pb.ptr = pb.small; pb.cap = sizeof pb.small; {}fc_out_line(&pb, {fd}); }}",
            pieces_into(f, prog, "pb", pieces)
        ),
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
        // A string or record read from an array is a new reference.
        Op::ArrGet(a, i, from_end, c) => {
            let p = match c {
                Check::Proven(_) => i.to_string(),
                Check::Checked => format!("fc_idx({a}, {i}, {from_end}, {at})"),
            };
            let read = format!("(({} *){a}->data)[{p}]", et(a));
            if lent(inst) { read } else { retain(prog, el(a), &read) }
        }
        Op::ArrNew => format!("fc_arr_new({}, 0)", stored(prog, f.ty(inst.dst.expect("ArrNew has a result"))).1),
        Op::ArrNewCap(n) => format!("fc_arr_new({}, (usize){n})", stored(prog, f.ty(inst.dst.expect("ArrNewCap has a result"))).1),
        Op::ArrReserve(a, s, e, inclusive) => format!("fc_arr_reserve_range(&{a}, {s}, {e}, {inclusive})"),
        Op::ArrAppendFalse(a, s, e, inclusive) => format!("fc_arr_append_false(&{a}, {s}, {e}, {inclusive})"),
        Op::ArrPush(a, v) => format!("FC_ARR_PUSH(&{a}, {}, {v})", et(a)),
        // The order of the C backend's store: the check, then the copy. A
        // string or record stored replaces one the (now unshared) array
        // owned.
        Op::ArrSet(a, i, v, from_end, c) => {
            let p = match c {
                Check::Proven(_) => format!("(usize){i}"),
                Check::Checked => format!("fc_idx({a}, {i}, {from_end}, {at})"),
            };
            let t = et(a);
            if el(a).is_ref() {
                format!("{{ usize p = {p}; fc_arr_unique(&{a}); {t} *sd = ({t} *){a}->data; {t} old = sd[p]; sd[p] = {v}; {}; }}", release(prog, el(a), "old"))
            } else {
                format!("{{ usize p = {p}; fc_arr_unique(&{a}); (({t} *){a}->data)[p] = {v}; }}")
            }
        }
        Op::ArrSetField(a, i, k, v, from_end, c) => {
            let p = match c {
                Check::Proven(_) => format!("(usize){i}"),
                Check::Checked => format!("fc_idx({a}, {i}, {from_end}, {at})"),
            };
            let NTy::Rec(id) = el(a) else { unreachable!("verified") };
            let (t, ft) = (et(a), rec_fields(prog, id).expect("verified")[*k]);
            let m = format!("sd[p].{}", field_c(prog, id, *k));
            let store = if ft.is_ref() {
                format!("{} old = {m}; {m} = {v}; {};", c_ty(prog, ft), release(prog, ft, "old"))
            } else {
                format!("{m} = {v};")
            };
            format!("{{ usize p = {p}; fc_arr_unique(&{a}); {t} *sd = ({t} *){a}->data; {store} }}")
        }
        Op::MapEmpty | Op::MapNew => {
            let NTy::Map(k, v) = f.ty(inst.dst.expect("a map")) else { unreachable!("verified") };
            let (kd, vd) = (desc(prog, k.ty()), desc(prog, v.ty()));
            match &inst.op {
                Op::MapEmpty => format!("({{ static FcMap e = FC_MAP_EMPTY({kd}, {vd}); &e; }})"),
                _ => format!("fc_map_new({kd}, {vd})"),
            }
        }
        Op::MapSet(m, k, v) => format!("fc_map_set(&{m}, &{k}, &{v}, {at})"),
        Op::MapAt(m, k) => format!("(*({} *)fc_map_at(&{m}, &{k}, {at}))", c_ty(prog, map_val(*m))),
        Op::MapAccumulate(m, k, a, b) => format!("fc_map_accumulate_int(&{m}, &{k}, {a}, {b}, {at})"),
        Op::MapKey(m, k) => {
            let t = map_val(*m);
            let read = format!("(*({} const *)fc_map_get_or_panic({m}, &{k}, {at}))", c_ty(prog, t));
            if lent(inst) { read } else { retain(prog, t, &read) }
        }
        Op::MapGet(m, k) | Op::MapRemove(m, k) => {
            let t = Scalar::of(map_val(*m)).expect("verified");
            let call = match &inst.op {
                Op::MapGet(..) => format!("fc_map_get({m}, &{k}, &o.v)"),
                _ => format!("fc_map_remove(&{m}, &{k}, &o.v)"),
            };
            format!("({{ struct nir_opt_{} o = {{0}}; o.some = {call}; o; }})", opt_name(t))
        }
        Op::MapHas(m, k) => format!("fc_map_contains({m}, &{k})"),
        Op::MapLen(m) => format!("(int64_t){m}->len"),
        Op::MapList(m, values) => format!("fc_map_{}({m})", if *values { "values" } else { "keys" }),
        Op::StrNone => "NULL".to_owned(),
        // `fc_str_next_words` reads past the string from a position
        // beyond it (the others stop there), so it is clamped: a wrong
        // position gives wrong pieces, never a read outside.
        Op::StrNext(text, args, pos, piece) => {
            let call = text.next_piece().expect("verified");
            let clamp = if *text == TextOp::Words { format!(" if (p > {0}->len) p = {0}->len;", args[0]) } else { String::new() };
            let loc = if *text == TextOp::Split { format!(", {at}") } else { String::new() };
            let args: Vec<String> = args.iter().map(Reg::to_string).collect();
            format!("({{ usize p = (usize){pos};{clamp} bool more = {call}({}, &p, &{piece}{loc}); {pos} = (int64_t)p; more; }})", args.join(", "))
        }
        Op::StrPiece(p) if lent(inst) => p.to_string(),
        Op::StrPiece(p) => format!("fc_str_retain({p})"),
        Op::MapPairs(m) => {
            let t = f.ty(inst.dst.expect("MapPairs has a result")).elem().expect("verified");
            format!("fc_map_pairs({m}, {})", desc(prog, t))
        }
        // The runtime reads a key for every element: checked here, so
        // that rests on no lowering.
        Op::ArrSortBy(a, keys) => {
            let cmp = key_cmp(f.ty(*keys).elem().expect("verified"));
            format!("({{ if ({keys}->len != {a}->len) fc_panic({at}, \"sort_by: %zu keys for %zu values\", (size_t){keys}->len, (size_t){a}->len); fc_arr_sort_by({a}, {keys}, {cmp}, {at}); }})")
        }
        Op::ArrShare(a) if lits.contains(a) => a.to_string(),
        Op::ArrShare(a) => retain(prog, f.ty(*a), &a.to_string()),
        Op::Move(a) => a.to_string(),
        Op::Release(a) if lits.contains(a) || f.lent.contains(a) => "(void)0".to_owned(),
        Op::Release(a) => release(prog, f.ty(*a), &a.to_string()),
        Op::ToInt(a) => format!("({{ struct nir_opt_i64 o = {{0}}; o.some = fc_str_to_int({a}, &o.v); o; }})"),
        Op::TakeOk(x) if inst.dst.is_none() => format!("(void){x}"),
        Op::TakeOk(x) if matches!(f.ty(*x), NTy::Opt(_)) => format!("{x}.v"),
        Op::TakeOk(x) => format!("{x}.u.ok"),
        Op::TakeErr(x) => format!("{x}.u.err"),
        Op::RecNew(vals) => {
            let NTy::Rec(id) = f.ty(inst.dst.expect("RecNew has a result")) else { unreachable!("verified") };
            let inits: Vec<String> = vals.iter().enumerate().map(|(k, v)| format!(".{} = {v}", field_c(prog, id, k))).collect();
            format!("({}_t){{ {} }}", rec_c(prog, id), inits.join(", "))
        }
        Op::TupNew(vals) => {
            let t = f.ty(inst.dst.expect("TupNew has a result"));
            let inits: Vec<String> = vals.iter().enumerate().map(|(k, v)| format!(".f{k} = {v}")).collect();
            format!("({}){{ {} }}", c_ty(prog, t), inits.join(", "))
        }
        Op::TupGet(a, k) => {
            // Moved out: the tuple is taken apart whole (verified).
            format!("({a}).f{k}")
        }
        Op::Field(a, k) if matches!(f.ty(*a), NTy::Tup(_)) => {
            let t = f.ty(inst.dst.expect("Field has a result"));
            let read = format!("({a}).f{k}");
            if lent(inst) { read } else { retain(prog, t, &read) }
        }
        Op::Field(a, k) => {
            let NTy::Rec(id) = f.ty(*a) else { unreachable!("verified") };
            let t = rec_fields(prog, id).expect("verified")[*k];
            let read = format!("({a}).{}", field_c(prog, id, *k));
            if lent(inst) { read } else { retain(prog, t, &read) }
        }
        Op::SetField(a, k, v) => {
            let NTy::Rec(id) = f.ty(*a) else { unreachable!("verified") };
            let t = rec_fields(prog, id).expect("verified")[*k];
            let m = format!("({a}).{}", field_c(prog, id, *k));
            if t.is_ref() {
                format!("{{ {} old = {m}; {m} = {v}; {}; }}", c_ty(prog, t), release(prog, t, "old"))
            } else {
                format!("{m} = {v}")
            }
        }
    }
}
