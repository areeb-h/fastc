//! The verifier's type rules for tuples ([`NTy::Tup`]) and the
//! operations giving arrays of them, `m.pairs()` and `sort_by` (whose
//! keys are often tuples), apart from `verify.rs` to keep each file
//! short. Ownership is checked there: [`Op::TupNew`] moves its values
//! in, as [`Op::RecNew`] does, [`Op::TupGet`] moves them out, and the
//! others read.

use crate::*;
use fastc_check::hir::HProgram;

/// A tuple type names a tuple type NIR has.
pub(crate) fn ty_ok(prog: &HProgram, t: NTy) -> Result<(), String> {
    match t {
        NTy::Tup(id) | NTy::ArrTup(id) if tup_fields(prog, id).is_none() => Err(format!("type {id} isn't a tuple NIR has")),
        _ => Ok(()),
    }
}

/// The type rules of [`Op::TupNew`], [`Op::TupGet`], [`Op::MapPairs`]
/// and [`Op::ArrSortBy`].
pub(crate) fn types(f: &NFn, prog: &HProgram, i: &Inst) -> Result<(), String> {
    let dst = i.dst.map(|d| f.ty(d));
    match &i.op {
        Op::TupNew(vals) => {
            let Some(NTy::Tup(id)) = dst else { return Err(format!("a new tuple in a {dst:?} register")) };
            let fields = tup_fields(prog, id).expect("checked with the registers");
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
            let NTy::Tup(id) = f.ty(*t) else { return Err(format!("{t} is {:?}, expected a tuple", f.ty(*t))) };
            let Some(&ft) = tup_fields(prog, id).expect("checked with the registers").get(*k) else { return Err(format!("no field {k}")) };
            if dst != Some(ft) {
                return Err(format!("result {dst:?}, expected {ft:?}"));
            }
            Ok(())
        }
        Op::MapPairs(m) => {
            let NTy::Map(k, v) = f.ty(*m) else { return Err(format!("{m} is {:?}, expected a map", f.ty(*m))) };
            let Some(NTy::ArrTup(id)) = dst else { return Err(format!("the pairs in a {dst:?} register")) };
            let fields = tup_fields(prog, id).expect("checked with the registers");
            if fields != [k.ty(), v.ty()] {
                return Err(format!("pairs of {fields:?} from a map of {k:?} to {v:?}"));
            }
            Ok(())
        }
        // The keys have a comparison the C backend writes (scalars and
        // tuples of them); their count is checked when the C runs.
        Op::ArrSortBy(a, keys) => {
            let t = f.ty(*a);
            if !t.is_arr() || matches!(t, NTy::ArrNarrow(_)) {
                return Err(format!("sorting {t:?}"));
            }
            let key = f.ty(*keys).elem().filter(|_| f.ty(*keys).is_arr());
            let ok = match key {
                Some(NTy::I64 | NTy::F64 | NTy::Bool | NTy::Str) => true,
                Some(NTy::Tup(id)) => tup_fields(prog, id).is_some_and(|fs| fs.iter().all(|t| matches!(t, NTy::I64 | NTy::F64 | NTy::Bool | NTy::Str))),
                _ => false,
            };
            if !ok || matches!(f.ty(*keys), NTy::ArrNarrow(_)) {
                return Err(format!("sort_by keys of type {:?}", f.ty(*keys)));
            }
            if dst != Some(t) {
                return Err(format!("result {dst:?}, expected {t:?}"));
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
            let NTy::Tup(id) = f.ty(t) else { continue };
            let n = tup_fields(prog, id).map_or(0, |fs| fs.len());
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
