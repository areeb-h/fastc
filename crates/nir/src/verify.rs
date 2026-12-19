//! The NIR verifier: everything a later stage relies on, checked on the
//! IR alone. Types, block structure, call signatures, definite
//! assignment, ownership of arrays, and each [`Check::Proven`] fact
//! re-proved from its rule.

use crate::*;
use fastc_check::hir::HProgram;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError(pub String);

type R = Result<(), VerifyError>;

fn bad(why: impl Into<String>) -> R {
    Err(VerifyError(why.into()))
}

pub fn verify(f: &NFn, prog: &HProgram) -> R {
    let n = f.blocks.len();
    if n == 0 {
        return bad("no blocks");
    }
    let reg_ok = |r: Reg| (r.0 as usize) < f.regs.len();
    let block_ok = |b: Block| (b.0 as usize) < n;
    for &p in &f.params {
        if !reg_ok(p) {
            return bad(format!("parameter {p} out of range"));
        }
    }
    // A record type names a record NIR has; a result type, a function
    // NIR can call that can fail.
    for (r, t) in f.regs.iter().enumerate() {
        if let NTy::Rec(id) | NTy::ArrRec(id) = *t {
            if rec_fields(prog, id).is_none() {
                return bad(format!("r{r}: type {id} isn't a record NIR has"));
            }
        }
        crate::maps::ty_ok(*t).and_then(|()| crate::tuples::ty_ok(prog, *t)).map_err(|e| VerifyError(format!("r{r}: {e}")))?;
        if let NTy::Res(index) = *t {
            let ok = prog.fns.get(index as usize).is_some_and(|c| crate::lower::callable(prog, index as usize) && c.errs.is_some());
            if !ok {
                return bad(format!("r{r}: function {index} isn't one NIR calls that can fail"));
            }
        }
    }
    if let Some(e) = f.err {
        if !matches!(e, NTy::Rec(_)) || crate::lower::err_ty(prog, &prog.fns[f.hir]) != Some(Some(e)) {
            return bad(format!("the function fails with {e:?}, not its one record error type"));
        }
    }
    // Types and shapes, instruction by instruction.
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let at = format!("b{bi}[{ii}]");
            let regs = used(&i.op).into_iter().chain(i.dst);
            if let Some(r) = regs.clone().find(|&r| !reg_ok(r)) {
                return bad(format!("{at}: register {r} out of range"));
            }
            let ty = |r: Reg| f.ty(r);
            let want_dst = |t: Option<NTy>| -> R {
                if i.dst.map(ty) == t { Ok(()) } else { bad(format!("{at}: result {:?}, expected {t:?}", i.dst.map(ty))) }
            };
            let all = |rs: &[Reg], t: NTy| -> R {
                match rs.iter().find(|&&r| ty(r) != t) {
                    Some(r) => bad(format!("{at}: {r} is {:?}, expected {t:?}", ty(*r))),
                    None => Ok(()),
                }
            };
            // An array register; its element type.
            let arr = |r: Reg| -> Result<NTy, VerifyError> {
                ty(r).elem().ok_or_else(|| VerifyError(format!("{at}: {r} is {:?}, expected an array", ty(r))))
            };
            let counted = |r: Reg| -> R {
                if ty(r).is_ref() && !matches!(ty(r), NTy::Res(_)) { Ok(()) } else { bad(format!("{at}: {r} is {:?}, expected an array, a string or a record", ty(r))) }
            };
            match &i.op {
                Op::Const(_) => want_dst(Some(NTy::I64))?,
                Op::Bool(_) => want_dst(Some(NTy::Bool))?,
                Op::Float(_) => want_dst(Some(NTy::F64))?,
                Op::FBin(_, a, b) => {
                    all(&[*a, *b], NTy::F64)?;
                    want_dst(Some(NTy::F64))?;
                }
                Op::FNeg(a) | Op::FAbs(a) | Op::FSqrt(a) => {
                    all(&[*a], NTy::F64)?;
                    want_dst(Some(NTy::F64))?;
                }
                Op::FRound(_, a) => {
                    all(&[*a], NTy::F64)?;
                    want_dst(Some(NTy::F64))?;
                }
                Op::IAbs(a) => {
                    all(&[*a], NTy::I64)?;
                    want_dst(Some(NTy::I64))?;
                }
                Op::MinMax(_, a, b) => {
                    if !matches!(ty(*a), NTy::I64 | NTy::F64) {
                        return bad(format!("{at}: min or max of {:?}", ty(*a)));
                    }
                    all(&[*b], ty(*a))?;
                    want_dst(Some(ty(*a)))?;
                }
                Op::ArrSum(a) => {
                    let e = arr(*a)?;
                    if !matches!(e, NTy::I64 | NTy::F64) {
                        return bad(format!("{at}: the sum of an array of {e:?}"));
                    }
                    want_dst(Some(e))?;
                }
                Op::ArrHas(a, x) => {
                    let e = arr(*a)?;
                    if !matches!(e, NTy::I64 | NTy::F64 | NTy::Bool | NTy::Str) {
                        return bad(format!("{at}: contains on an array of {e:?}"));
                    }
                    all(&[*x], e)?;
                    want_dst(Some(NTy::Bool))?;
                }
                Op::ArrRepeat(a, n) | Op::ArrTake(a, n) => {
                    arr(*a)?;
                    all(&[*n], NTy::I64)?;
                    want_dst(Some(ty(*a)))?;
                }
                Op::ArrSlice(a, lo, hi) => {
                    arr(*a)?;
                    all(&[*lo], NTy::I64)?;
                    all(&hi.iter().copied().collect::<Vec<_>>(), NTy::I64)?;
                    want_dst(Some(ty(*a)))?;
                }
                Op::IntToFloat(a) => {
                    all(&[*a], NTy::I64)?;
                    want_dst(Some(NTy::F64))?;
                }
                Op::FloatToInt(a) => {
                    all(&[*a], NTy::F64)?;
                    want_dst(Some(NTy::I64))?;
                }
                Op::Str(_) => want_dst(Some(NTy::Str))?,
                Op::Interp(pieces) | Op::PrintLine(_, pieces) => {
                    if let Op::PrintLine(fd, _) = &i.op {
                        if !matches!(fd, 1 | 2) {
                            return bad(format!("{at}: print to fd {fd}"));
                        }
                    }
                    for p in pieces {
                        match p {
                            Piece::Val(r, _) if !matches!(ty(*r), NTy::I64 | NTy::F64 | NTy::Bool | NTy::Str) => {
                                return bad(format!("{at}: interpolating {:?}", ty(*r)));
                            }
                            Piece::Call(index, args) => {
                                let Some(callee) = prog.fns.get(*index) else { return bad(format!("{at}: no function {index}")) };
                                let writes = crate::lower::callable(prog, *index)
                                    && callee.errs.is_none()
                                    && callee.ret == fastc_check::hir::Ty::Str
                                    && fastc_emit_c::writer_functions(prog).contains(index);
                                if !writes {
                                    return bad(format!("{at}: `{}` has no `__into` version to write through", callee.name));
                                }
                                let params: Vec<NTy> = callee.params.iter().map(|&p| crate::lower::param_ty(prog, &callee.locals[p].ty).unwrap()).collect();
                                let got: Vec<NTy> = args.iter().map(|&a| ty(a)).collect();
                                if params != got {
                                    return bad(format!("{at}: `{}` takes {params:?}, given {got:?}", callee.name));
                                }
                            }
                            _ => {}
                        }
                    }
                    want_dst(if matches!(i.op, Op::PrintLine(..)) { None } else { Some(NTy::Str) })?;
                }
                Op::Text(t, args) => {
                    let Some((params, result)) = text_sig(*t) else { return bad(format!("{at}: string method {t:?} isn't in NIR")) };
                    let got: Vec<NTy> = args.iter().map(|&a| ty(a)).collect();
                    if got != params {
                        return bad(format!("{at}: {t:?} takes {params:?}, given {got:?}"));
                    }
                    want_dst(Some(result))?;
                }
                Op::Print(fd, a) => {
                    if !matches!(ty(*a), NTy::F64 | NTy::Bool | NTy::Str) {
                        return bad(format!("{at}: print of {:?}", ty(*a)));
                    }
                    want_dst(None)?;
                    if !matches!(fd, 1 | 2) {
                        return bad(format!("{at}: print to fd {fd}"));
                    }
                }
                Op::Copy(s) => {
                    if ty(*s).is_ref() {
                        return bad(format!("{at}: an array register is assigned by a plain copy, outside ownership"));
                    }
                    want_dst(Some(ty(*s)))?
                }
                Op::Bin(op, a, b, c) => {
                    all(&[*a, *b], NTy::I64)?;
                    want_dst(Some(NTy::I64))?;
                    if !op.can_panic() && *c != Check::Checked {
                        return bad(format!("{at}: {op:?} can't panic and carries no fact"));
                    }
                }
                Op::Neg(a, c) => {
                    all(&[*a], NTy::I64)?;
                    want_dst(Some(NTy::I64))?;
                    if *c != Check::Checked {
                        return bad(format!("{at}: no rule proves a negation"));
                    }
                }
                Op::BitNot(a) => {
                    all(&[*a], NTy::I64)?;
                    want_dst(Some(NTy::I64))?;
                }
                Op::Not(a) => {
                    all(&[*a], NTy::Bool)?;
                    want_dst(Some(NTy::Bool))?;
                }
                Op::Cmp(op, a, b) => {
                    if ty(*a) != ty(*b) {
                        return bad(format!("{at}: comparing {:?} with {:?}", ty(*a), ty(*b)));
                    }
                    if ty(*a) == NTy::Bool && !matches!(op, CmpOp::Eq | CmpOp::Ne) {
                        return bad(format!("{at}: ordering bools"));
                    }
                    if ty(*a).is_arr() || matches!(ty(*a), NTy::Rec(_) | NTy::Res(_) | NTy::Opt(_) | NTy::Map(..) | NTy::Tup(_)) {
                        return bad(format!("{at}: comparing arrays, records or maps"));
                    }
                    // Strings compare with every operator, by bytes.
                    want_dst(Some(NTy::Bool))?;
                }
                Op::Call(index, args) => {
                    let Some(callee) = prog.fns.get(*index) else { return bad(format!("{at}: no function {index}")) };
                    if !crate::lower::callable(prog, *index) {
                        return bad(format!("{at}: `{}` can't be called from NIR", callee.name));
                    }
                    let params: Vec<NTy> = callee.params.iter().map(|&p| crate::lower::param_ty(prog, &callee.locals[p].ty).unwrap()).collect();
                    let got: Vec<NTy> = args.iter().map(|&a| ty(a)).collect();
                    if params != got {
                        return bad(format!("{at}: `{}` takes {params:?}, given {got:?}", callee.name));
                    }
                    if callee.errs.is_some() {
                        if i.dst.map(ty) != Some(NTy::Res(*index as u32)) {
                            return bad(format!("{at}: the result of `{}`, which can fail, isn't kept for a split", callee.name));
                        }
                    } else if let Some(d) = i.dst {
                        if Some(ty(d)) != result_ty(prog, *index).flatten() {
                            return bad(format!("{at}: `{}` gives {:?}, stored in {:?}", callee.name, callee.ret, ty(d)));
                        }
                    }
                }
                Op::PrintInt(fd, a) => {
                    all(&[*a], NTy::I64)?;
                    want_dst(None)?;
                    if !matches!(fd, 1 | 2) {
                        return bad(format!("{at}: print to fd {fd}"));
                    }
                }
                Op::ArrLen(a) => {
                    arr(*a)?;
                    want_dst(Some(NTy::I64))?;
                }
                Op::ArrGet(a, x, from_end, c) => {
                    let e = arr(*a)?;
                    all(&[*x], NTy::I64)?;
                    want_dst(Some(e))?;
                    if *from_end && *c != Check::Checked {
                        return bad(format!("{at}: no rule proves an index from the end"));
                    }
                }
                Op::ArrNew => {
                    if !i.dst.is_some_and(|d| ty(d).is_arr()) {
                        return bad(format!("{at}: a new array not stored in an array register"));
                    }
                }
                Op::ArrNewCap(n) => {
                    all(&[*n], NTy::I64)?;
                    if !i.dst.is_some_and(|d| ty(d).is_arr()) {
                        return bad(format!("{at}: a new array not stored in an array register"));
                    }
                }
                Op::ArrReserve(a, s, e, _) | Op::ArrAppendFalse(a, s, e, _) => {
                    let el = arr(*a)?;
                    all(&[*s, *e], NTy::I64)?;
                    want_dst(None)?;
                    if matches!(i.op, Op::ArrAppendFalse(..)) && el != NTy::Bool {
                        return bad(format!("{at}: appending false to an array of {el:?}"));
                    }
                }
                Op::ArrPush(a, v) => {
                    let e = arr(*a)?;
                    all(&[*v], e)?;
                    want_dst(None)?;
                }
                Op::ArrSet(a, x, v, from_end, c) => {
                    let e = arr(*a)?;
                    all(&[*x], NTy::I64)?;
                    all(&[*v], e)?;
                    want_dst(None)?;
                    if *from_end && *c != Check::Checked {
                        return bad(format!("{at}: no rule proves an index from the end"));
                    }
                }
                Op::ArrSetField(a, x, k, v, from_end, c) => {
                    let NTy::Rec(id) = arr(*a)? else { return bad(format!("{at}: {a} holds no records")) };
                    let Some(&t) = rec_fields(prog, id).expect("checked above").get(*k) else { return bad(format!("{at}: no field {k}")) };
                    all(&[*x], NTy::I64)?;
                    all(&[*v], t)?;
                    want_dst(None)?;
                    if *from_end && *c != Check::Checked {
                        return bad(format!("{at}: no rule proves an index from the end"));
                    }
                }
                Op::ArrShare(a) => {
                    counted(*a)?;
                    want_dst(Some(ty(*a)))?;
                }
                Op::Move(a) => {
                    counted(*a)?;
                    want_dst(Some(ty(*a)))?;
                    if i.dst == Some(*a) {
                        return bad(format!("{at}: a move onto itself"));
                    }
                }
                Op::Release(a) => {
                    counted(*a)?;
                    want_dst(None)?;
                }
                Op::RecNew(vals) => {
                    let Some(NTy::Rec(id)) = i.dst.map(ty) else { return bad(format!("{at}: a new record not stored in a record register")) };
                    let fields = rec_fields(prog, id).expect("checked above");
                    let got: Vec<NTy> = vals.iter().map(|&v| ty(v)).collect();
                    if got != fields {
                        return bad(format!("{at}: the record's fields are {fields:?}, given {got:?}"));
                    }
                }
                Op::ToInt(a) => {
                    all(&[*a], NTy::Str)?;
                    want_dst(Some(NTy::Opt(Scalar::I64)))?;
                }
                Op::TakeOk(x) | Op::TakeErr(x) => {
                    let want = match (ty(*x), &i.op) {
                        (NTy::Opt(t), Op::TakeOk(_)) => Some(t.ty()),
                        (NTy::Res(index), Op::TakeOk(_)) => {
                            result_ty(prog, index as usize).flatten()
                        }
                        (NTy::Res(index), _) => crate::lower::err_ty(prog, &prog.fns[index as usize]).flatten(),
                        (t, _) => return bad(format!("{at}: taking from {t:?}, which isn't a result")),
                    };
                    want_dst(want)?;
                }
                Op::MapEmpty
                | Op::MapNew
                | Op::MapSet(..)
                | Op::MapAt(..)
                | Op::MapAccumulate(..)
                | Op::MapKey(..)
                | Op::MapGet(..)
                | Op::MapHas(..)
                | Op::MapLen(_)
                | Op::MapList(..)
                | Op::MapRemove(..) => crate::maps::types(f, i).map_err(|e| VerifyError(format!("{at}: {e}")))?,
                Op::TupNew(_) | Op::TupGet(..) | Op::MapPairs(_) | Op::ArrSortBy(..) => crate::tuples::types(f, prog, i).map_err(|e| VerifyError(format!("{at}: {e}")))?,
                Op::Field(a, k) if matches!(ty(*a), NTy::Tup(_)) => {
                    let NTy::Tup(id) = ty(*a) else { unreachable!() };
                    let Some(&t) = tup_fields(prog, id).expect("checked above").get(*k) else { return bad(format!("{at}: no field {k}")) };
                    want_dst(Some(t))?;
                }
                Op::Field(a, k) | Op::SetField(a, k, _) => {
                    let NTy::Rec(id) = ty(*a) else { return bad(format!("{at}: {a} is {:?}, expected a record", ty(*a))) };
                    let Some(&t) = rec_fields(prog, id).expect("checked above").get(*k) else { return bad(format!("{at}: no field {k}")) };
                    match &i.op {
                        Op::SetField(_, _, v) => {
                            all(&[*v], t)?;
                            want_dst(None)?;
                        }
                        _ => want_dst(Some(t))?,
                    }
                }
            }
            if i.dst.is_some_and(|d| f.params.contains(&d) && ty(d).is_ref()) {
                return bad(format!("{at}: an array register is assigned: a borrowed parameter"));
            }
        }
        match &b.term {
            Term::Jump(t) if !block_ok(*t) => return bad(format!("b{bi}: jump to {t}")),
            Term::Branch(c, t, e) => {
                if !block_ok(*t) || !block_ok(*e) {
                    return bad(format!("b{bi}: branch to a missing block"));
                }
                if !reg_ok(*c) || f.ty(*c) != NTy::Bool {
                    return bad(format!("b{bi}: branch on a non-bool"));
                }
            }
            Term::Split(x, t, e) => {
                if !block_ok(*t) || !block_ok(*e) || t == e {
                    return bad(format!("b{bi}: a split to a missing block, or to one block twice"));
                }
                if !reg_ok(*x) || !matches!(f.ty(*x), NTy::Res(_) | NTy::Opt(_)) {
                    return bad(format!("b{bi}: a split on something other than a result"));
                }
            }
            Term::Fail(r, ..) => {
                if !reg_ok(*r) || f.err.is_none() || Some(f.ty(*r)) != f.err {
                    return bad(format!("b{bi}: fails with {r}, not the function's error"));
                }
            }
            Term::Ret(v) => {
                let fits = match (v, f.ret) {
                    (None, None) => true,
                    (Some(r), Some(t)) => reg_ok(*r) && f.ty(*r) == t,
                    _ => false,
                };
                if !fits {
                    return bad(format!("b{bi}: return {v:?} from a function giving {:?}", f.ret));
                }
            }
            _ => {}
        }
    }
    let cfg = Cfg::new(f);
    takes(f, &cfg)?;
    definite_assignment(f, &cfg)?;
    // Before ownership, whose rule for taking a tuple apart relies on it.
    crate::tuples::whole(f, prog).map_err(VerifyError)?;
    ownership(f, &cfg)?;
    narrowed(f)?;
    crate::lend::check(f).map_err(|e| VerifyError(format!("lent: {e}")))?;
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let proved = match &i.op {
                Op::Bin(_, _, _, Check::Proven(rule @ Rule::RangeStep { .. })) => prove(f, &cfg, Block(bi as u32), ii, rule),
                Op::ArrGet(_, _, _, Check::Proven(rule @ Rule::InBounds { .. }))
                | Op::ArrSet(_, _, _, _, Check::Proven(rule @ Rule::InBounds { .. }))
                | Op::ArrSetField(_, _, _, _, _, Check::Proven(rule @ Rule::InBounds { .. })) => {
                    in_bounds(f, &cfg, Block(bi as u32), ii, rule)
                }
                Op::Bin(_, _, _, Check::Proven(_))
                | Op::ArrGet(_, _, _, Check::Proven(_))
                | Op::ArrSet(_, _, _, _, Check::Proven(_))
                | Op::ArrSetField(_, _, _, _, _, Check::Proven(_)) => {
                    bad("the rule doesn't apply to this operation")
                }
                _ => Ok(()),
            };
            proved.map_err(|e| VerifyError(format!("b{bi}[{ii}]: fact not proven: {}", e.0)))?;
        }
    }
    Ok(())
}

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
        Op::Bin(_, a, b, _) | Op::Cmp(_, a, b) => vec![*a, *b],
        Op::Call(_, args) => args.clone(),
        Op::ArrLen(a) => vec![*a],
        Op::ArrGet(a, i, _, _) => vec![*a, *i],
    }
}

/// Reachability, predecessors and dominators over blocks reachable from
/// the entry. Unreachable blocks (code after a `return`) never run, so
/// they are left out of every proof.
struct Cfg {
    reachable: Vec<bool>,
    preds: Vec<Vec<Block>>,
    /// `dom[b]`: the blocks that dominate `b` (itself included).
    dom: Vec<HashSet<u32>>,
}

impl Cfg {
    fn new(f: &NFn) -> Self {
        let n = f.blocks.len();
        let mut reachable = vec![false; n];
        let mut stack = vec![Block(0)];
        while let Some(b) = stack.pop() {
            if std::mem::replace(&mut reachable[b.0 as usize], true) {
                continue;
            }
            stack.extend(f.succs(b));
        }
        let mut preds = vec![vec![]; n];
        for b in (0..n).filter(|&b| reachable[b]) {
            for s in f.succs(Block(b as u32)) {
                preds[s.0 as usize].push(Block(b as u32));
            }
        }
        let all: HashSet<u32> = (0..n as u32).filter(|&b| reachable[b as usize]).collect();
        let mut dom: Vec<HashSet<u32>> = (0..n).map(|b| if b == 0 { HashSet::from([0]) } else { all.clone() }).collect();
        let mut changed = true;
        while changed {
            changed = false;
            for b in (1..n).filter(|&b| reachable[b]) {
                let mut d: Option<HashSet<u32>> = None;
                for p in &preds[b] {
                    let pd = &dom[p.0 as usize];
                    d = Some(match d { None => pd.clone(), Some(d) => d.intersection(pd).copied().collect() });
                }
                let mut d = d.unwrap_or_default();
                d.insert(b as u32);
                if d != dom[b] {
                    dom[b] = d;
                    changed = true;
                }
            }
        }
        Cfg { reachable, preds, dom }
    }

    fn dominates(&self, a: Block, b: Block) -> bool {
        self.dom[b.0 as usize].contains(&a.0)
    }
}

/// Every register is assigned on every path before it is read.
fn definite_assignment(f: &NFn, cfg: &Cfg) -> R {
    let n = f.blocks.len();
    let all: HashSet<Reg> = (0..f.regs.len() as u32).map(Reg).collect();
    let entry: HashSet<Reg> = f.params.iter().copied().collect();
    // In-sets: intersection over predecessors of their out-sets.
    let mut ins: Vec<HashSet<Reg>> = (0..n).map(|b| if b == 0 { entry.clone() } else { all.clone() }).collect();
    let out = |b: usize, ins: &[HashSet<Reg>]| {
        let mut s = ins[b].clone();
        s.extend(f.blocks[b].insts.iter().filter_map(|i| i.dst));
        s
    };
    let mut changed = true;
    while changed {
        changed = false;
        for b in (1..n).filter(|&b| cfg.reachable[b]) {
            let mut s: Option<HashSet<Reg>> = None;
            for p in &cfg.preds[b] {
                let o = out(p.0 as usize, &ins);
                s = Some(match s { None => o, Some(s) => s.intersection(&o).copied().collect() });
            }
            let s = s.unwrap_or_else(|| all.clone());
            if s != ins[b] {
                ins[b] = s;
                changed = true;
            }
        }
    }
    for b in (0..n).filter(|&b| cfg.reachable[b]) {
        let mut have = ins[b].clone();
        for (ii, i) in f.blocks[b].insts.iter().enumerate() {
            if let Some(r) = used(&i.op).into_iter().find(|r| !have.contains(r)) {
                return bad(format!("b{b}[{ii}]: {r} read before it is assigned on some path"));
            }
            have.extend(i.dst);
        }
        let read = match f.blocks[b].term {
            Term::Branch(c, ..) | Term::Split(c, ..) | Term::Fail(c, ..) => Some(c),
            Term::Ret(v) => v,
            _ => None,
        };
        if let Some(r) = read.filter(|r| !have.contains(r)) {
            return bad(format!("b{b}: terminator reads {r} before it is assigned on some path"));
        }
    }
    Ok(())
}

/// Arrays: every owned reference is ended exactly once on every path,
/// and every use of an array is of a borrowed parameter or a live owned
/// register. The live set must be the same on every edge into a block,
/// so it is a fact of the block, not of the path.
fn ownership(f: &NFn, cfg: &Cfg) -> R {
    let n = f.blocks.len();
    let borrowed = |r: Reg| f.params.contains(&r);
    let mut ins: Vec<Option<BTreeSet<Reg>>> = vec![None; n];
    ins[0] = Some(BTreeSet::new());
    let mut work = vec![0usize];
    let mut done = vec![false; n];
    while let Some(b) = work.pop() {
        if std::mem::replace(&mut done[b], true) {
            continue;
        }
        let mut live = ins[b].clone().expect("a block is queued with its live set");
        for (ii, i) in f.blocks[b].insts.iter().enumerate() {
            let at = format!("b{b}[{ii}]");
            let need = |r: Reg, live: &BTreeSet<Reg>| -> R {
                if !f.ty(r).is_ref() || borrowed(r) || live.contains(&r) {
                    Ok(())
                } else {
                    bad(format!("{at}: {r} is used when it holds no array (released, moved or never set)"))
                }
            };
            let owned = |r: Reg, live: &BTreeSet<Reg>, what: &str| -> R {
                if borrowed(r) {
                    bad(format!("{at}: {what} the borrowed parameter {r}"))
                } else if !live.contains(&r) {
                    bad(format!("{at}: {what} {r}, which holds no array"))
                } else {
                    Ok(())
                }
            };
            match &i.op {
                // A string, array or record pushed or stored is moved in.
                Op::ArrPush(a, v) | Op::ArrSet(a, _, v, ..) | Op::ArrSetField(a, _, _, v, ..) | Op::SetField(a, _, v) | Op::MapSet(a, _, v) => {
                    owned(*a, &live, "changes")?;
                    if f.ty(*v).is_ref() {
                        owned(*v, &live, "moves into an array")?;
                        live.remove(v);
                    } else {
                        need(*v, &live)?;
                    }
                }
                Op::ArrReserve(a, ..) | Op::ArrAppendFalse(a, ..) | Op::MapAt(a, _) | Op::MapAccumulate(a, ..) | Op::MapRemove(a, _) => {
                    owned(*a, &live, "changes")?;
                    for r in used(&i.op).into_iter().skip(1) {
                        need(r, &live)?;
                    }
                }
                Op::Release(a) => {
                    owned(*a, &live, "releases")?;
                    live.remove(a);
                }
                // A result's value or error is moved out of it.
                Op::TakeOk(x) | Op::TakeErr(x) if f.ty(*x).is_ref() => {
                    owned(*x, &live, "takes from")?;
                    live.remove(x);
                }
                Op::RecNew(vals) | Op::TupNew(vals) => {
                    for (k, v) in vals.iter().enumerate() {
                        if f.ty(*v).is_ref() {
                            if vals[..k].contains(v) {
                                return bad(format!("{at}: {v} moved into a record twice"));
                            }
                            owned(*v, &live, "moves into a record")?;
                        } else {
                            need(*v, &live)?;
                        }
                    }
                    for v in vals {
                        live.remove(v);
                    }
                }
                Op::Move(a) => {
                    owned(*a, &live, "moves")?;
                    live.remove(a);
                }
                // A tuple's fields are moved out in one run
                // ([`crate::tuples::whole`]); the last ends it.
                Op::TupGet(t, _) => {
                    owned(*t, &live, "takes from")?;
                    let more = matches!(f.blocks[b].insts.get(ii + 1).map(|n| &n.op), Some(Op::TupGet(u, _)) if u == t);
                    if !more {
                        live.remove(t);
                    }
                }
                op => {
                    for r in used(op) {
                        need(r, &live)?;
                    }
                }
            }
            if let Some(d) = i.dst.filter(|&d| f.ty(d).is_ref()) {
                if !live.insert(d) {
                    return bad(format!("{at}: {d} is set while it still holds an array, which would leak"));
                }
            }
        }
        match f.blocks[b].term {
            // Returning a value or failing with an error moves it out.
            Term::Ret(_) | Term::Fail(..) => {
                let r = match f.blocks[b].term {
                    Term::Fail(e, ..) => Some(e),
                    Term::Ret(r) => r,
                    _ => unreachable!(),
                };
                let mut left = live.clone();
                if let Some(r) = r.filter(|&r| f.ty(r).is_ref()) {
                    if borrowed(r) || !left.remove(&r) {
                        return bad(format!("b{b}: returns {r}, which the function doesn't own"));
                    }
                }
                if !left.is_empty() {
                    return bad(format!("b{b}: returns with {left:?} still holding arrays, which would leak"));
                }
            }
            Term::Unreachable => {}
            Term::Jump(_) | Term::Branch(..) | Term::Split(..) => {
                for s in f.succs(Block(b as u32)) {
                    let s = s.0 as usize;
                    match &ins[s] {
                        None => {
                            ins[s] = Some(live.clone());
                            work.push(s);
                        }
                        Some(have) if *have != live => {
                            return bad(format!("b{s}: entered holding {have:?} on one edge and {live:?} on another"));
                        }
                        Some(_) => {}
                    }
                }
            }
        }
    }
    debug_assert!((0..n).all(|b| !cfg.reachable[b] || done[b]));
    Ok(())
}

/// A narrowed `[int]` ([`NTy::ArrNarrow`]) holds smaller integers than
/// an `[int]`, so nothing may read it as one: it is used only by a push,
/// an indexed read, its count, a move and its release, and a parameter
/// or a result type can't be narrowed (so calls and returns are out).
/// Every value pushed into it is in its range, by its only definition: a
/// constant in the range, or `x % k` for a constant `k >= 1` whose
/// `k - 1` is in the range (the runtime's remainder is in `0..k`).
fn narrowed(f: &NFn) -> R {
    let narrow = |r: Reg| match f.ty(r) {
        NTy::ArrNarrow(n) => Some(n),
        _ => None,
    };
    // The only instruction that sets `r`, if there is exactly one.
    let only_def = |r: Reg| -> Option<&Op> {
        let mut defs = f.blocks.iter().flat_map(|b| &b.insts).filter(|i| i.dst == Some(r));
        let one = defs.next()?;
        defs.next().is_none().then_some(&one.op)
    };
    let constant = |r: Reg| match (f.params.contains(&r), only_def(r)) {
        (false, Some(Op::Const(c))) => Some(*c),
        _ => None,
    };
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let at = format!("b{bi}[{ii}]");
            match &i.op {
                Op::ArrPush(a, v) => {
                    let Some(n) = narrow(*a) else { continue };
                    let (lo, hi) = n.range();
                    let fits = !f.params.contains(v)
                        && match only_def(*v) {
                            Some(Op::Const(c)) => (lo..=hi).contains(c),
                            Some(Op::Bin(BinOp::Mod, _, k, _)) => constant(*k).is_some_and(|k| k >= 1 && lo <= 0 && k - 1 <= hi),
                            _ => false,
                        };
                    if !fits {
                        return bad(format!("{at}: a value pushed into a {n:?} array isn't proven in its range"));
                    }
                }
                Op::ArrNew | Op::ArrNewCap(_) | Op::ArrGet(..) | Op::ArrLen(_) | Op::Release(_) | Op::ArrReserve(..) => {}
                Op::Move(a) if i.dst.is_some_and(|d| narrow(d) == narrow(*a)) => {}
                op => {
                    if let Some(r) = used(op).into_iter().chain(i.dst).find(|&r| narrow(r).is_some()) {
                        return bad(format!("{at}: the narrowed array {r} used by {op:?}"));
                    }
                }
            }
        }
    }
    Ok(())
}

/// [`Op::TakeOk`] and [`Op::TakeErr`] come first in a block whose only
/// predecessor splits on the same register, on the matching edge, so the
/// tag was tested on the way in and nothing ran since.
fn takes(f: &NFn, cfg: &Cfg) -> R {
    for b in (0..f.blocks.len()).filter(|&b| cfg.reachable[b]) {
        for (ii, i) in f.blocks[b].insts.iter().enumerate() {
            let (x, ok) = match i.op {
                Op::TakeOk(x) => (x, true),
                Op::TakeErr(x) => (x, false),
                _ => continue,
            };
            let entered = match cfg.preds[b].as_slice() {
                [p] => match f.block(*p).term {
                    Term::Split(y, t, e) if y == x => (if ok { t } else { e }).0 as usize == b,
                    _ => false,
                },
                _ => false,
            };
            if ii != 0 || !entered {
                return bad(format!("b{b}[{ii}]: takes from {x} other than first on the matching edge of a split on it"));
            }
        }
    }
    Ok(())
}

/// Reachable definitions of `r`: (block, index).
fn defs(f: &NFn, cfg: &Cfg, r: Reg) -> Vec<(Block, usize)> {
    let mut out = vec![];
    for (bi, b) in f.blocks.iter().enumerate().filter(|(bi, _)| cfg.reachable[*bi]) {
        for (ii, i) in b.insts.iter().enumerate() {
            if i.dst == Some(r) {
                out.push((Block(bi as u32), ii));
            }
        }
    }
    out
}

fn prove(f: &NFn, cfg: &Cfg, at: Block, index: usize, rule: &Rule) -> R {
    let Rule::RangeStep { bound: e, guard, body } = *rule else { return bad("not a range step") };
    let inst = &f.block(at).insts[index];
    // 1. The step is `v = v + one`, `one` defined once, as the constant 1.
    let Op::Bin(BinOp::Add, v, one, _) = inst.op else { return bad("not an add") };
    if inst.dst != Some(v) {
        return bad("the add doesn't update its own operand");
    }
    match defs(f, cfg, one).as_slice() {
        [(b, i)] if f.block(*b).insts[*i].op == Op::Const(1) => {}
        _ => return bad("the step isn't a single constant 1"),
    }
    if (guard.0 as usize) >= f.blocks.len() || (body.0 as usize) >= f.blocks.len() {
        return bad("guard or body out of range");
    }
    // 2. `body`'s only predecessor is `guard`, through the true edge of a
    //    branch on `c = v < e`.
    if cfg.preds[body.0 as usize] != [guard] {
        return bad("the body has a predecessor other than its guard");
    }
    let Term::Branch(c, t, _) = f.block(guard).term else { return bad("the guard doesn't branch") };
    if t != body {
        return bad("the guard's true edge doesn't lead to the body");
    }
    let gi = &f.block(guard).insts;
    let Some(ci) = gi.iter().rposition(|i| i.dst == Some(c)) else { return bad("the condition isn't computed in the guard") };
    if gi[ci].op != Op::Cmp(CmpOp::Lt, v, e) {
        return bad("the guard's condition isn't `v < bound`");
    }
    if gi[ci + 1..].iter().any(|i| i.dst.is_some_and(|d| d == v || d == e || d == c)) {
        return bad("the guard changes v, bound or the condition after comparing");
    }
    // 3. `body` dominates the step, so every path to it passed the guard's
    //    true edge.
    if !cfg.dominates(body, at) {
        return bad("the body doesn't dominate the step");
    }
    // 4. Between that edge and the step neither v nor e changes: v's only
    //    other definition and e's only definition are outside the body.
    let vdefs = defs(f, cfg, v);
    let others: Vec<_> = vdefs.iter().filter(|&&d| d != (at, index)).collect();
    if vdefs.len() != 2 || others.len() != 1 {
        return bad("v has definitions other than its start and its step");
    }
    let edefs = defs(f, cfg, e);
    if edefs.len() != 1 {
        return bad("the bound has more than one definition");
    }
    for (b, _) in others.into_iter().chain(&edefs) {
        if cfg.dominates(body, *b) {
            return bad("v's start or the bound is defined inside the body");
        }
    }
    // The condition register is read only on the guard's edge; one
    // definition keeps a stale comparison from being reused.
    if defs(f, cfg, c).len() != 1 {
        return bad("the condition has more than one definition");
    }
    Ok(())
}

/// Follow single-definition copies back to the defining operation.
fn source<'f>(f: &'f NFn, cfg: &Cfg, r: Reg) -> Option<&'f Op> {
    source_at(f, cfg, r).map(|(b, i)| &f.block(b).insts[i].op)
}

/// Where [`source`]'s operation is.
fn source_at(f: &NFn, cfg: &Cfg, mut r: Reg) -> Option<(Block, usize)> {
    for _ in 0..f.regs.len() + 1 {
        let [(b, i)] = defs(f, cfg, r)[..] else { return None };
        match &f.block(b).insts[i].op {
            Op::Copy(s) => r = *s,
            _ => return Some((b, i)),
        }
    }
    None
}

/// [`Rule::InBounds`]: see its documentation for what is checked.
fn in_bounds(f: &NFn, cfg: &Cfg, at: Block, index: usize, rule: &Rule) -> R {
    let Rule::InBounds { bound: e, guard, body } = *rule else { return bad("not an index rule") };
    let (arr, v) = match f.block(at).insts[index].op {
        Op::ArrGet(arr, v, false, _) | Op::ArrSet(arr, v, _, false, _) | Op::ArrSetField(arr, v, _, _, false, _) => (arr, v),
        _ => return bad("not an index from the start"),
    };
    if (guard.0 as usize) >= f.blocks.len() || (body.0 as usize) >= f.blocks.len() {
        return bad("guard or body out of range");
    }
    // 1. The bound is the array's count, taken at one `ArrLen`, and the
    //    array held then is the one indexed: no path reaches the index from
    //    a definition of the array without passing that `ArrLen`. (A
    //    parameter has none; the ownership check keeps a released or
    //    moved array from being indexed at all.) Nothing shrinks an array,
    //    so the count is at least the bound.
    let Some((lb, li)) = source_at(f, cfg, e).filter(|&(b, i)| f.block(b).insts[i].op == Op::ArrLen(arr)) else {
        return bad("the bound isn't the array's count");
    };
    let mut stack: Vec<(Block, usize)> = defs(f, cfg, arr).into_iter().map(|(b, i)| (b, i + 1)).collect();
    let mut seen = HashSet::new();
    while let Some((b, from)) = stack.pop() {
        let len_here = b == lb && li >= from;
        if b == at && index >= from && !(len_here && li < index) {
            return bad("a path reaches the index from a new array without taking its count");
        }
        if len_here {
            continue;
        }
        for s in f.succs(b) {
            if seen.insert(s) {
                stack.push((s, 0));
            }
        }
    }
    // 2. Every definition of the index leaves it `>= 0`: a constant `>= 0`,
    //    or a proven step `v = v + 1` (no overflow, by its own rule, which
    //    the caller verifies).
    for (b, i) in defs(f, cfg, v) {
        let ok = match &f.block(b).insts[i].op {
            Op::Bin(BinOp::Add, a, _, Check::Proven(Rule::RangeStep { .. })) => *a == v,
            Op::Copy(s) => matches!(source(f, cfg, *s), Some(Op::Const(k)) if *k >= 0),
            _ => false,
        };
        if !ok {
            return bad("the index has a definition that may make it negative");
        }
    }
    // 3. `body`'s only predecessor is `guard`, entered on the true edge of
    //    `c = v < e`, computed in the guard after its last change to v or e.
    if cfg.preds[body.0 as usize] != [guard] {
        return bad("the body has a predecessor other than its guard");
    }
    let Term::Branch(c, t, _) = f.block(guard).term else { return bad("the guard doesn't branch") };
    if t != body {
        return bad("the guard's true edge doesn't lead to the body");
    }
    let gi = &f.block(guard).insts;
    let Some(ci) = gi.iter().rposition(|i| i.dst == Some(c)) else { return bad("the condition isn't computed in the guard") };
    if gi[ci].op != Op::Cmp(CmpOp::Lt, v, e) {
        return bad("the guard's condition isn't `index < bound`");
    }
    if gi[ci + 1..].iter().any(|i| i.dst.is_some_and(|d| d == v || d == e || d == c)) {
        return bad("the guard changes the index, bound or condition after comparing");
    }
    // 4. No path reaches the read without entering `body` since the start
    //    of the function or since the last change to v or e.
    let mut starts = vec![(Block(0), 0, true)];
    for r in [v, e] {
        starts.extend(defs(f, cfg, r).into_iter().map(|(b, i)| (b, i + 1, false)));
    }
    let mut seen = HashSet::new();
    while let Some((b, from, first)) = starts.pop() {
        if from == 0 && !first {
            if b == body {
                continue;
            }
            if !seen.insert(b) {
                continue;
            }
        }
        if b == at && from <= index {
            return bad("a path reaches the read without passing the guard");
        }
        starts.extend(f.succs(b).into_iter().map(|s| (s, 0, false)));
    }
    Ok(())
}
