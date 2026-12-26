//! Owned values (arrays, strings, records): temporaries, indexing,
//! fields and stores.

use super::*;

impl Lower<'_> {
    /// An array or string expression: a local or parameter (borrowed in
    /// place), or an owned temporary: a call, a literal, an
    /// interpolation, a string method, or a string read from a `[str]`.
    pub(super) fn arr_expr(&mut self, e: &HExpr) -> R<ArrVal> {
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
            HExprKind::Str(text) => temp(self.def(NTy::Str, Op::Str(text.to_string()))),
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
    pub(super) fn elem(&mut self, e: &HExpr) -> R<Reg> {
        if self.is_ref(&e.ty) {
            let v = self.arr_expr(e)?;
            Ok(self.owned(v))
        } else {
            self.expr(e)
        }
    }

    /// A string method ([`text_sig`]), its arguments evaluated in order
    /// and borrowed for the call.
    pub(super) fn text(&mut self, op: TextOp, args: &[HExpr], want: NTy) -> R<Reg> {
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
    pub(super) fn index(&mut self, e: &HExpr, t: NTy) -> R<Reg> {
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
    pub(super) fn field(&mut self, base: &HExpr, k: usize, t: NTy) -> R<Reg> {
        let b = self.arr_expr(base)?;
        if !matches!(self.out.ty(b.reg), NTy::Rec(_)) {
            return no("a field of something other than a record");
        }
        let r = self.def(t, Op::Field(b.reg, k));
        self.done(b);
        Ok(r)
    }

    /// Done with a value: a temporary is released.
    pub(super) fn done(&mut self, v: ArrVal) {
        if v.temp {
            self.emit(None, Op::Release(v.reg));
        }
    }

    /// An owned reference to the value: the temporary itself, or a new one.
    pub(super) fn owned(&mut self, v: ArrVal) -> Reg {
        if v.temp { v.reg } else { self.def(self.out.ty(v.reg), Op::ArrShare(v.reg)) }
    }

    /// `xs[i] = v`, `r.f = v` or `xs[i].f = v` (or `op=`) on an owned
    /// local. The index, then what `op=` changes (ADR 0133), then the value,
    /// are evaluated before the store's check, as in the C backend; in `for i in k..xs.count()` the store
    /// carries the same fact as a read. `xs[i].f = v` reads the element,
    /// sets its field and stores it back.
    pub(super) fn store(&mut self, place: &fastc_check::hir::Place, op: Option<Arith>, value: &HExpr) -> R<()> {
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
        // `x += v` reads `x` before it runs `v` (ADR 0133).
        let old = op.map(|_| match (at, field) {
            (Some((i, check)), None) => self.def(et, Op::ArrGet(target, i, from_end, check)),
            (Some((i, check)), Some(k)) => {
                let elt = self.def(whole, Op::ArrGet(target, i, from_end, check));
                let old = self.def(et, Op::Field(elt, k));
                self.emit(None, Op::Release(elt));
                old
            }
            (None, Some(k)) => self.def(et, Op::Field(target, k)),
            (None, None) => unreachable!("a path has a step"),
        });
        let mut v = self.elem(value)?;
        if let (Some(op), Some(old)) = (op, old) {
            v = self.arith(op, old, v, &value.ty)?;
        }
        match (at, field) {
            (Some((i, check)), None) => {
                self.emit(None, Op::ArrSet(target, i, v, from_end, check));
            }
            (None, Some(k)) => {
                self.emit(None, Op::SetField(target, k, v));
            }
            (Some((i, check)), Some(k)) => {
                let elt = self.def(whole, Op::ArrGet(target, i, from_end, check));
                self.emit(None, Op::SetField(elt, k, v));
                self.emit(None, Op::ArrSet(target, i, elt, from_end, check));
            }
            (None, None) => unreachable!("a path has a step"),
        }
        Ok(())
    }
}
