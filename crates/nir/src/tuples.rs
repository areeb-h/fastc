//! The verifier's type rules for tuples crossing a call ([`NTy::Tup`]),
//! apart from `verify.rs` to keep each file short. Ownership is checked
//! there: [`Op::TupNew`] moves its values in, as [`Op::RecNew`] does, and
//! [`Op::TupGet`] reads, as [`Op::Field`] does.

use crate::*;
use fastc_check::hir::HProgram;

/// A tuple type names a function returning a tuple NIR has.
pub(crate) fn ty_ok(prog: &HProgram, t: NTy) -> Result<(), String> {
    match t {
        NTy::Tup(index) if tup_fields(prog, index).is_none() => Err(format!("function {index} doesn't return a tuple NIR has")),
        _ => Ok(()),
    }
}

/// The type rules of [`Op::TupNew`] and [`Op::TupGet`].
pub(crate) fn types(f: &NFn, prog: &HProgram, i: &Inst) -> Result<(), String> {
    let dst = i.dst.map(|d| f.ty(d));
    match &i.op {
        Op::TupNew(vals) => {
            let Some(NTy::Tup(index)) = dst else { return Err(format!("a new tuple in a {dst:?} register")) };
            let fields = tup_fields(prog, index).expect("checked with the registers");
            let got: Vec<NTy> = vals.iter().map(|&v| f.ty(v)).collect();
            if got != fields {
                return Err(format!("the tuple's fields are {fields:?}, given {got:?}"));
            }
            if vals.iter().enumerate().any(|(k, v)| f.ty(*v).is_ref() && vals[..k].contains(v)) {
                return Err("one value moved into a tuple twice".into());
            }
            Ok(())
        }
        Op::TupGet(t, k) => {
            let NTy::Tup(index) = f.ty(*t) else { return Err(format!("{t} is {:?}, expected a tuple", f.ty(*t))) };
            let Some(&ft) = tup_fields(prog, index).expect("checked with the registers").get(*k) else { return Err(format!("no field {k}")) };
            if dst != Some(ft) {
                return Err(format!("result {dst:?}, expected {ft:?}"));
            }
            Ok(())
        }
        _ => unreachable!("only tuple operations"),
    }
}

/// Every tuple taken apart is taken whole: each [`Op::TupGet`] of field
/// `k` follows one of field `k - 1` of the same tuple (or is field 0),
/// and is followed by one of field `k + 1` (or is the last field). With
/// the ownership rule, which ends the tuple at the end of the run and
/// refuses any later use, each field is moved out exactly once.
pub(crate) fn whole(f: &NFn, prog: &HProgram) -> Result<(), String> {
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let Op::TupGet(t, k) = i.op else { continue };
            let NTy::Tup(index) = f.ty(t) else { continue };
            let n = tup_fields(prog, index).map_or(0, |fs| fs.len());
            let get = |j: Option<usize>| j.and_then(|j| b.insts.get(j)).map(|x| &x.op);
            let before = k == 0 || matches!(get(ii.checked_sub(1)), Some(Op::TupGet(u, j)) if *u == t && j + 1 == k);
            let after = k + 1 == n || matches!(get(Some(ii + 1)), Some(Op::TupGet(u, j)) if *u == t && *j == k + 1);
            if !before || !after {
                return Err(format!("b{bi}[{ii}]: {t}'s field {k} taken other than in one run of every field in order"));
            }
        }
    }
    Ok(())
}
