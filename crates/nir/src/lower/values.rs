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
            // A tuple local set by `let` is a register per field: a value
            // of it is built from them.
            HExprKind::Local(_) if self.tuple_local(e).is_some() => temp(self.tuple_value(e, t)?),
            HExprKind::Local(id) => ArrVal { reg: self.local(*id)?, temp: false },
            HExprKind::Tuple(_) => temp(self.tuple_value(e, t)?),
            HExprKind::Call(..) => temp(self.call(e, Some(t))?.expect("a call with a result")),
            HExprKind::Array(items) => {
                let r = self.literal(t, items.len());
                for item in items {
                    let v = self.elem(item)?;
                    self.emit(None, Op::ArrPush(r, v));
                }
                temp(r)
            }
            HExprKind::Str(text) => temp(self.def(NTy::Str, Op::Str(text.to_string()))),
            HExprKind::Interp(pieces) => {
                let mut held = vec![];
                let out = self.line(&Self::items(pieces), &mut held)?;
                let r = self.def(NTy::Str, Op::Interp(out));
                for v in held {
                    self.done(v);
                }
                temp(r)
            }
            HExprKind::Builtin(Builtin::Text(op), args) => temp(self.text(*op, args, t)?),
            HExprKind::Index { .. } => temp(self.index(e, t)?),
            HExprKind::Map(entries) => temp(self.map_value(entries, t)?),
            HExprKind::Key { map, key } => temp(self.key_read(map, key, t)?),
            HExprKind::Builtin(Builtin::Map(op), args) => temp(self.map_builtin(*op, args, t)?),
            // A tuple local's field is read in place, as a local is.
            HExprKind::Field(base, k) if self.tuple_local(base).is_some_and(|r| r.len() > *k) => ArrVal { reg: self.tuple_local(base).expect("checked")[*k], temp: false },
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
            HExprKind::Builtin(b, args) => match self.array_builtin(*b, args, t)? {
                Some(r) => temp(r),
                None => return no(format!("the array builtin {b:?}")),
            },
            other => return no(format!("array expression {}", variant(&format!("{other:?}")))),
        })
    }

    /// A new array for a literal of `n` elements, sized for them as the
    /// C backend sizes it.
    pub(super) fn literal(&mut self, t: NTy, n: usize) -> Reg {
        if n == 0 {
            return self.def(t, Op::ArrNew);
        }
        let n = self.def(NTy::I64, Op::Const(n as i64));
        self.def(t, Op::ArrNewCap(n))
    }

    /// The pieces of one line or string, in order: holes are evaluated in
    /// order, a string hole held in `held` until the caller is done with
    /// the pieces. A hole that calls a function with an `__into` version
    /// is written through it ([`Piece::Call`]), as the C backend writes
    /// it, when no later hole could do anything (each is a literal or a
    /// local): the call runs when the pieces are formatted, after the
    /// holes before it were evaluated, as in the C backend.
    pub(super) fn line(&mut self, items: &[(Option<&HExpr>, &str, Option<Spec>)], held: &mut Vec<ArrVal>) -> R<Vec<Piece>> {
        let quiet = |e: &HExpr| matches!(e.kind, HExprKind::Local(_) | HExprKind::Int(_) | HExprKind::Float(_) | HExprKind::Bool(_) | HExprKind::Str(_));
        let mut out = vec![];
        for (k, (hole, text, spec)) in items.iter().enumerate() {
            let Some(h) = hole else {
                out.push(Piece::Lit((*text).to_owned()));
                continue;
            };
            let later_quiet = items[k + 1..].iter().all(|(h, ..)| h.is_none_or(quiet));
            match &h.kind {
                HExprKind::Call(index, args)
                    if spec.is_none()
                        && later_quiet
                        && h.ty == Ty::Str
                        && self.writers.contains(index)
                        && self.prog.fns[*index].errs.is_none()
                        && args.iter().all(|a| matches!(a.ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Str) || self.is_ref(&a.ty)) =>
                {
                    if !callable(self.prog, *index) {
                        return no(format!("a call to `{}`, outside the subset", self.prog.fns[*index].name));
                    }
                    let mut regs = vec![];
                    for a in args {
                        if self.is_ref(&a.ty) {
                            // Borrowed for the call.
                            let v = self.arr_expr(a)?;
                            held.push(v);
                            regs.push(v.reg);
                        } else {
                            regs.push(self.value(a, held)?);
                        }
                    }
                    out.push(Piece::Call(*index, regs));
                }
                _ => {
                    let r = self.value(h, held)?;
                    out.push(Piece::Val(r, *spec));
                }
            }
        }
        Ok(out)
    }

    /// An interpolation's pieces as [`Self::line`]'s items.
    pub(super) fn items(pieces: &[HPiece]) -> Vec<(Option<&HExpr>, &str, Option<Spec>)> {
        pieces
            .iter()
            .map(|p| match p {
                HPiece::Lit(text) => (None, text.as_str(), None),
                HPiece::Hole(h, spec) => (Some(h), "", spec.map(|s| Spec { align: s.align, width: s.width, prec: s.prec })),
            })
            .collect()
    }

    /// An int, float, bool or string to format; a string is held in
    /// `held`.
    pub(super) fn value(&mut self, h: &HExpr, held: &mut Vec<ArrVal>) -> R<Reg> {
        Ok(if h.ty == Ty::Str || matches!(h.ty, Ty::Array(_)) {
            let v = self.arr_expr(h)?;
            held.push(v);
            if matches!(self.out.ty(v.reg), NTy::ArrNarrow(_)) {
                return no("formatting a narrowed [int]");
            }
            v.reg
        } else if matches!(h.ty, Ty::Int | Ty::Float | Ty::Bool) {
            self.expr(h)?
        } else {
            return no(format!("formatting a {:?}", h.ty));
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
        if matches!(base.ty, Ty::Tuple(_)) {
            return self.tuple_field(base, k, t);
        }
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
    /// local. The index, then the value, are evaluated before the store's
    /// check, as in the C backend; in `for i in k..xs.count()` the store
    /// carries the same fact as a read. `xs[i].f = v` reads the element,
    /// sets its field and stores it back.
    pub(super) fn store(&mut self, place: &fastc_check::hir::Place, op: Option<Arith>, value: &HExpr) -> R<()> {
        let lt = &self.f.locals[place.local].ty;
        let Some(lty) = nir_ty(self.prog, lt) else { return no(format!("a store into a {lt:?}")) };
        let target = self.local(place.local)?;
        if self.is_param(target) {
            return no("a store into a parameter");
        }
        if let [Step::Key(key)] = place.path.as_slice() {
            return self.map_store(target, key, op, value);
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
                // Stored in place, as the C backend stores it; a compound
                // store reads the old field through the element, lent.
                if let Some(op) = op {
                    let elt = self.def(whole, Op::ArrGet(target, i, from_end, check));
                    let old = self.def(et, Op::Field(elt, k));
                    self.emit(None, Op::Release(elt));
                    v = self.arith(op, old, v, &value.ty)?;
                }
                self.emit(None, Op::ArrSetField(target, i, k, v, from_end, check));
            }
            (None, None) => unreachable!("a path has a step"),
        }
        Ok(())
    }
}
