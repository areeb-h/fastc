//! Loops: `for` over a range, an array or a string's pieces (`words`,
//! `lines`, `chars`, `split`), and the lambda loops (`map`, `filter`,
//! `reduce`, `any`, `all`, `sort_by`).

use super::*;
use fastc_check::visit::by_ref::{walk_block, Node};

impl Lower<'_> {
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
    pub(super) fn for_range(&mut self, var: Option<LocalId>, start: &HExpr, end: &HExpr, inclusive: bool, body: &HBlock) -> R<()> {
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
        if self.construction(var, v, e, inclusive, body)? {
            return Ok(());
        }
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

    /// The C backend's two shortcuts for a range loop that only builds
    /// arrays (`fastc_emit_c`'s `ForRange`), taken the same way so the
    /// arrays grow the same way: a body that is only `xs.push(false)` on a
    /// `[bool]` local becomes one append, and true is returned (the loop
    /// is done); a body of pushes of a constant, the loop variable or
    /// `var % k` (k > 0), each onto a different `[int]` local, reserves
    /// room in each before the loop.
    fn construction(&mut self, var: Option<LocalId>, v: Reg, e: Reg, inclusive: bool, body: &HBlock) -> R<bool> {
        fn push(s: &HStmt) -> Option<(LocalId, &HExpr)> {
            match &s.kind {
                HStmtKind::Expr(HExpr { kind: HExprKind::Push(p, x), .. }) if p.path.is_empty() => Some((p.local, &**x)),
                _ => None,
            }
        }
        if let [s] = body.stmts.as_slice() {
            if let Some((id, HExpr { kind: HExprKind::Bool(false), .. })) = push(s) {
                if matches!(&self.f.locals[id].ty, Ty::Array(t) if **t == Ty::Bool) {
                    let a = self.local(id)?;
                    self.emit(None, Op::ArrAppendFalse(a, v, e, inclusive));
                    return Ok(true);
                }
            }
        }
        let is_var = |x: &HExpr| matches!(x.kind, HExprKind::Local(id) if Some(id) == var);
        let mut targets: Vec<LocalId> = vec![];
        for s in &body.stmts {
            let Some((id, x)) = push(s) else { return Ok(false) };
            let pure = x.ty == Ty::Int
                && match &x.kind {
                    HExprKind::Int(_) => true,
                    HExprKind::Local(_) => is_var(x),
                    HExprKind::Arith(Arith::IntMod, a, b) => is_var(a) && matches!(b.kind, HExprKind::Int(k) if k > 0),
                    _ => false,
                };
            if !pure || targets.contains(&id) {
                return Ok(false);
            }
            targets.push(id);
        }
        for id in targets {
            if matches!(&self.f.locals[id].ty, Ty::Array(t) if **t == Ty::Int) {
                let a = self.local(id)?;
                self.emit(None, Op::ArrReserve(a, v, e, inclusive));
            }
        }
        Ok(false)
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
    pub(super) fn for_array(&mut self, var: Option<LocalId>, arr: &HExpr, body: &HBlock) -> R<()> {
        // The C backend walks a map's entries in place; building the array
        // would allocate what it doesn't.
        if matches!(arr.kind, HExprKind::Builtin(Builtin::Map(_), _)) {
            return no("a loop over a map's entries");
        }
        if let HExprKind::Builtin(Builtin::Text(op), args) = &arr.kind {
            if op.next_piece().is_some() {
                return self.for_pieces(var, *op, args, body);
            }
        }
        let v0 = self.arr_expr(arr)?;
        self.elements(v0, true, var, &mut |l, lp| {
            l.loops.push(lp);
            l.block(body)?;
            l.loops.pop();
            Ok(())
        })
    }

    /// `for w in s.words()` and the other piece methods, as the C backend
    /// walks them: piece by piece, never building the array.
    ///
    /// ```text
    ///   at = 0; piece = none; jump head
    /// head:   c = next(s, at, piece)   branch c body exit
    /// body:   w = piece  ...           jump head
    /// exit:   release piece
    /// ```
    ///
    /// The string is read in place unless it is a temporary or the body
    /// assigns it, when the loop holds its own reference, as the C
    /// backend's does; `w` is lent while the piece is unchanged.
    fn for_pieces(&mut self, var: Option<LocalId>, op: TextOp, args: &[HExpr], body: &HBlock) -> R<()> {
        let mut regs = vec![];
        let mut held = vec![];
        for a in args {
            let v = self.arr_expr(a)?;
            if self.out.ty(v.reg) != NTy::Str {
                return no("pieces of something other than a string");
            }
            let assigned = matches!(a.kind, HExprKind::Local(_)) && changed(a, &mut |f| walk_block(body, f));
            if !self.is_param(v.reg) && (v.temp || assigned) {
                let r = self.owned(v);
                held.push(r);
                regs.push(r);
            } else {
                regs.push(v.reg);
            }
        }
        let zero = self.def(NTy::I64, Op::Const(0));
        let at = self.reg(NTy::I64);
        self.emit(Some(at), Op::Copy(zero));
        let piece = self.def(NTy::Str, Op::StrNone);
        self.scopes.push(held.iter().copied().chain([piece]).collect());
        let x = match var {
            Some(id) => Some(self.local(id)?),
            None => None,
        };
        let (head, b, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term(Term::Jump(head));
        self.start(head);
        let c = self.def(NTy::Bool, Op::StrNext(op, regs, at, piece));
        self.term(Term::Branch(c, b, exit));
        self.start(b);
        let depth = self.scopes.len();
        if let Some(x) = x {
            self.emit(Some(x), Op::StrPiece(piece));
            self.scopes.push(vec![x]);
        }
        self.loops.push(Loop { next: head, exit, depth });
        self.block(body)?;
        self.loops.pop();
        if let Some(x) = x {
            self.scopes.pop();
            if self.cur.is_some() {
                self.emit(None, Op::Release(x));
            }
        }
        self.term(Term::Jump(head));
        self.start(exit);
        self.scopes.pop();
        self.emit(None, Op::Release(piece));
        for r in held.into_iter().rev() {
            self.emit(None, Op::Release(r));
        }
        Ok(())
    }

    /// The loop of [`Self::for_array`] over the evaluated array `v0`, with
    /// `body` lowering each turn: it gets where `continue` and `break` go
    /// and the scopes they release. An owned local is shared first only
    /// when `keep` says the body may change it; otherwise it is read in
    /// place, as a parameter is.
    pub(super) fn elements(&mut self, v0: ArrVal, keep: bool, var: Option<LocalId>, body: &mut dyn FnMut(&mut Self, Loop) -> R<()>) -> R<()> {
        if !self.out.ty(v0.reg).is_arr() {
            return no("a loop over a string");
        }
        let own = !self.is_param(v0.reg) && (v0.temp || keep);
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

    /// `xs.map(f)`, `filter`, `reduce`, `any`, `all` and `sort_by` with a lambda, as
    /// the loop of [`Self::elements`] (the C backend's unfused loop: each
    /// lambda runs on every element in order, and `any` and `all` stop at
    /// the first that decides). A lambda's parameters are locals; its body
    /// can't `break` or `continue` this loop.
    pub(super) fn each_value(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, lambda: &HLambda, t: NTy) -> R<Reg> {
        let saved = std::mem::take(&mut self.loops);
        let r = self.each_loop(op, arr, init, lambda, t);
        self.loops = saved;
        r
    }

    pub(super) fn each_loop(&mut self, op: Each, arr: &HExpr, init: Option<&HExpr>, lambda: &HLambda, t: NTy) -> R<Reg> {
        let body = &lambda.body;
        match (op, lambda.params.as_slice()) {
            (Each::Map | Each::Filter, &[x]) => {
                if !t.is_arr() {
                    return no("a map or filter that doesn't give an array");
                }
                // The source first, then the result: sized to the source
                // for `map`, empty for `filter`, as the C backend makes
                // them.
                let v0 = self.arr_expr(arr)?;
                let out = if op == Each::Map && self.out.ty(v0.reg).is_arr() {
                    let n = self.def(NTy::I64, Op::ArrLen(v0.reg));
                    self.def(t, Op::ArrNewCap(n))
                } else {
                    self.def(t, Op::ArrNew)
                };
                // Released by a `return` or `?` inside the lambda.
                self.scopes.push(vec![out]);
                let keep = changes(arr, body);
                self.elements(v0, keep, Some(x), &mut |l, _| {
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
                let v0 = self.arr_expr(arr)?;
                self.elements(v0, changes(arr, body), Some(x), &mut |l, _| {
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
                let v0 = self.arr_expr(arr)?;
                self.elements(v0, changes(arr, body), Some(x), &mut |l, lp| {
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
            (Each::SortBy, &[x]) => {
                // As the C backend sorts: a key per element, computed in
                // order with the source read in place, then the source's
                // elements copied out in key order (a new array).
                // A temporary is nobody else's to change.
                if matches!(arr.kind, HExprKind::Local(_)) && changes(arr, body) {
                    return no("a sort_by whose key changes what it sorts");
                }
                let kt = nir_ty(self.prog, &body.ty).and_then(|k| k.array_of()).ok_or_else(|| Unsupported(format!("sort_by keys of type {:?}", body.ty)))?;
                let v0 = self.arr_expr(arr)?;
                if !self.out.ty(v0.reg).is_arr() || self.out.ty(v0.reg) != t {
                    return no("a sort_by of something other than its result's array");
                }
                let n = self.def(NTy::I64, Op::ArrLen(v0.reg));
                let keys = self.def(kt, Op::ArrNewCap(n));
                // Released by a `return` or `?` inside the lambda.
                self.scopes.push([keys].into_iter().chain(v0.temp.then_some(v0.reg)).collect());
                self.elements(ArrVal { reg: v0.reg, temp: false }, false, Some(x), &mut |l, _| {
                    let k = l.elem(body)?;
                    l.emit(None, Op::ArrPush(keys, k));
                    Ok(())
                })?;
                self.scopes.pop();
                let out = self.def(t, Op::ArrSortBy(v0.reg, keys));
                self.emit(None, Op::Release(keys));
                self.done(v0);
                Ok(out)
            }
            _ => no(format!("{op:?} with a lambda")),
        }
    }
}

/// Whether a lambda's `body` may change the local array `arr` names, so
/// a loop over it must share it first: when `body` changes that local in
/// place (`push` and the others) or assigns it. A call can't: NIR calls
/// only functions without `mut` parameters. True for anything but a
/// local.
fn changes(arr: &HExpr, body: &HExpr) -> bool {
    changed(arr, &mut |f| fastc_check::visit::by_ref::walk_expr(body, f))
}

/// A walk over some HIR, calling its argument on each node.
type Walk<'a> = &'a mut dyn FnMut(&mut dyn FnMut(Node<'_>));

/// Whether what `walk` visits changes the local `arr` names (true for
/// anything but a local), as [`changes`] says.
fn changed(arr: &HExpr, walk: Walk<'_>) -> bool {
    let HExprKind::Local(id) = arr.kind else { return true };
    let mut found = false;
    walk(&mut |n| match n {
        Node::Expr(HExpr {
            kind: HExprKind::Push(p, _) | HExprKind::Append(p, _) | HExprKind::Pop(p) | HExprKind::Truncate(p, _) | HExprKind::Sort(p, _) | HExprKind::Remove(p, _),
            ..
        }) => found |= p.local == id,
        Node::Stmt(HStmt { kind: HStmtKind::Assign { local, .. } | HStmtKind::Compound { local, .. }, .. }) => found |= *local == id,
        Node::Stmt(HStmt { kind: HStmtKind::PlaceSet { place, .. } | HStmtKind::PlaceCompound { place, .. }, .. }) => found |= place.local == id,
        _ => {}
    });
    found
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
