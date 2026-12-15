//! Checked HIR to NIR, for the int-and-bool subset (see the crate docs).

use crate::*;
use fastc_check::hir::{Arith, Builtin, Cmp, HBlock, HExpr, HExprKind, HFn, HProgram, HStmt, HStmtKind, LocalId, Out, Step, Ty};
use std::collections::HashMap;

/// Why a function stays on the C backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported(pub String);

type R<T> = Result<T, Unsupported>;

fn no<T>(why: impl Into<String>) -> R<T> {
    Err(Unsupported(why.into()))
}

fn scalar(t: &Ty) -> Option<NTy> {
    match t {
        Ty::Int => Some(NTy::I64),
        Ty::Bool => Some(NTy::Bool),
        _ => None,
    }
}

fn is_arr(t: &Ty) -> bool {
    matches!(t, Ty::Array(e) if **e == Ty::Int)
}

/// A result's type: a scalar or an owned `[int]`; None for unit.
fn ret_ty(t: &Ty) -> Option<NTy> {
    if is_arr(t) { Some(NTy::ArrI64) } else { scalar(t) }
}

/// A parameter's type: a scalar, or a read-only `[int]`.
pub fn param_ty(t: &Ty) -> Option<NTy> {
    match t {
        Ty::Array(e) if **e == Ty::Int => Some(NTy::ArrI64),
        t => scalar(t),
    }
}

/// Whether calls to `f` can be made from NIR: scalar or `[int]`
/// parameters, none `mut`, a scalar, `[int]` or unit result, and no
/// failure.
pub fn callable(f: &HFn) -> bool {
    f.errs.is_none()
        && (f.ret == Ty::Unit || ret_ty(&f.ret).is_some())
        && f.params.iter().all(|&p| !f.locals[p].by_ref && param_ty(&f.locals[p].ty).is_some())
}

/// The C name the C backend gives `f`.
pub fn c_name(f: &HFn) -> String {
    match f.instance {
        0 => format!("{}_fn", f.name),
        n => format!("{}_fn{n}", f.name),
    }
}

struct Loop {
    /// Where `continue` goes.
    next: Block,
    /// Where `break` goes.
    exit: Block,
    /// The scopes outside the loop: leaving it releases those above.
    depth: usize,
}

/// An `[int]` value, and whether its register is a temporary the
/// function owns, which whoever takes the value must move or release.
#[derive(Clone, Copy)]
struct ArrVal {
    reg: Reg,
    temp: bool,
}

/// An enclosing `for v in k..arr.count()` with `k >= 0`: inside its body
/// `arr[v]` is in bounds ([`Rule::InBounds`]).
struct InRange {
    var: LocalId,
    arr: Reg,
    bound: Reg,
    guard: Block,
    body: Block,
}

struct Lower<'a> {
    prog: &'a HProgram,
    f: &'a HFn,
    out: NFn,
    locals: HashMap<LocalId, Reg>,
    /// The block instructions are added to; None after a terminator,
    /// until a new block is started (code after `return` is dropped).
    cur: Option<Block>,
    loops: Vec<Loop>,
    ranges: Vec<InRange>,
    /// The owned arrays each enclosing block releases when it ends.
    scopes: Vec<Vec<Reg>>,
    line: u32,
}

/// Lower `prog.fns[index]`, or say why it is outside the subset.
pub fn lower(prog: &HProgram, index: usize) -> R<NFn> {
    let f = &prog.fns[index];
    if f.errs.is_some() {
        return no("the function can fail");
    }
    let ret = match &f.ret {
        Ty::Unit => None,
        t => Some(ret_ty(t).ok_or_else(|| Unsupported(format!("result type {t:?}")))?),
    };
    let mut l = Lower {
        prog,
        f,
        out: NFn { hir: index, name: f.name.clone(), regs: vec![], params: vec![], param_names: vec![], ret, blocks: vec![] },
        locals: HashMap::new(),
        cur: None,
        loops: vec![],
        ranges: vec![],
        scopes: vec![],
        line: f.line as u32,
    };
    for &p in &f.params {
        let local = &f.locals[p];
        if local.by_ref {
            return no("a `mut` parameter");
        }
        let Some(t) = param_ty(&local.ty) else { return no(format!("parameter type {:?}", local.ty)) };
        let r = l.reg(t);
        l.locals.insert(p, r);
        l.out.params.push(r);
        l.out.param_names.push(format!("{}_{p}", local.name));
    }
    let entry = l.new_block();
    l.cur = Some(entry);
    l.block(&f.body)?;
    if l.cur.is_some() {
        l.term(if ret.is_none() { Term::Ret(None) } else { Term::Unreachable });
    }
    Ok(l.out)
}

impl Lower<'_> {
    fn reg(&mut self, t: NTy) -> Reg {
        self.out.regs.push(t);
        Reg(self.out.regs.len() as u32 - 1)
    }

    fn new_block(&mut self) -> Block {
        self.out.blocks.push(BlockData { insts: vec![], term: Term::Unreachable });
        Block(self.out.blocks.len() as u32 - 1)
    }

    /// Add an instruction to the current block. In dead code (after a
    /// terminator) a fresh unreachable block takes it, so lowering stays
    /// simple; such blocks have no predecessors.
    fn emit(&mut self, dst: Option<Reg>, op: Op) {
        let b = match self.cur {
            Some(b) => b,
            None => {
                let b = self.new_block();
                self.cur = Some(b);
                b
            }
        };
        let line = self.line;
        self.out.blocks[b.0 as usize].insts.push(Inst { dst, op, line });
    }

    fn def(&mut self, t: NTy, op: Op) -> Reg {
        let r = self.reg(t);
        self.emit(Some(r), op);
        r
    }

    fn term(&mut self, t: Term) {
        if let Some(b) = self.cur.take() {
            self.out.blocks[b.0 as usize].term = t;
        }
    }

    fn start(&mut self, b: Block) {
        self.cur = Some(b);
    }

    fn local(&mut self, id: LocalId) -> R<Reg> {
        if let Some(&r) = self.locals.get(&id) {
            return Ok(r);
        }
        let local = &self.f.locals[id];
        let Some(t) = ret_ty(&local.ty) else { return no(format!("local `{}` of type {:?}", local.name, local.ty)) };
        let r = self.reg(t);
        self.locals.insert(id, r);
        Ok(r)
    }

    fn is_param(&self, r: Reg) -> bool {
        self.out.params.contains(&r)
    }

    /// A block: its owned array locals are released where it ends, if
    /// control gets there (a `return`, `break` or `continue` releases
    /// them itself).
    fn block(&mut self, b: &HBlock) -> R<()> {
        self.scopes.push(vec![]);
        b.stmts.iter().try_for_each(|s| self.stmt(s))?;
        let scope = self.scopes.pop().expect("pushed above");
        if self.cur.is_some() {
            for r in scope.into_iter().rev() {
                self.emit(None, Op::Release(r));
            }
        }
        Ok(())
    }

    /// Release the arrays of every scope from `depth` in, innermost
    /// first, except `keep` (an owned local being returned).
    fn release_from(&mut self, depth: usize, keep: Option<Reg>) {
        let regs: Vec<Reg> = self.scopes[depth..].iter().rev().flat_map(|s| s.iter().rev().copied()).collect();
        for r in regs.into_iter().filter(|&r| Some(r) != keep) {
            self.emit(None, Op::Release(r));
        }
    }

    /// An `[int]` expression: a local or parameter (borrowed in place), a
    /// call, or a literal (both owned temporaries).
    fn arr_expr(&mut self, e: &HExpr) -> R<ArrVal> {
        if !is_arr(&e.ty) {
            return no(format!("a value of type {:?} where an `[int]` is expected", e.ty));
        }
        Ok(match &e.kind {
            HExprKind::Local(id) => ArrVal { reg: self.local(*id)?, temp: false },
            HExprKind::Call(..) => ArrVal { reg: self.call(e, Some(NTy::ArrI64))?.expect("a call with a result"), temp: true },
            HExprKind::Array(items) => {
                let r = self.def(NTy::ArrI64, Op::ArrNew);
                for item in items {
                    let v = self.expr(item)?;
                    self.emit(None, Op::ArrPush(r, v));
                }
                ArrVal { reg: r, temp: true }
            }
            other => return no(format!("array expression {}", variant(&format!("{other:?}")))),
        })
    }

    /// Done with a value: a temporary is released.
    fn done(&mut self, v: ArrVal) {
        if v.temp {
            self.emit(None, Op::Release(v.reg));
        }
    }

    /// An owned reference to the value: the temporary itself, or a new one.
    fn owned(&mut self, v: ArrVal) -> Reg {
        if v.temp { v.reg } else { self.def(NTy::ArrI64, Op::ArrShare(v.reg)) }
    }

    /// `xs[i] = v` or `xs[i] op= v` on an owned `[int]` local. The index,
    /// then the value, are evaluated before the store's check, as in the
    /// C backend; in `for i in k..xs.count()` the store carries the same
    /// fact as a read.
    fn store(&mut self, place: &fastc_check::hir::Place, op: Option<Arith>, value: &HExpr) -> R<()> {
        let [Step::Index { index, from_end }] = place.path.as_slice() else { return no("a place other than `xs[i]`") };
        if !is_arr(&self.f.locals[place.local].ty) || value.ty != Ty::Int {
            return no("a store into something other than an `[int]`");
        }
        let arr = self.local(place.local)?;
        if self.is_param(arr) {
            return no("a store into a parameter");
        }
        let fact = match &index.kind {
            HExprKind::Local(id) if !from_end => self.ranges.iter().rev().find(|r| r.var == *id && r.arr == arr).map(|r| (*id, r.bound, r.guard, r.body)),
            _ => None,
        };
        let (i, check) = match fact {
            Some((id, bound, guard, body)) => (self.locals[&id], Check::Proven(Rule::InBounds { bound, guard, body })),
            None => (self.expr(index)?, Check::Checked),
        };
        let mut v = self.expr(value)?;
        if let Some(op) = op {
            let old = self.def(NTy::I64, Op::ArrGet(arr, i, *from_end, check));
            v = self.def(NTy::I64, Op::Bin(bin(op)?, old, v, Check::Checked));
        }
        self.emit(None, Op::ArrSet(arr, i, v, *from_end, check));
        Ok(())
    }

    fn stmt(&mut self, s: &HStmt) -> R<()> {
        self.line = s.line as u32;
        match &s.kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } if is_arr(&self.f.locals[*local].ty) => {
                // The new value is owned before the old one is released:
                // `xs = xs` shares, then releases, then moves.
                let v = self.arr_expr(value)?;
                let src = self.owned(v);
                let r = self.local(*local)?;
                if matches!(s.kind, HStmtKind::Assign { .. }) {
                    self.emit(None, Op::Release(r));
                } else {
                    self.scopes.last_mut().expect("inside a block").push(r);
                }
                self.emit(Some(r), Op::Move(src));
            }
            HStmtKind::PlaceSet { place, value } => self.store(place, None, value)?,
            HStmtKind::PlaceCompound { place, op, value } => self.store(place, Some(*op), value)?,
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } => {
                let v = self.expr(value)?;
                let r = self.local(*local)?;
                self.emit(Some(r), Op::Copy(v));
            }
            HStmtKind::Compound { local, op, value } => {
                if value.ty != Ty::Int {
                    return no("compound assignment with a fixed-width integer");
                }
                let r = self.local(*local)?;
                let v = self.expr(value)?;
                let op = bin(*op)?;
                self.emit(Some(r), Op::Bin(op, r, v, Check::Checked));
            }
            HStmtKind::Expr(e) => match &e.kind {
                HExprKind::Builtin(Builtin::Print(out), args) => {
                    let [a] = args.as_slice() else { return no("print of several values") };
                    if a.ty != Ty::Int {
                        return no(format!("print of {:?}", a.ty));
                    }
                    let v = self.expr(a)?;
                    let fd = match out { Out::Stdout => 1, Out::Stderr => 2 };
                    self.emit(None, Op::PrintInt(fd, v));
                }
                HExprKind::Call(..) if is_arr(&e.ty) => {
                    let r = self.call(e, Some(NTy::ArrI64))?.expect("a call with a result");
                    self.emit(None, Op::Release(r));
                }
                HExprKind::Call(..) => {
                    self.call(e, None)?;
                }
                HExprKind::Push(place, v) => {
                    if !place.path.is_empty() || !is_arr(&self.f.locals[place.local].ty) || v.ty != Ty::Int {
                        return no("a push other than onto an `[int]` local");
                    }
                    let arr = self.local(place.local)?;
                    let v = self.expr(v)?;
                    self.emit(None, Op::ArrPush(arr, v));
                }
                _ => return no("an expression statement other than a call or print"),
            },
            HStmtKind::If { cond, then, els } => {
                let c = self.expr(cond)?;
                let (t, join) = (self.new_block(), self.new_block());
                let f = if els.is_some() { self.new_block() } else { join };
                self.term(Term::Branch(c, t, f));
                self.start(t);
                self.block(then)?;
                self.term(Term::Jump(join));
                if let Some(els) = els {
                    self.start(f);
                    self.block(els)?;
                    self.term(Term::Jump(join));
                }
                self.start(join);
            }
            HStmtKind::While { cond, body } => {
                let (head, b, exit) = (self.new_block(), self.new_block(), self.new_block());
                self.term(Term::Jump(head));
                self.start(head);
                let c = self.expr(cond)?;
                self.term(Term::Branch(c, b, exit));
                self.start(b);
                self.loops.push(Loop { next: head, exit, depth: self.scopes.len() });
                self.block(body)?;
                self.loops.pop();
                self.term(Term::Jump(head));
                self.start(exit);
            }
            HStmtKind::ForRange { var, start, end, inclusive, body } => self.for_range(*var, start, end, *inclusive, body)?,
            HStmtKind::ForArray { var, arr, body } => self.for_array(*var, arr, body)?,
            HStmtKind::Return(v) => {
                let v = match v {
                    Some(e) if is_arr(&e.ty) => {
                        // An owned local is moved out; a parameter is shared.
                        let a = self.arr_expr(e)?;
                        Some(if a.temp || !self.is_param(a.reg) { a.reg } else { self.owned(a) })
                    }
                    Some(e) => Some(self.expr(e)?),
                    None => None,
                };
                self.release_from(0, v);
                self.term(Term::Ret(v));
            }
            HStmtKind::Break => {
                let Some(l) = self.loops.last() else { return no("break outside a loop") };
                let (t, depth) = (l.exit, l.depth);
                self.release_from(depth, None);
                self.term(Term::Jump(t));
            }
            HStmtKind::Continue => {
                let Some(l) = self.loops.last() else { return no("continue outside a loop") };
                let (t, depth) = (l.next, l.depth);
                self.release_from(depth, None);
                self.term(Term::Jump(t));
            }
            HStmtKind::Seq(stmts) => stmts.iter().try_for_each(|s| self.stmt(s))?,
            other => return no(format!("statement {}", variant(&format!("{other:?}")))),
        }
        Ok(())
    }

    /// `for v in a..b` (or `a..=b`): `a` and `b` are evaluated once, in that
    /// order, and the counter's step carries a [`Rule::RangeStep`] proof.
    ///
    /// ```text
    ///   v = a; e = b; jump head
    /// head:   c = v < e (v <= e)   branch c body exit
    /// body:   ...                  jump latch
    /// latch:  (inclusive only: d = v < e, branch d step exit)
    /// step:   v = v + 1 [proven]   jump head
    /// ```
    fn for_range(&mut self, var: Option<LocalId>, start: &HExpr, end: &HExpr, inclusive: bool, body: &HBlock) -> R<()> {
        if start.ty != Ty::Int || end.ty != Ty::Int {
            return no("a range over a fixed-width integer");
        }
        let a = self.expr(start)?;
        let e0 = self.expr(end)?;
        // Fresh registers, so each has exactly the definitions the rule needs.
        let v = self.reg(NTy::I64);
        let e = self.reg(NTy::I64);
        self.emit(Some(v), Op::Copy(a));
        self.emit(Some(e), Op::Copy(e0));
        if let Some(id) = var {
            // The loop variable is immutable in the body; reads of it read `v`.
            if self.f.locals[id].ty != Ty::Int {
                return no("a non-int loop variable");
            }
            self.locals.insert(id, v);
        }
        let (head, b, latch, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term(Term::Jump(head));
        self.start(head);
        let c = self.def(NTy::Bool, Op::Cmp(if inclusive { CmpOp::Le } else { CmpOp::Lt }, v, e));
        self.term(Term::Branch(c, b, exit));
        self.start(b);
        // `for v in k..arr.count()`, k >= 0: `arr[v]` is in bounds, if the
        // body doesn't put a new array in `arr` (a push only grows it).
        let counts = match (&start.kind, &end.kind, var) {
            (HExprKind::Int(k), HExprKind::Builtin(Builtin::ArrCount, args), Some(id)) if *k >= 0 && !inclusive => match args.as_slice() {
                [HExpr { kind: HExprKind::Local(a), .. }] if !assigns(body, *a) => {
                    self.locals.get(a).filter(|&&r| self.out.ty(r) == NTy::ArrI64).map(|&arr| (id, arr))
                }
                _ => None,
            },
            _ => None,
        };
        if let Some((id, arr)) = counts {
            self.ranges.push(InRange { var: id, arr, bound: e, guard: head, body: b });
        }
        self.loops.push(Loop { next: latch, exit, depth: self.scopes.len() });
        self.block(body)?;
        self.loops.pop();
        if counts.is_some() {
            self.ranges.pop();
        }
        self.term(Term::Jump(latch));
        self.start(latch);
        let (guard, step_body) = if inclusive {
            let step = self.new_block();
            let d = self.def(NTy::Bool, Op::Cmp(CmpOp::Lt, v, e));
            self.term(Term::Branch(d, step, exit));
            self.start(step);
            (latch, step)
        } else {
            (head, b)
        };
        let one = self.def(NTy::I64, Op::Const(1));
        self.emit(Some(v), Op::Bin(BinOp::Add, v, one, Check::Proven(Rule::RangeStep { bound: e, guard, body: step_body })));
        self.term(Term::Jump(head));
        self.start(exit);
        Ok(())
    }

    /// `for x in arr`: a counted loop whose read carries [`Rule::InBounds`]
    /// and whose step carries [`Rule::RangeStep`]. A parameter is read in
    /// place; an owned local is shared first, so the loop sees the
    /// elements it had when it started whatever the body does to it, and
    /// that reference, or a temporary's, is released when the loop ends.
    ///
    /// ```text
    ///   z = 0; v = z; e = count(arr); jump head
    /// head:   c = v < e                branch c body exit
    /// body:   x = arr[v] [proven]  ... jump latch
    /// latch:  v = v + 1 [proven]       jump head
    /// ```
    fn for_array(&mut self, var: Option<LocalId>, arr: &HExpr, body: &HBlock) -> R<()> {
        let v0 = self.arr_expr(arr)?;
        let own = !self.is_param(v0.reg);
        let a = if own { self.owned(v0) } else { v0.reg };
        if own {
            self.scopes.push(vec![a]);
        }
        let x = match var {
            Some(id) => Some(self.local(id)?),
            None => None,
        };
        let zero = self.def(NTy::I64, Op::Const(0));
        let v = self.reg(NTy::I64);
        self.emit(Some(v), Op::Copy(zero));
        let e = self.def(NTy::I64, Op::ArrLen(a));
        let (head, b, latch, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term(Term::Jump(head));
        self.start(head);
        let c = self.def(NTy::Bool, Op::Cmp(CmpOp::Lt, v, e));
        self.term(Term::Branch(c, b, exit));
        self.start(b);
        if let Some(x) = x {
            self.emit(Some(x), Op::ArrGet(a, v, false, Check::Proven(Rule::InBounds { bound: e, guard: head, body: b })));
        }
        self.loops.push(Loop { next: latch, exit, depth: self.scopes.len() });
        self.block(body)?;
        self.loops.pop();
        self.term(Term::Jump(latch));
        self.start(latch);
        let one = self.def(NTy::I64, Op::Const(1));
        self.emit(Some(v), Op::Bin(BinOp::Add, v, one, Check::Proven(Rule::RangeStep { bound: e, guard: head, body: b })));
        self.term(Term::Jump(head));
        self.start(exit);
        if own {
            self.scopes.pop();
            self.emit(None, Op::Release(a));
        }
        Ok(())
    }

    fn call(&mut self, e: &HExpr, want: Option<NTy>) -> R<Option<Reg>> {
        let HExprKind::Call(index, args) = &e.kind else { unreachable!() };
        let callee = &self.prog.fns[*index];
        if !callable(callee) {
            return no(format!("a call to `{}`, outside the subset", callee.name));
        }
        let mut regs = Vec::with_capacity(args.len());
        let mut temps = vec![];
        for a in args {
            if is_arr(&a.ty) {
                let v = self.arr_expr(a)?;
                regs.push(v.reg);
                temps.push(v);
            } else {
                regs.push(self.expr(a)?);
            }
        }
        let dst = want.map(|t| self.reg(t));
        self.emit(dst, Op::Call(*index, regs));
        for t in temps {
            self.done(t);
        }
        Ok(dst)
    }

    fn expr(&mut self, e: &HExpr) -> R<Reg> {
        let Some(t) = scalar(&e.ty) else { return no(format!("a value of type {:?}", e.ty)) };
        Ok(match &e.kind {
            HExprKind::Int(v) => self.def(t, Op::Const(*v)),
            HExprKind::Bool(v) => self.def(t, Op::Bool(*v)),
            HExprKind::Local(id) => {
                // A copy: the local's register may be assigned again before
                // this value is used (`x = x + 1`, or `a = b` then `b = 0`).
                let r = self.local(*id)?;
                self.def(t, Op::Copy(r))
            }
            HExprKind::IntNeg(a) => {
                let a = self.expr(a)?;
                self.def(t, Op::Neg(a, Check::Checked))
            }
            HExprKind::BitNot(a) => {
                let a = self.expr(a)?;
                self.def(t, Op::BitNot(a))
            }
            HExprKind::Not(a) => {
                let a = self.expr(a)?;
                self.def(t, Op::Not(a))
            }
            HExprKind::Arith(op, a, b) => {
                if a.ty != Ty::Int || b.ty != Ty::Int {
                    return no("arithmetic on a fixed-width integer");
                }
                let op = bin(*op)?;
                let (a, b) = (self.expr(a)?, self.expr(b)?);
                self.def(t, Op::Bin(op, a, b, Check::Checked))
            }
            HExprKind::Cmp(op, a, b) => {
                let (a, b) = (self.expr(a)?, self.expr(b)?);
                let op = match op { Cmp::Eq => CmpOp::Eq, Cmp::Ne => CmpOp::Ne, Cmp::Lt => CmpOp::Lt, Cmp::Le => CmpOp::Le, Cmp::Gt => CmpOp::Gt, Cmp::Ge => CmpOp::Ge };
                self.def(t, Op::Cmp(op, a, b))
            }
            HExprKind::And(a, b) | HExprKind::Or(a, b) => {
                let and = matches!(e.kind, HExprKind::And(..));
                let r = self.reg(NTy::Bool);
                let a = self.expr(a)?;
                self.emit(Some(r), Op::Copy(a));
                let (rhs, join) = (self.new_block(), self.new_block());
                self.term(if and { Term::Branch(r, rhs, join) } else { Term::Branch(r, join, rhs) });
                self.start(rhs);
                let b = self.expr(b)?;
                self.emit(Some(r), Op::Copy(b));
                self.term(Term::Jump(join));
                self.start(join);
                r
            }
            HExprKind::Call(..) => self.call(e, Some(t))?.expect("a call with a result"),
            HExprKind::Builtin(Builtin::ArrCount, args) => {
                let [a] = args.as_slice() else { return no("count with several arguments") };
                let a = self.arr_expr(a)?;
                let r = self.def(t, Op::ArrLen(a.reg));
                self.done(a);
                r
            }
            HExprKind::Index { arr, index, from_end } => {
                let av = self.arr_expr(arr)?;
                let a = av.reg;
                // Inside `for v in k..arr.count()`, `arr[v]` reads the
                // counter itself (it can't change in the body) with the fact.
                let fact = match &index.kind {
                    HExprKind::Local(id) if !from_end => self.ranges.iter().rev()
                        .find(|r| r.var == *id && r.arr == a)
                        .map(|r| (r.bound, r.guard, r.body)),
                    _ => None,
                };
                let r = match fact {
                    Some((bound, guard, body)) => {
                        let i = self.locals[match &index.kind { HExprKind::Local(id) => id, _ => unreachable!() }];
                        self.def(t, Op::ArrGet(a, i, false, Check::Proven(Rule::InBounds { bound, guard, body })))
                    }
                    None => {
                        let i = self.expr(index)?;
                        self.def(t, Op::ArrGet(a, i, *from_end, Check::Checked))
                    }
                };
                self.done(av);
                r
            }
            other => return no(format!("expression {}", variant(&format!("{other:?}")))),
        })
    }
}

/// Whether `body` assigns the local `id` (a new array in it).
fn assigns(body: &HBlock, id: LocalId) -> bool {
    use fastc_check::visit::by_ref::{walk_block, Node};
    let mut found = false;
    walk_block(body, &mut |n| {
        if let Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. }, .. }) = n {
            found |= *local == id;
        }
    });
    found
}

fn bin(op: Arith) -> R<BinOp> {
    Ok(match op {
        Arith::IntAdd => BinOp::Add,
        Arith::IntSub => BinOp::Sub,
        Arith::IntMul => BinOp::Mul,
        Arith::IntDiv => BinOp::Div,
        Arith::IntMod => BinOp::Mod,
        Arith::BitAnd => BinOp::And,
        Arith::BitOr => BinOp::Or,
        Arith::BitXor => BinOp::Xor,
        Arith::Shl => BinOp::Shl,
        Arith::Shr => BinOp::Shr,
        other => return no(format!("operator {other:?}")),
    })
}

/// The variant name of a `Debug` dump, for refusal reasons.
fn variant(debug: &str) -> &str {
    debug.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or(debug)
}
