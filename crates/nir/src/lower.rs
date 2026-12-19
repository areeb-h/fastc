//! Checked HIR to NIR, for the subset the crate docs describe.

use crate::*;
use fastc_check::hir::{Arith, Builtin, Cmp, Each, HBlock, HExpr, HExprKind, HFn, HHandler, HLambda, HPiece, HProgram, HStmt, HStmtKind, LocalId, Out, Step, Ty};
use std::collections::HashMap;

mod builtins;
mod failure;
mod loops;
mod maps;
mod tuples;
mod values;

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

/// Whether calls to `prog.fns[index]` can be made from NIR: parameters
/// of NIR types, none `mut`, a result NIR has ([`result_ty`]) or unit,
/// and no failure or one record error type.
pub fn callable(prog: &HProgram, index: usize) -> bool {
    let f = &prog.fns[index];
    !matches!(err_ty(prog, f), Some(None))
        && result_ty(prog, index).is_some()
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
    /// `[int]` locals stored narrowed ([`NTy::ArrNarrow`]).
    narrow: HashMap<LocalId, Narrow>,
    /// The functions the C backend gives an `__into` version.
    writers: std::collections::HashSet<usize>,
    /// Tuple locals: one register per field.
    tuples: HashMap<LocalId, Vec<Reg>>,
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
    let ret = result_ty(prog, index).ok_or_else(|| Unsupported(format!("result type {:?}", f.ret)))?;
    let mut l = Lower {
        prog,
        f,
        out: NFn { hir: index, name: f.name.clone(), regs: vec![], params: vec![], param_names: vec![], ret, err, blocks: vec![], lent: vec![] },
        locals: HashMap::new(),
        cur: None,
        loops: vec![],
        ranges: vec![],
        scopes: vec![],
        line: f.line as u32,
        // The C backend's narrowed `[int]` locals, from the same checker
        // analysis with the same inputs (`fastc_emit_c`'s `stmt.rs`).
        writers: fastc_emit_c::writer_functions(prog),
        tuples: HashMap::new(),
        narrow: {
            let local_mut: Vec<bool> = f.locals.iter().map(|l| l.mutable).collect();
            fastc_check::analysis::narrow_local_arrays(f, &local_mut).into_iter().filter_map(|(id, s)| Some((id, Narrow::of(s)?))).collect()
        },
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
    l.out.lent = crate::lend::lent(&l.out);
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
        let t = self.narrow.get(&id).map_or(t, |&n| NTy::ArrNarrow(n));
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

    fn stmt(&mut self, s: &HStmt) -> R<()> {
        self.line = s.line as u32;
        match &s.kind {
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } if matches!(self.f.locals[*local].ty, Ty::Tuple(_)) => {
                self.tuple_set(*local, value, matches!(s.kind, HStmtKind::Let { .. }))?;
            }
            HStmtKind::Let { local, value } | HStmtKind::Assign { local, value } if self.is_ref(&self.f.locals[*local].ty) => {
                // The new value is owned before the old one is released:
                // `xs = xs` shares, then releases, then moves.
                let v = match (&value.kind, self.narrow.get(local)) {
                    // A narrowed local's literal is built narrowed.
                    (HExprKind::Array(items), Some(&n)) => {
                        let r = self.literal(NTy::ArrNarrow(n), items.len());
                        for item in items {
                            let x = self.elem(item)?;
                            self.emit(None, Op::ArrPush(r, x));
                        }
                        ArrVal { reg: r, temp: true }
                    }
                    _ => self.arr_expr(value)?,
                };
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
                    // One int is written as it is; anything else is
                    // formatted into one line on the stack, an interpolated
                    // argument's pieces straight into it, as the C backend
                    // does: no string is made for the line.
                    if let [a] = args.as_slice() {
                        if a.ty == Ty::Int {
                            let v = self.expr(a)?;
                            self.emit(None, Op::PrintInt(fd, v));
                            return Ok(());
                        }
                    }
                    if args.is_empty() {
                        return no("print of nothing");
                    }
                    let mut items = vec![];
                    for (k, a) in args.iter().enumerate() {
                        if k > 0 {
                            items.push((None, " ", None));
                        }
                        match &a.kind {
                            HExprKind::Interp(ps) => items.extend(Self::items(ps)),
                            _ if matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Array(_)) => items.push((Some(a), "", None)),
                            _ => return no(format!("print of {:?}", a.ty)),
                        }
                    }
                    let mut held = vec![];
                    let pieces = self.line(&items, &mut held)?;
                    self.emit(None, Op::PrintLine(fd, pieces));
                    for v in held {
                        self.done(v);
                    }
                }
                HExprKind::Call(..) if matches!(e.ty, Ty::Tuple(_)) => {
                    for r in self.tuple(e)? {
                        if self.out.ty(r).is_ref() {
                            self.emit(None, Op::Release(r));
                        }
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
                HExprKind::Remove(..) => {
                    // The value removed is dropped; an int, float or bool
                    // owns nothing.
                    self.map_optional(e)?;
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
                    Some(e) if matches!(e.ty, Ty::Tuple(_)) => Some(self.tuple_result(e)?),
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

    fn call(&mut self, e: &HExpr, want: Option<NTy>) -> R<Option<Reg>> {
        let HExprKind::Call(index, args) = &e.kind else { unreachable!() };
        let callee = &self.prog.fns[*index];
        if !callable(self.prog, *index) {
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
            HExprKind::Key { map, key } => self.key_read(map, key, t)?,
            HExprKind::Builtin(Builtin::Map(op), args) => self.map_builtin(*op, args, t)?,
            HExprKind::Try(inner) => self.try_value(inner, Some(t))?.expect("a value"),
            HExprKind::Catch { value, bind, handler } => self.catch_value(value, *bind, handler, t)?,
            HExprKind::Each { op, arr, init, lambda } => self.each_value(*op, arr, init.as_deref(), lambda, t)?,
            HExprKind::Builtin(b, args) => match self.scalar_builtin(*b, args, t)? {
                Some(r) => r,
                None => return no(format!("the builtin {b:?}")),
            },
            other => return no(format!("expression {}", variant(&format!("{other:?}")))),
        })
    }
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
