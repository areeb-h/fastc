//! Loops: `for` over a range or an array, and the lambda loops (`map`,
//! `filter`, `reduce`, `any`, `all`).

use super::*;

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
    pub(super) fn for_array(&mut self, var: Option<LocalId>, arr: &HExpr, body: &HBlock) -> R<()> {
        self.elements(arr, var, &mut |l, lp| {
            l.loops.push(lp);
            l.block(body)?;
            l.loops.pop();
            Ok(())
        })
    }

    /// The loop of [`Self::for_array`] with `body` lowering each turn: it
    /// gets where `continue` and `break` go and the scopes they release.
    pub(super) fn elements(&mut self, arr: &HExpr, var: Option<LocalId>, body: &mut dyn FnMut(&mut Self, Loop) -> R<()>) -> R<()> {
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

    /// `xs.map(f)`, `filter`, `reduce`, `any` and `all` with a lambda, as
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
