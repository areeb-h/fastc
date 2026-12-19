//! The verifier's rules for loops over a string's pieces
//! ([`Op::StrNone`], [`Op::StrNext`], [`Op::StrPiece`]), apart from
//! `verify.rs` to keep each file short.
//!
//! The piece register holds a string or none (C's `NULL`). Ownership is
//! checked in `verify.rs`: the piece is owned and live from `StrNone` to
//! its release, and `StrNext` changes it in place. [`guarded`] proves no
//! read of it sees none. The position needs no proof: the C clamps it
//! where the runtime would read past the string with a larger one.

use crate::verify::used;
use crate::*;

/// The type rules of the three operations.
pub(crate) fn types(f: &NFn, i: &Inst) -> Result<(), String> {
    let dst = i.dst.map(|d| f.ty(d));
    let want = |t: NTy| if dst == Some(t) { Ok(()) } else { Err(format!("result {dst:?}, expected {t:?}")) };
    match &i.op {
        Op::StrNone => want(NTy::Str),
        Op::StrNext(op, args, at, piece) => {
            if op.next_piece().is_none() {
                return Err(format!("{op:?} gives no pieces"));
            }
            let n = if *op == TextOp::Split { 2 } else { 1 };
            if args.len() != n || args.iter().any(|&a| f.ty(a) != NTy::Str) {
                return Err(format!("{op:?} of {args:?}"));
            }
            if f.ty(*at) != NTy::I64 || f.ty(*piece) != NTy::Str || args.contains(piece) || f.params.contains(piece) || f.params.contains(at) {
                return Err(format!("position {at} and piece {piece}"));
            }
            want(NTy::Bool)
        }
        Op::StrPiece(p) if f.ty(*p) == NTy::Str => want(NTy::Str),
        Op::StrPiece(p) => Err(format!("a piece of {:?}", f.ty(*p))),
        _ => unreachable!("only piece operations"),
    }
}

/// Every [`Op::StrPiece`] reads a piece that holds a string: the piece
/// register is only ever set by `StrNone` (and changed by `StrNext`),
/// and the read is in a block entered only from the true edge of a
/// branch on the last `StrNext` of that piece, with nothing touching
/// the piece before the read.
pub(crate) fn guarded(f: &NFn) -> Result<(), String> {
    let touches = |i: &Inst, p: Reg| i.dst == Some(p) || used(&i.op).contains(&p);
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let Op::StrPiece(p) = i.op else { continue };
            let at = format!("b{bi}[{ii}]");
            let fail = |why: &str| Err(format!("{at}: piece {p} {why}"));
            if f.blocks.iter().flat_map(|b| &b.insts).any(|d| d.dst == Some(p) && d.op != Op::StrNone) {
                return fail("set by something other than StrNone");
            }
            let preds: Vec<usize> = (0..f.blocks.len()).filter(|&h| succs(&f.blocks[h].term).contains(&(bi as u32))).collect();
            let [h] = preds[..] else { return fail("read in a block with other ways in") };
            let Term::Branch(c, yes, no) = f.blocks[h].term else { return fail("read after no branch") };
            if yes.0 as usize != bi || no.0 as usize == bi {
                return fail("read other than on the true edge");
            }
            let head = &f.blocks[h].insts;
            let Some(last) = head.iter().rposition(|x| touches(x, p)) else { return fail("never given") };
            if !matches!(head[last].op, Op::StrNext(.., q) if q == p) || head[last].dst != Some(c) || head[last + 1..].iter().any(|x| x.dst == Some(c)) {
                return fail("read after a branch on something other than its StrNext");
            }
            if b.insts[..ii].iter().any(|x| touches(x, p) && !matches!(x.op, Op::StrPiece(q) if q == p)) {
                return fail("changed before the read");
            }
        }
    }
    Ok(())
}

fn succs(t: &Term) -> Vec<u32> {
    match *t {
        Term::Jump(b) => vec![b.0],
        Term::Branch(_, a, b) | Term::Split(_, a, b) => vec![a.0, b.0],
        _ => vec![],
    }
}
