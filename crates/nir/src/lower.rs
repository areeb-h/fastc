//! Checked HIR to NIR, for the subset the crate docs describe.

use crate::*;
use fastc_check::hir::{Arith, Builtin, Cmp, Each, HBlock, HExpr, HExprKind, HFn, HHandler, HLambda, HPiece, HProgram, HStmt, HStmtKind, LocalId, Out, Step, Ty};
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
        Ty::Float => Some(NTy::F64),
        Ty::Bool => Some(NTy::Bool),
        _ => None,
    }
}

/// An owned value's type: an array, a string or a record ([`nir_ty`]).
fn ref_ty(prog: &HProgram, t: &Ty) -> Option<NTy> {
    nir_ty(prog, t).filter(|t| t.is_ref())
}

/// A result's type: a scalar or an owned value; None for unit.
fn ret_ty(prog: &HProgram, t: &Ty) -> Option<NTy> {
    nir_ty(prog, t)
}

/// A parameter's type: a scalar, or a borrowed array, string or record.
pub fn param_ty(prog: &HProgram, t: &Ty) -> Option<NTy> {
    ret_ty(prog, t)
}

/// The error type of a function: None if it can't fail, `Some(None)` if
/// it fails in a way NIR lacks (more than one error type, or one that
/// isn't a record NIR has).
pub fn err_ty(prog: &HProgram, f: &HFn) -> Option<Option<NTy>> {
    let errs = f.errs.as_ref()?;
    Some(match errs.as_slice() {
        [e] => nir_ty(prog, e).filter(|t| matches!(t, NTy::Rec(_))),
        _ => None,
    })
}

/// Whether calls to `f` can be made from NIR: parameters of NIR types,
/// none `mut`, a result of a NIR type or unit, and no failure or one
/// record error type.
pub fn callable(prog: &HProgram, f: &HFn) -> bool {
    !matches!(err_ty(prog, f), Some(None))
        && (f.ret == Ty::Unit || ret_ty(prog, &f.ret).is_some())
        && f.params.iter().all(|&p| !f.locals[p].by_ref && param_ty(prog, &f.locals[p].ty).is_some())
}

/// The C name the C backend gives `f`.
pub fn c_name(f: &HFn) -> String {
    match f.instance {
        0 => format!("{}_fn", f.name),
        n => format!("{}_fn{n}", f.name),
    }
}

#[derive(Clone, Copy)]
struct Loop {
    /// Where `continue` goes.
    next: Block,
    /// Where `break` goes.
    exit: Block,
    /// The scopes outside the loop: leaving it releases those above.
    depth: usize,
}

/// An array or string value, and whether its register is a temporary
/// the function owns, which whoever takes the value must move or release.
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
    let err = match err_ty(prog, f) {
        None => None,
        Some(None) => return no("the function can fail in more than one way, or with a non-record"),
        Some(Some(_)) if index == prog.main => return no("a `main` that can fail"),
        Some(e) => e,
    };
    let ret = match &f.ret {
        Ty::Unit => None,
        t => Some(ret_ty(prog, t).ok_or_else(|| Unsupported(format!("result type {t:?}")))?),
    };
    let mut l = Lower {
        prog,
        f,
        out: NFn { hir: index, name: f.name.clone(), regs: vec![], params: vec![], param_names: vec![], ret, err, blocks: vec![] },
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
        let Some(t) = param_ty(prog, &local.ty) else { return no(format!("parameter type {:?}", local.ty)) };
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
        let Some(t) = ret_ty(self.prog, &local.ty) else { return no(format!("local `{}` of type {:?}", local.name, local.ty)) };
        let r = self.reg(t);
        self.locals.insert(id, r);
        Ok(r)
    }

    fn is_ref(&self, t: &Ty) -> bool {
        ref_ty(self.prog, t).is_some()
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

    /// An array or string expression: a local or parameter (borrowed in
    /// place), or an owned temporary: a call, a literal, an
    /// interpolation, a string method, or a string read from a `[str]`.
    fn arr_expr(&mut self, e: &HExpr) -> R<ArrVal> {
        let Some(t) = ref_ty(self.prog, &e.ty) else {
            return no(format!("a value of type {:?}", e.ty));
        };
        let temp = |reg| ArrVal { reg, temp: true };
        Ok(match &e.kind {
            HExprKind::Local(id) => ArrVal { reg: self.local(*id)?, temp: false },
            HExprKind::Call(..) => temp(self.call(e, Some(t))?.expect("a call with a result")),
            HExprKind::Array(items) => {
                let r = self.def(t, Op::ArrNew);
                for item in items {
                    let v = self.elem(item)?;
                    self.emit(None, Op::ArrPush(r, v));
                }
                temp(r)
            }
            HExprKind::Str(text) => temp(self.def(NTy::Str, Op::Str(text.clone()))),
            HExprKind::Interp(pieces) => {
                let mut out = vec![];
                let mut held = vec![];
                for p in pieces {
                    match p {
                        HPiece::Lit(text) => out.push(Piece::Lit(text.clone())),
                        HPiece::Hole(h, spec) => {
                            let spec = spec.map(|s| Spec { align: s.align, width: s.width, prec: s.prec });
                            let r = if h.ty == Ty::Str {
                                let v = self.arr_expr(h)?;
                                held.push(v);
                                v.reg
                            } else if matches!(h.ty, Ty::Int | Ty::Float | Ty::Bool) {
                                self.expr(h)?
                            } else {
                                return no(format!("interpolating a {:?}", h.ty));
                            };
                            out.push(Piece::Val(r, spec));
                        }
                    }
                }
                let r = self.def(NTy::Str, Op::Interp(out));
                for v in held {
                    self.done(v);
                }
                temp(r)
            }
            HExprKind::Builtin(Builtin::Text(op), args) => temp(self.text(*op, args, t)?),
            HExprKind::Index { .. } => temp(self.index(e, t)?),
            HExprKind::Field(base, k) => temp(self.field(base, *k, t)?),
            HExprKind::Try(inner) => temp(self.try_value(inner, Some(t))?.expect("a value")),
            HExprKind::Catch { value, bind, handler } => temp(self.catch_value(value, *bind, handler, t)?),
            HExprKind::Each { op, arr, init, lambda } => temp(self.each_value(*op, arr, init.as_deref(), lambda, t)?),
            HExprKind::Record { spread: None, fields } => {
                // Values in source order, placed by field.
                let mut slots = vec![None; fields.len()];
                for (k, v) in fields {
                    let r = self.elem(v)?;
                    *slots.get_mut(*k).ok_or_else(|| Unsupported("a record value without every field".into()))? = Some(r);
                }
                let regs: Option<Vec<Reg>> = slots.into_iter().collect();
                let Some(regs) = regs else { return no("a record value without every field") };
                temp(self.def(t, Op::RecNew(regs)))
            }
            other => return no(format!("array expression {}", variant(&format!("{other:?}")))),
        })
    }

    /// A value to put in an array or a record: a scalar, or an owned
    /// reference.
    fn elem(&mut self, e: &HExpr) -> R<Reg> {
        if self.is_ref(&e.ty) {
            let v = self.arr_expr(e)?;
            Ok(self.owned(v))
        } else {
            self.expr(e)
        }
    }

    /// A string method ([`text_sig`]), its arguments evaluated in order
    /// and borrowed for the call.
    fn text(&mut self, op: TextOp, args: &[HExpr], want: NTy) -> R<Reg> {
        let Some((_, result)) = text_sig(op) else { return no(format!("string method {op:?}")) };
        if result != want {
            return no(format!("string method {op:?} with an unexpected result"));
        }
        let mut regs = vec![];
        let mut held = vec![];
        for a in args {
            if self.is_ref(&a.ty) {
                let v = self.arr_expr(a)?;
                regs.push(v.reg);
                held.push(v);
            } else {
                regs.push(self.expr(a)?);
            }
        }
        let r = self.def(result, Op::Text(op, regs));
        for v in held {
            self.done(v);
        }
        Ok(r)
    }

    /// `arr[i]`: inside `for v in k..arr.count()`, `arr[v]` reads the
    /// counter itself (it can't change in the body) with the fact.
    fn index(&mut self, e: &HExpr, t: NTy) -> R<Reg> {
        let HExprKind::Index { arr, index, from_end } = &e.kind else { unreachable!() };
        let av = self.arr_expr(arr)?;
        let a = av.reg;
        if !self.out.ty(a).is_arr() {
            return no("an index into a string");
        }
        let fact = match &index.kind {
            HExprKind::Local(id) if !from_end => self.ranges.iter().rev().find(|r| r.var == *id && r.arr == a).map(|r| (*id, r.bound, r.guard, r.body)),
            _ => None,
        };
        let r = match fact {
            Some((id, bound, guard, body)) => {
                let i = self.locals[&id];
                self.def(t, Op::ArrGet(a, i, false, Check::Proven(Rule::InBounds { bound, guard, body })))
            }
            None => {
                let i = self.expr(index)?;
                self.def(t, Op::ArrGet(a, i, *from_end, Check::Checked))
            }
        };
        self.done(av);
        Ok(r)
    }

    /// `base.k`: a field read from a record, borrowed for the read.
    fn field(&mut self, base: &HExpr, k: usize, t: NTy) -> R<Reg> {
        let b = self.arr_expr(base)?;
        if !matches!(self.out.ty(b.reg), NTy::Rec(_)) {
            return no("a field of something other than a record");
        }
        let r = self.def(t, Op::Field(b.reg, k));
        self.done(b);
        Ok(r)
    }

    /// Done with a value: a temporary is released.
    fn done(&mut self, v: ArrVal) {
        if v.temp {
            self.emit(None, Op::Release(v.reg));
        }
    }

    /// An owned reference to the value: the temporary itself, or a new one.
    fn owned(&mut self, v: ArrVal) -> Reg {
        if v.temp { v.reg } else { self.def(self.out.ty(v.reg), Op::ArrShare(v.reg)) }
    }

    /// `xs[i] = v`, `r.f = v` or `xs[i].f = v` (or `op=`) on an owned
    /// local. The index, then the value, are evaluated before the store's
    /// check, as in the C backend; in `for i in k..xs.count()` the store
    /// carries the same fact as a read. `xs[i].f = v` reads the element,
    /// sets its field and stores it back.
    fn store(&mut self, place: &fastc_check::hir::Place, op: Option<Arith>, value: &HExpr) -> R<()> {
        let lt = &self.f.locals[place.local].ty;
        let Some(lty) = nir_ty(self.prog, lt) else { return no(format!("a store into a {lt:?}")) };
        let target = self.local(place.local)?;
        if self.is_param(target) {
            return no("a store into a parameter");
        }
        let (index, from_end, field) = match place.path.as_slice() {
            [Step::Index { index, from_end }] => (Some(index), *from_end, None),
            [Step::Field(k)] => (None, false, Some(*k)),
            [Step::Index { index, from_end }, Step::Field(k)] => (Some(index), *from_end, Some(*k)),
            _ => return no("a place other than `xs[i]`, `r.f` or `xs[i].f`"),
        };
        // The type of what is changed: the element, or the field.
        let whole = match index {
            Some(_) => lty.elem().ok_or_else(|| Unsupported("an index into a non-array".into()))?,
            None => lty,
        };
        let et = match field {
            Some(k) => {
                let NTy::Rec(id) = whole else { return no("a field of a non-record") };
                rec_fields(self.prog, id).and_then(|fs| fs.get(k).copied()).ok_or_else(|| Unsupported("a field NIR doesn't have".into()))?
            }
            None => whole,
        };
        if et.is_ref() && op.is_some() {
            return no("a compound store of a reference");
        }
        let at = match index {
            None => None,
            Some(index) => {
                let fact = match &index.kind {
                    HExprKind::Local(id) if !from_end => self.ranges.iter().rev().find(|r| r.var == *id && r.arr == target).map(|r| (*id, r.bound, r.guard, r.body)),
                    _ => None,
                };
                Some(match fact {
                    Some((id, bound, guard, body)) => (self.locals[&id], Check::Proven(Rule::InBounds { bound, guard, body })),
                    None => (self.expr(index)?, Check::Checked),
                })
            }
        };
        let mut v = self.elem(value)?;
        match (at, field) {
            (Some((i, check)), None) => {
                if let Some(op) = op {
                    let old = self.def(et, Op::ArrGet(target, i, from_end, check));
                    v = self.arith(op, old, v, &value.ty)?;
                }
                self.emit(None, Op::ArrSet(target, i, v, from_end, check));
            }
            (None, Some(k)) => {
                if let Some(op) = op {
                    let old = self.def(et, Op::Field(target, k));
                    v = self.arith(op, old, v, &value.ty)?;
                }
                self.emit(None, Op::SetField(target, k, v));
            }
            (Some((i, check)), Some(k)) => {
                let elt = self.def(whole, Op::ArrGet(target, i, from_end, check));
                if let Some(op) = op {
                    let old = self.def(et, Op::Field(elt, k));
                    v = self.arith(op, old, v, &value.ty)?;
                }
                self.emit(None, Op::SetField(elt, k, v));
                self.emit(None, Op::ArrSet(target, i, elt, from_end, check));
            }
            (None, None) => unreachable!("a path has a step"),
        }
        Ok(())
    }

    fn stmt(&mut self, s: &HStmt) -> R<()> {
        self.line = s.line as u32;
        match &s.kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } if self.is_ref(&self.f.locals[*local].ty) => {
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
                let r = self.local(*local)?;
                let v = self.expr(value)?;
                let x = self.arith(*op, r, v, &value.ty)?;
                self.emit(Some(r), Op::Copy(x));
            }
            HStmtKind::Expr(e) => match &e.kind {
                HExprKind::Builtin(Builtin::Print(out), args) => {
                    let fd = match out { Out::Stdout => 1, Out::Stderr => 2 };
                    if args.len() > 1 {
                        // The C backend's line: each value as `print` writes
                        // it, separated by spaces.
                        let mut pieces = vec![];
                        let mut held = vec![];
                        for (k, a) in args.iter().enumerate() {
                            if k > 0 {
                                pieces.push(Piece::Lit(" ".into()));
                            }
                            let r = if a.ty == Ty::Str {
                                let v = self.arr_expr(a)?;
                                held.push(v);
                                v.reg
                            } else if matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool) {
                                self.expr(a)?
                            } else {
                                return no(format!("print of {:?}", a.ty));
                            };
                            pieces.push(Piece::Val(r, None));
                        }
                        let line = self.def(NTy::Str, Op::Interp(pieces));
                        for v in held {
                            self.done(v);
                        }
                        self.emit(None, Op::Print(fd, line));
                        self.emit(None, Op::Release(line));
                        return Ok(());
                    }
                    let [a] = args.as_slice() else { return no("print of nothing") };
                    if a.ty == Ty::Str {
                        let v = self.arr_expr(a)?;
                        self.emit(None, Op::Print(fd, v.reg));
                        self.done(v);
                    } else {
                        if !matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool) {
                            return no(format!("print of {:?}", a.ty));
                        }
                        let v = self.expr(a)?;
                        self.emit(None, if a.ty == Ty::Int { Op::PrintInt(fd, v) } else { Op::Print(fd, v) });
                    }
                }
                HExprKind::Call(..) if self.is_ref(&e.ty) => {
                    let r = self.call(e, ref_ty(self.prog, &e.ty))?.expect("a call with a result");
                    self.emit(None, Op::Release(r));
                }
                HExprKind::Call(..) => {
                    self.call(e, None)?;
                }
                HExprKind::Try(inner) if e.ty == Ty::Unit => {
                    self.try_value(inner, None)?;
                }
                // A value thrown away: an owned one is released.
                HExprKind::Try(_) | HExprKind::Catch { .. } if self.is_ref(&e.ty) => {
                    let v = self.arr_expr(e)?;
                    self.done(v);
                }
                HExprKind::Try(_) | HExprKind::Catch { .. } => {
                    self.expr(e)?;
                }
                HExprKind::Push(place, v) => {
                    if !place.path.is_empty() || !nir_ty(self.prog, &self.f.locals[place.local].ty).is_some_and(NTy::is_arr) {
                        return no("a push other than onto an array local");
                    }
                    let arr = self.local(place.local)?;
                    let v = self.elem(v)?;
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
                    Some(e) if self.is_ref(&e.ty) => {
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
            HStmtKind::Raise(e) => {
                // The error is made, everything else released, then it
                // starts the trace here.
                if ref_ty(self.prog, &e.ty).is_none() || ref_ty(self.prog, &e.ty) != self.out.err {
                    return no("a `fail` of a type other than the function's one error");
                }
                let v = self.arr_expr(e)?;
                let r = self.owned(v);
                self.release_from(0, None);
                self.term(Term::Fail(r, true, s.line as u32));
            }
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
                    self.locals.get(a).filter(|&&r| self.out.ty(r).is_arr()).map(|&arr| (id, arr))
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
        self.elements(arr, var, &mut |l, lp| {
            l.loops.push(lp);
            l.block(body)?;
            l.loops.pop();
            Ok(())
        })
    }

    /// The loop of [`Self::for_array`] with `body` lowering each turn: it
    /// gets where `continue` and `break` go and the scopes they release.
    fn elements(&mut self, arr: &HExpr, var: Option<LocalId>, body: &mut dyn FnMut(&mut Self, Loop) -> R<()>) -> R<()> {
        let v0 = self.arr_expr(arr)?;
        if !self.out.ty(v0.reg).is_arr() {
            return no("a loop over a string");
        }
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
        // A string element is a new reference, released at the end of
        // each turn, by `continue` and by leaving the loop.
        let held = x.filter(|&x| self.out.ty(x).is_ref());
        let depth = self.scopes.len();
        if let Some(x) = held {
            self.scopes.push(vec![x]);
        }
        body(self, Loop { next: latch, exit, depth })?;
        if let Some(x) = held {
            self.scopes.pop();
            if self.cur.is_some() {
                self.emit(None, Op::Release(x));
            }
        }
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
        if !callable(self.prog, callee) {
            return no(format!("a call to `{}`, outside the subset", callee.name));
        }
        let mut regs = Vec::with_capacity(args.len());
        let mut temps = vec![];
        for a in args {
            if self.is_ref(&a.ty) {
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
                if a.ty != b.ty {
                    return no("arithmetic on operands of different types");
                }
                let ty = a.ty.clone();
                let (a, b) = (self.expr(a)?, self.expr(b)?);
                self.arith(*op, a, b, &ty)?
            }
            HExprKind::Float(v) => self.def(t, Op::Float(*v)),
            HExprKind::FloatNeg(a) => {
                let a = self.expr(a)?;
                self.def(t, Op::FNeg(a))
            }
            HExprKind::Builtin(b @ (Builtin::IntToFloat | Builtin::FloatToInt | Builtin::FloatAbs | Builtin::Sqrt), args) => {
                let [x] = args.as_slice() else { return no("a conversion with several arguments") };
                let x = self.expr(x)?;
                self.def(t, match b {
                    Builtin::IntToFloat => Op::IntToFloat(x),
                    Builtin::FloatToInt => Op::FloatToInt(x),
                    Builtin::FloatAbs => Op::FAbs(x),
                    _ => Op::FSqrt(x),
                })
            }
            HExprKind::Cmp(op, a, b) => {
                let op = match op { Cmp::Eq => CmpOp::Eq, Cmp::Ne => CmpOp::Ne, Cmp::Lt => CmpOp::Lt, Cmp::Le => CmpOp::Le, Cmp::Gt => CmpOp::Gt, Cmp::Ge => CmpOp::Ge };
                if a.ty == Ty::Str {
                    let (x, y) = (self.arr_expr(a)?, self.arr_expr(b)?);
                    let r = self.def(t, Op::Cmp(op, x.reg, y.reg));
                    self.done(x);
                    self.done(y);
                    r
                } else {
                    let (a, b) = (self.expr(a)?, self.expr(b)?);
                    self.def(t, Op::Cmp(op, a, b))
                }
            }
            HExprKind::Builtin(Builtin::Text(op), args) => self.text(*op, args, t)?,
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
            HExprKind::Index { .. } => self.index(e, t)?,
            HExprKind::Field(base, k) => self.field(base, *k, t)?,
            HExprKind::Try(inner) => self.try_value(inner, Some(t))?.expect("a value"),
            HExprKind::Catch { value, bind, handler } => self.catch_value(value, *bind, handler, t)?,
            HExprKind::Each { op, arr, init, lambda } => self.each_value(*op, arr, init.as_deref(), lambda, t)?,
            other => return no(format!("expression {}", variant(&format!("{other:?}")))),
        })
    }
}

impl Lower<'_> {
    /// `xs.map(f)`, `filter`, `reduce`, `any` and `all` with a lambda, as
    /// the loop of [`Self::elements`] (the C backend's unfused loop: each
    /// lambda runs on every element in order, and `any` and `all` stop at
    /// the first that decides). A lambda's parameters are locals; its body
    /// can't `break` or `continue` this loop.
    fn each_value(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, lambda: &HLambda, t: NTy) -> R<Reg> {
        let saved = std::mem::take(&mut self.loops);
        let r = self.each_loop(op, arr, init, lambda, t);
        self.loops = saved;
        r
    }

    fn each_loop(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, lambda: &HLambda, t: NTy) -> R<Reg> {
        let body = &lambda.body;
        match (op, lambda.params.as_slice()) {
            (Each::Map | Each::Filter, &[x]) => {
                if !t.is_arr() {
                    return no("a map or filter that doesn't give an array");
                }
                let out = self.def(t, Op::ArrNew);
                // Released by a `return` or `?` inside the lambda.
                self.scopes.push(vec![out]);
                self.elements(arr, Some(x), &mut |l, _| {
                    let xr = l.locals[&x];
                    if op == Each::Map {
                        let v = l.elem(body)?;
                        l.emit(None, Op::ArrPush(out, v));
                    } else {
                        let c = l.expr(body)?;
                        let (yes, join) = (l.new_block(), l.new_block());
                        l.term(Term::Branch(c, yes, join));
                        l.start(yes);
                        let v = if l.out.ty(xr).is_ref() { l.def(l.out.ty(xr), Op::ArrShare(xr)) } else { xr };
                        l.emit(None, Op::ArrPush(out, v));
                        l.term(Term::Jump(join));
                        l.start(join);
                    }
                    Ok(())
                })?;
                self.scopes.pop();
                Ok(out)
            }
            (Each::Reduce, &[acc, x]) => {
                let init = init.ok_or_else(|| Unsupported("a reduce without a start".into()))?;
                let v = self.elem(init)?;
                let a = self.local(acc)?;
                if self.out.ty(a) != t {
                    return no("a reduce whose accumulator isn't its result");
                }
                self.emit(Some(a), if t.is_ref() { Op::Move(v) } else { Op::Copy(v) });
                self.scopes.push(vec![a].into_iter().filter(|_| t.is_ref()).collect());
                self.elements(arr, Some(x), &mut |l, _| {
                    let v = l.elem(body)?;
                    if t.is_ref() {
                        l.emit(None, Op::Release(a));
                        l.emit(Some(a), Op::Move(v));
                    } else {
                        l.emit(Some(a), Op::Copy(v));
                    }
                    Ok(())
                })?;
                self.scopes.pop();
                if t.is_ref() {
                    // The accumulator itself becomes the owned result.
                    let r = self.reg(t);
                    self.emit(Some(r), Op::Move(a));
                    Ok(r)
                } else {
                    Ok(self.def(t, Op::Copy(a)))
                }
            }
            (Each::Any | Each::All, &[x]) => {
                let any = op == Each::Any;
                let r = self.reg(NTy::Bool);
                let start = self.def(NTy::Bool, Op::Bool(!any));
                self.emit(Some(r), Op::Copy(start));
                self.elements(arr, Some(x), &mut |l, lp| {
                    let c = l.expr(body)?;
                    let (decided, go_on) = (l.new_block(), l.new_block());
                    l.term(if any { Term::Branch(c, decided, go_on) } else { Term::Branch(c, go_on, decided) });
                    l.start(decided);
                    let k = l.def(NTy::Bool, Op::Bool(any));
                    l.emit(Some(r), Op::Copy(k));
                    l.release_from(lp.depth, None);
                    l.term(Term::Jump(lp.exit));
                    l.start(go_on);
                    Ok(())
                })?;
                Ok(r)
            }
            _ => no(format!("{op:?} with a lambda")),
        }
    }

    /// A call to a function that can fail, or `s.to_int()`, evaluated:
    /// the result register, its ok type (None for unit) and its error
    /// type (None for `to_int`, which gives nothing instead).
    fn outcome(&mut self, value: &HExpr) -> R<(Reg, Option<NTy>, Option<NTy>)> {
        match &value.kind {
            HExprKind::Builtin(Builtin::Text(TextOp::ToInt), args) => {
                let [s] = args.as_slice() else { return no("to_int with several arguments") };
                let sv = self.arr_expr(s)?;
                let r = self.def(NTy::OptI64, Op::ToInt(sv.reg));
                self.done(sv);
                Ok((r, Some(NTy::I64), None))
            }
            HExprKind::Call(index, _) => {
                let callee = &self.prog.fns[*index];
                let Some(Some(et)) = err_ty(self.prog, callee) else { return no(format!("a `?` or `catch` on a call to `{}`", callee.name)) };
                let ok = if callee.ret == Ty::Unit { None } else { ret_ty(self.prog, &callee.ret) };
                let r = self.call(value, Some(NTy::Res(*index as u32)))?.expect("a result");
                Ok((r, ok, Some(et)))
            }
            other => no(format!("a `?` or `catch` on {}", variant(&format!("{other:?}")))),
        }
    }

    /// `x?` on a call that can fail: its ok value (None for unit), or its
    /// error passed on after releasing everything, adding this line to
    /// the trace.
    fn try_value(&mut self, inner: &HExpr, want: Option<NTy>) -> R<Option<Reg>> {
        let (x, ok, err) = self.outcome(inner)?;
        let Some(err) = err else { return no("`?` on something that gives nothing") };
        if Some(err) != self.out.err {
            return no("`?` passing on an error the function doesn't fail with");
        }
        if ok != want {
            return no("`?` with an unexpected ok type");
        }
        let (good, bad) = (self.new_block(), self.new_block());
        self.term(Term::Split(x, good, bad));
        self.start(bad);
        let e = self.def(err, Op::TakeErr(x));
        self.release_from(0, None);
        self.term(Term::Fail(e, false, self.line));
        self.start(good);
        Ok(match ok {
            Some(t) => Some(self.def(t, Op::TakeOk(x))),
            None => {
                self.emit(None, Op::TakeOk(x));
                None
            }
        })
    }

    /// `x catch handler` with a value of type `t`: the ok value, or the
    /// handler's (a value, a jump, or statements then a value), with the
    /// error named by `bind` and released when the handler ends.
    fn catch_value(&mut self, value: &HExpr, bind: Option<LocalId>, handler: &HHandler, t: NTy) -> R<Reg> {
        let (x, ok, err) = self.outcome(value)?;
        if ok != Some(t) {
            return no("`catch` with an unexpected ok type");
        }
        let r = self.reg(t);
        let (good, bad, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term(Term::Split(x, good, bad));
        self.start(bad);
        let e = err.map(|et| self.def(et, Op::TakeErr(x)));
        if let (Some(id), Some(e)) = (bind, e) {
            self.locals.insert(id, e);
        }
        self.scopes.push(e.into_iter().collect());
        match handler {
            HHandler::Value(h) => {
                let v = self.elem(h)?;
                self.emit(Some(r), if t.is_ref() { Op::Move(v) } else { Op::Copy(v) });
            }
            HHandler::Jump(s) => self.stmt(s)?,
            HHandler::Block(b, v) => {
                self.scopes.push(vec![]);
                b.stmts.iter().try_for_each(|s| self.stmt(s))?;
                match v {
                    Some(h) => {
                        let v = self.elem(h)?;
                        self.emit(Some(r), if t.is_ref() { Op::Move(v) } else { Op::Copy(v) });
                    }
                    None if self.cur.is_some() => return no("a `catch` block that gives no value"),
                    None => {}
                }
                let scope = self.scopes.pop().expect("pushed above");
                if self.cur.is_some() {
                    for s in scope.into_iter().rev() {
                        self.emit(None, Op::Release(s));
                    }
                }
            }
        }
        let scope = self.scopes.pop().expect("pushed above");
        if self.cur.is_some() {
            for s in scope.into_iter().rev() {
                self.emit(None, Op::Release(s));
            }
        }
        self.term(Term::Jump(join));
        self.start(good);
        let v = self.def(t, Op::TakeOk(x));
        self.emit(Some(r), if t.is_ref() { Op::Move(v) } else { Op::Copy(v) });
        self.term(Term::Jump(join));
        self.start(join);
        Ok(r)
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

impl Lower<'_> {
    /// `a op b` on two values of type `ty`: checked int arithmetic, or
    /// float arithmetic (`/` of two ints is two conversions and a float
    /// division, as the C backend's `(double)a / (double)b`).
    fn arith(&mut self, op: Arith, a: Reg, b: Reg, ty: &Ty) -> R<Reg> {
        let fop = match op {
            Arith::FloatAdd => Some(FOp::Add),
            Arith::FloatSub => Some(FOp::Sub),
            Arith::FloatMul => Some(FOp::Mul),
            Arith::FloatDiv => Some(FOp::Div),
            _ => None,
        };
        Ok(match (op, ty) {
            (Arith::IntDivFloat, Ty::Int) => {
                let (x, y) = (self.def(NTy::F64, Op::IntToFloat(a)), self.def(NTy::F64, Op::IntToFloat(b)));
                self.def(NTy::F64, Op::FBin(FOp::Div, x, y))
            }
            (_, Ty::Float) => match fop {
                Some(o) => self.def(NTy::F64, Op::FBin(o, a, b)),
                None => return no(format!("operator {op:?} on floats")),
            },
            (_, Ty::Int) if fop.is_none() => {
                let o = bin(op)?;
                self.def(NTy::I64, Op::Bin(o, a, b, Check::Checked))
            }
            _ => return no("arithmetic on a fixed-width integer"),
        })
    }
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
