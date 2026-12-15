//! The NIR verifier: everything a later stage relies on, checked on the
//! IR alone. Types, block structure, call signatures, definite
//! assignment, and each [`Check::Proven`] fact re-proved from its rule.

use crate::*;
use fastc_check::hir::{HProgram, Ty};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyError(pub String);

type R = Result<(), VerifyError>;

fn bad(why: impl Into<String>) -> R {
    Err(VerifyError(why.into()))
}

fn hir_ty(t: &Ty) -> Option<NTy> {
    match t {
        Ty::Int => Some(NTy::I64),
        Ty::Bool => Some(NTy::Bool),
        _ => None,
    }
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
            match &i.op {
                Op::Const(_) => want_dst(Some(NTy::I64))?,
                Op::Bool(_) => want_dst(Some(NTy::Bool))?,
                Op::Copy(s) => want_dst(Some(ty(*s)))?,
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
                    want_dst(Some(NTy::Bool))?;
                }
                Op::Call(index, args) => {
                    let Some(callee) = prog.fns.get(*index) else { return bad(format!("{at}: no function {index}")) };
                    if !crate::lower::callable(callee) {
                        return bad(format!("{at}: `{}` can't be called from NIR", callee.name));
                    }
                    let params: Vec<NTy> = callee.params.iter().map(|&p| crate::lower::param_ty(&callee.locals[p].ty).unwrap()).collect();
                    let got: Vec<NTy> = args.iter().map(|&a| ty(a)).collect();
                    if params != got {
                        return bad(format!("{at}: `{}` takes {params:?}, given {got:?}", callee.name));
                    }
                    if let Some(d) = i.dst {
                        if Some(ty(d)) != hir_ty(&callee.ret) {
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
                    all(&[*a], NTy::ArrI64)?;
                    want_dst(Some(NTy::I64))?;
                }
                Op::ArrGet(a, x, from_end, c) => {
                    all(&[*a], NTy::ArrI64)?;
                    all(&[*x], NTy::I64)?;
                    want_dst(Some(NTy::I64))?;
                    if *from_end && *c != Check::Checked {
                        return bad(format!("{at}: no rule proves an index from the end"));
                    }
                }
            }
            if i.dst.is_some_and(|d| ty(d) == NTy::ArrI64) {
                return bad(format!("{at}: an array register is assigned"));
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
    definite_assignment(f, &cfg)?;
    for (bi, b) in f.blocks.iter().enumerate() {
        for (ii, i) in b.insts.iter().enumerate() {
            let proved = match &i.op {
                Op::Bin(_, _, _, Check::Proven(rule @ Rule::RangeStep { .. })) => prove(f, &cfg, Block(bi as u32), ii, rule),
                Op::ArrGet(_, _, _, Check::Proven(rule @ Rule::InBounds { .. })) => in_bounds(f, &cfg, Block(bi as u32), ii, rule),
                Op::Bin(_, _, _, Check::Proven(_)) | Op::ArrGet(_, _, _, Check::Proven(_)) => bad("the rule doesn't apply to this operation"),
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
        Op::Const(_) | Op::Bool(_) => vec![],
        Op::Copy(a) | Op::Neg(a, _) | Op::BitNot(a) | Op::Not(a) | Op::PrintInt(_, a) => vec![*a],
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
            Term::Branch(c, ..) => Some(c),
            Term::Ret(v) => v,
            _ => None,
        };
        if let Some(r) = read.filter(|r| !have.contains(r)) {
            return bad(format!("b{b}: terminator reads {r} before it is assigned on some path"));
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
fn source<'f>(f: &'f NFn, cfg: &Cfg, mut r: Reg) -> Option<&'f Op> {
    for _ in 0..f.regs.len() + 1 {
        let [(b, i)] = defs(f, cfg, r)[..] else { return None };
        match &f.block(b).insts[i].op {
            Op::Copy(s) => r = *s,
            op => return Some(op),
        }
    }
    None
}

/// [`Rule::InBounds`]: see its documentation for what is checked.
fn in_bounds(f: &NFn, cfg: &Cfg, at: Block, index: usize, rule: &Rule) -> R {
    let Rule::InBounds { bound: e, guard, body } = *rule else { return bad("not an index rule") };
    let Op::ArrGet(arr, v, false, _) = f.block(at).insts[index].op else { return bad("not an index from the start") };
    if (guard.0 as usize) >= f.blocks.len() || (body.0 as usize) >= f.blocks.len() {
        return bad("guard or body out of range");
    }
    // 1. The array is a parameter that is never assigned, so its count is
    //    the same everywhere; the bound is that count.
    if !f.params.contains(&arr) || !defs(f, cfg, arr).is_empty() {
        return bad("the array isn't an unassigned parameter");
    }
    if source(f, cfg, e) != Some(&Op::ArrLen(arr)) {
        return bad("the bound isn't the array's count");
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
