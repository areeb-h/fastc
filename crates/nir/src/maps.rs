//! The verifier's type rules for maps ([`NTy::Map`]), apart from
//! `verify.rs` to keep each file short. Ownership is checked there with
//! the other operations: a map changed ([`Op::MapSet`], [`Op::MapAt`],
//! [`Op::MapAccumulate`], [`Op::MapRemove`]) must be owned and live, and
//! a string value set is moved in.

use crate::*;

/// A register's type is one NIR has: a map's key is an int or a string,
/// and an optional never holds a string (it would own it).
pub(crate) fn ty_ok(t: NTy) -> Result<(), String> {
    match t {
        NTy::Map(k, _) if !matches!(k, Scalar::I64 | Scalar::Str) => Err(format!("a map with {k:?} keys")),
        NTy::Opt(Scalar::Str) => Err("an optional string".into()),
        _ => Ok(()),
    }
}

/// The type rules of one map operation.
pub(crate) fn types(f: &NFn, i: &Inst) -> Result<(), String> {
    let ty = |r: Reg| f.ty(r);
    let want = |t: Option<NTy>| if i.dst.map(ty) == t { Ok(()) } else { Err(format!("result {:?}, expected {t:?}", i.dst.map(ty))) };
    // A map register's key and value types, and the key register's type.
    let map = |m: Reg| match ty(m) {
        NTy::Map(k, v) => Ok((k.ty(), v.ty())),
        t => Err(format!("{m} is {t:?}, expected a map")),
    };
    let keyed = |m: Reg, k: Reg| -> Result<NTy, String> {
        let (kt, vt) = map(m)?;
        if ty(k) != kt {
            return Err(format!("key {k} is {:?}, the map's keys {kt:?}", ty(k)));
        }
        Ok(vt)
    };
    match &i.op {
        Op::MapEmpty | Op::MapNew => match i.dst.map(ty) {
            Some(NTy::Map(..)) => Ok(()),
            t => Err(format!("a new map in a {t:?} register")),
        },
        Op::MapSet(m, k, v) => {
            let vt = keyed(*m, *k)?;
            if ty(*v) != vt {
                return Err(format!("value {v} is {:?}, the map's values {vt:?}", ty(*v)));
            }
            want(None)
        }
        Op::MapAt(m, k) => {
            let vt = keyed(*m, *k)?;
            if vt.is_ref() {
                return Err("changing a string in place".into());
            }
            want(Some(vt))
        }
        Op::MapAccumulate(m, k, a, b) => {
            if keyed(*m, *k)? != NTy::I64 || ty(*a) != NTy::I64 || ty(*b) != NTy::I64 {
                return Err("accumulating other than ints".into());
            }
            want(None)
        }
        Op::MapKey(m, k) => {
            let vt = keyed(*m, *k)?;
            want(Some(vt))
        }
        Op::MapGet(m, k) | Op::MapRemove(m, k) => {
            let vt = keyed(*m, *k)?;
            let Some(s) = Scalar::of(vt).filter(|s| *s != Scalar::Str) else { return Err(format!("an optional {vt:?}")) };
            want(Some(NTy::Opt(s)))
        }
        Op::MapHas(m, k) => {
            keyed(*m, *k)?;
            want(Some(NTy::Bool))
        }
        Op::MapLen(m) => {
            map(*m)?;
            want(Some(NTy::I64))
        }
        Op::MapList(m, values) => {
            let (kt, vt) = map(*m)?;
            want((if *values { vt } else { kt }).array_of())
        }
        _ => unreachable!("only map operations"),
    }
}
