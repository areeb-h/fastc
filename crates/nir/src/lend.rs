//! Lent registers: strings, arrays and records read in place.
//!
//! [`Op::ArrGet`], [`Op::Field`], [`Op::MapKey`] and [`Op::StrPiece`]
//! give a new owned reference: the C takes one (a retain) and the
//! register's [`Op::Release`] ends it. The C
//! backend reads in place instead, with neither, wherever nothing could
//! end the reference read from while the value is held. So does this, for
//! the registers [`lent`] chooses and [`check`] re-proves (called by
//! [`crate::verify`]). The IR doesn't change, and ownership is checked as
//! if each were owned; only the C leaves out the retain and the release,
//! so the runtime's retain and release counts are the C backend's.
//!
//! A register `x` is lent when:
//!
//! - every definition of `x` is an `ArrGet`, `Field`, `MapKey` or
//!   `StrPiece` of one source register `s`, the same each time;
//! - `x` is only read: never moved, stored into an array or record,
//!   returned, failed with, or changed (the C would change the source's
//!   value in place, since no count says it is shared);
//! - while `x` holds a value (from a definition to its release), nothing
//!   changes, moves, stores or assigns any register of its chain (`s`,
//!   the source of `s` if `s` is lent, and so on down to a register that
//!   isn't lent), and nothing releases one that isn't lent. A lent
//!   register's release does nothing, so the value at the end of the
//!   chain, which holds the storage, is the one that must stay.

use crate::verify::used;
use crate::*;
use std::collections::BTreeSet;

/// The register an `ArrGet`, `Field`, `MapKey` or `StrPiece` reads from.
fn source(op: &Op) -> Option<Reg> {
    match op {
        Op::ArrGet(a, ..) | Op::Field(a, _) | Op::MapKey(a, _) | Op::StrPiece(a) => Some(*a),
        _ => None,
    }
}

/// The registers an operation moves out (stores, moves) or changes.
fn taken_or_changed(op: &Op) -> Vec<Reg> {
    match op {
        Op::Move(a) | Op::TakeOk(a) | Op::TakeErr(a) | Op::TupGet(a, _) => vec![*a],
        Op::ArrPush(a, v) | Op::ArrSet(a, _, v, ..) | Op::ArrSetField(a, _, _, v, ..) | Op::SetField(a, _, v) | Op::MapSet(a, _, v) => vec![*a, *v],
        Op::MapAt(a, _) | Op::MapAccumulate(a, ..) | Op::MapRemove(a, _) => vec![*a],
        Op::ArrReserve(a, ..) | Op::ArrAppendFalse(a, ..) => vec![*a],
        Op::RecNew(vals) | Op::TupNew(vals) => vals.clone(),
        Op::StrNext(_, _, _, piece) => vec![*piece],
        _ => vec![],
    }
}

/// The source of `x`, if every definition of it reads the same one.
fn source_of(f: &NFn, x: Reg) -> Option<Reg> {
    let mut s = None;
    for i in f.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.dst == Some(x)) {
        let here = source(&i.op)?;
        if here == x || s.is_some_and(|s| s != here) {
            return None;
        }
        s = Some(here);
    }
    s
}

/// Whether `x` passes, given that the registers in `set` are lent.
fn passes(f: &NFn, x: Reg, set: &BTreeSet<Reg>) -> Result<(), String> {
    if !f.ty(x).is_ref() || f.params.contains(&x) {
        return Err(format!("{x} isn't an owned reference"));
    }
    let Some(s) = source_of(f, x) else { return Err(format!("{x} isn't always read from one register")) };
    // The chain down to the register that holds the storage.
    let mut chain = vec![s];
    while let Some(&last) = chain.last().filter(|r| set.contains(r)) {
        match source_of(f, last) {
            Some(next) if !chain.contains(&next) && next != x => chain.push(next),
            _ => return Err(format!("{x}'s chain through {last} has no end")),
        }
    }
    for b in &f.blocks {
        if let Term::Ret(Some(r)) | Term::Fail(r, ..) = b.term {
            if r == x {
                return Err(format!("{x} is returned"));
            }
        }
        for i in &b.insts {
            if taken_or_changed(&i.op).contains(&x) {
                return Err(format!("{x} is moved, stored or changed by {:?}", i.op));
            }
        }
    }
    // Forward over blocks: whether x holds a value at each block's entry
    // (the same on every edge, as ownership already proved).
    let n = f.blocks.len();
    let mut ins: Vec<Option<bool>> = vec![None; n];
    ins[0] = Some(false);
    let mut work = vec![0usize];
    while let Some(b) = work.pop() {
        let mut live = ins[b].expect("queued with its entry");
        for i in &f.blocks[b].insts {
            if live {
                for &c in &chain {
                    let lent_release = matches!(i.op, Op::Release(r) if r == c && set.contains(&c));
                    let ended = matches!(i.op, Op::Release(r) if r == c) && !lent_release;
                    if i.dst == Some(c) || ended || taken_or_changed(&i.op).contains(&c) {
                        return Err(format!("{c}, which {x} is read from, changes or ends while {x} holds a value ({:?})", i.op));
                    }
                }
            }
            if i.dst == Some(x) {
                live = true;
            }
            if i.op == Op::Release(x) {
                live = false;
            }
            debug_assert!(!(live && used(&i.op).contains(&x) && matches!(i.op, Op::Move(_))));
        }
        for succ in f.succs(Block(b as u32)) {
            let s = succ.0 as usize;
            match ins[s] {
                None => {
                    ins[s] = Some(live);
                    work.push(s);
                }
                Some(have) if have != live => return Err(format!("{x} holds a value on one edge into b{s} and not another")),
                Some(_) => {}
            }
        }
    }
    Ok(())
}

/// The registers to read in place: every candidate that passes, as a
/// fixpoint (a register whose chain goes through one that fails is tried
/// again without it).
pub fn lent(f: &NFn) -> Vec<Reg> {
    let mut set: BTreeSet<Reg> = (0..f.regs.len() as u32).map(Reg).filter(|&x| f.ty(x).is_ref() && source_of(f, x).is_some()).collect();
    loop {
        let failing: Vec<Reg> = set.iter().copied().filter(|&x| passes(f, x, &set).is_err()).collect();
        if failing.is_empty() {
            return set.into_iter().collect();
        }
        for x in failing {
            set.remove(&x);
        }
    }
}

/// Re-proves every register `f.lent` names.
pub fn check(f: &NFn) -> Result<(), String> {
    let set: BTreeSet<Reg> = f.lent.iter().copied().collect();
    for &x in &f.lent {
        passes(f, x, &set)?;
    }
    Ok(())
}
