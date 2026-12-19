//! What each operation reads, apart from `verify.rs` to keep each file
//! short: the verifier's definite assignment and ownership rules, and
//! [`crate::lend`], read it.

use crate::*;

/// Registers an operation reads.
pub fn used(op: &Op) -> Vec<Reg> {
    match op {
        Op::Const(_) | Op::Bool(_) | Op::Float(_) | Op::ArrNew | Op::Str(_) => vec![],
        Op::ArrNewCap(n) => vec![*n],
        Op::Interp(pieces) | Op::PrintLine(_, pieces) => pieces
            .iter()
            .flat_map(|p| match p {
                Piece::Val(r, _) => vec![*r],
                Piece::Call(_, args) => args.clone(),
                Piece::Lit(_) => vec![],
            })
            .collect(),
        Op::Text(_, args) => args.clone(),
        Op::Copy(a) | Op::Neg(a, _) | Op::BitNot(a) | Op::Not(a) | Op::PrintInt(_, a) | Op::Print(_, a) => vec![*a],
        Op::FNeg(a) | Op::FAbs(a) | Op::FSqrt(a) | Op::IntToFloat(a) | Op::FloatToInt(a) => vec![*a],
        Op::FBin(_, a, b) => vec![*a, *b],
        Op::FRound(_, a) | Op::IAbs(a) | Op::ArrSum(a) => vec![*a],
        Op::MinMax(_, a, b) | Op::ArrHas(a, b) | Op::ArrRepeat(a, b) | Op::ArrTake(a, b) => vec![*a, *b],
        Op::ArrSlice(a, lo, hi) => [Some(*a), Some(*lo), *hi].into_iter().flatten().collect(),
        Op::ArrShare(a) | Op::Move(a) | Op::Release(a) => vec![*a],
        Op::ArrPush(a, v) => vec![*a, *v],
        Op::ArrReserve(a, s, e, _) | Op::ArrAppendFalse(a, s, e, _) => vec![*a, *s, *e],
        Op::ArrSet(a, i, v, _, _) => vec![*a, *i, *v],
        Op::RecNew(vals) | Op::TupNew(vals) => vals.clone(),
        Op::TupGet(a, _) => vec![*a],
        Op::ToInt(a) | Op::TakeOk(a) | Op::TakeErr(a) => vec![*a],
        Op::Field(a, _) => vec![*a],
        Op::SetField(a, _, v) => vec![*a, *v],
        Op::ArrSetField(a, i, _, v, _, _) => vec![*a, *i, *v],
        Op::MapEmpty | Op::MapNew => vec![],
        Op::MapSet(m, k, v) => vec![*m, *k, *v],
        Op::MapAccumulate(m, k, a, b) => vec![*m, *k, *a, *b],
        Op::MapAt(m, k) | Op::MapKey(m, k) | Op::MapGet(m, k) | Op::MapHas(m, k) | Op::MapRemove(m, k) => vec![*m, *k],
        Op::MapLen(m) | Op::MapList(m, _) | Op::MapPairs(m) => vec![*m],
        Op::ArrSortBy(a, keys) => vec![*a, *keys],
        Op::StrNone => vec![],
        Op::StrNext(_, args, at, piece) => args.iter().copied().chain([*at, *piece]).collect(),
        Op::StrPiece(p) => vec![*p],
        Op::Bin(_, a, b, _) | Op::Cmp(_, a, b) => vec![*a, *b],
        Op::Call(_, args) => args.clone(),
        Op::ArrLen(a) => vec![*a],
        Op::ArrGet(a, i, _, _) => vec![*a, *i],
    }
}
