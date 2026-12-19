//! Tuples. A tuple local is held as one register per field, as if each
//! field were its own local; `(a, b) = pair` reads them. Only where a
//! tuple crosses a call (a result, or a call giving one) is it a value of
//! its own ([`NTy::Tup`]), built by [`Op::TupNew`] and taken apart at
//! once by [`Op::TupGet`]. Tuple parameters, arrays of tuples, optional
//! tuples and comparisons of tuples stay on the C backend.

use super::*;

impl Lower<'_> {
    /// The registers of a tuple local, if `e` is one.
    pub(super) fn tuple_local(&self, e: &HExpr) -> Option<Vec<Reg>> {
        match e.kind {
            HExprKind::Local(id) => self.tuples.get(&id).cloned(),
            _ => None,
        }
    }

    /// A tuple expression, evaluated: one owned value per field (a scalar,
    /// or an owned reference).
    pub(super) fn tuple(&mut self, e: &HExpr) -> R<Vec<Reg>> {
        let Ty::Tuple(ts) = &e.ty else { return no(format!("a value of type {:?}", e.ty)) };
        if ts.iter().any(|t| nir_ty(self.prog, t).is_none_or(|t| matches!(t, NTy::Map(..)))) {
            return no(format!("a value of type {:?}", e.ty));
        }
        match &e.kind {
            HExprKind::Tuple(items) => items.iter().map(|x| self.elem(x)).collect(),
            HExprKind::Local(id) => {
                let Some(regs) = self.tuples.get(id).cloned() else { return no("a tuple local read before it is set") };
                Ok(regs
                    .into_iter()
                    .map(|r| {
                        let t = self.out.ty(r);
                        self.def(t, if t.is_ref() { Op::ArrShare(r) } else { Op::Copy(r) })
                    })
                    .collect())
            }
            HExprKind::Call(index, _) => {
                if self.prog.fns[*index].errs.is_some() {
                    return no("a tuple from a call that can fail, without `?`");
                }
                let t = self.call(e, Some(NTy::Tup(*index as u32)))?.expect("a call with a result");
                Ok(self.unpack(t))
            }
            HExprKind::Try(inner) => {
                let HExprKind::Call(index, _) = &inner.kind else { return no("a `?` on a tuple that isn't a call's") };
                let t = self.try_value(inner, Some(NTy::Tup(*index as u32)))?.expect("a value");
                Ok(self.unpack(t))
            }
            other => no(format!("tuple expression {}", variant(&format!("{other:?}")))),
        }
    }

    /// Every field of a call's tuple, moved out in order: the tuple ends
    /// with the last.
    fn unpack(&mut self, t: Reg) -> Vec<Reg> {
        let NTy::Tup(index) = self.out.ty(t) else { unreachable!("a tuple register") };
        let fields = tup_fields(self.prog, index).expect("callable");
        fields.into_iter().enumerate().map(|(k, ft)| self.def(ft, Op::TupGet(t, k))).collect()
    }

    /// `t.k` on a tuple: a local's field read (a reference shared), or
    /// the field of a tuple evaluated, the rest released.
    pub(super) fn tuple_field(&mut self, base: &HExpr, k: usize, t: NTy) -> R<Reg> {
        if let Some(regs) = self.tuple_local(base) {
            let r = *regs.get(k).ok_or_else(|| Unsupported("a field past a tuple's".into()))?;
            return Ok(self.def(t, if t.is_ref() { Op::ArrShare(r) } else { Op::Copy(r) }));
        }
        let regs = self.tuple(base)?;
        let mut out = None;
        for (j, r) in regs.into_iter().enumerate() {
            if j == k {
                out = Some(r);
            } else if self.out.ty(r).is_ref() {
                self.emit(None, Op::Release(r));
            }
        }
        out.ok_or_else(|| Unsupported("a field past a tuple's".into()))
    }

    /// `t = (a, b)` or a `let` of a tuple local: the new values first,
    /// then each field's register set (an owned one released first when
    /// it is assigned again).
    pub(super) fn tuple_set(&mut self, local: LocalId, value: &HExpr, first: bool) -> R<()> {
        let vals = self.tuple(value)?;
        match self.tuples.get(&local).cloned() {
            Some(regs) if !first => {
                for (r, v) in regs.into_iter().zip(vals) {
                    if self.out.ty(r).is_ref() {
                        self.emit(None, Op::Release(r));
                        self.emit(Some(r), Op::Move(v));
                    } else {
                        self.emit(Some(r), Op::Copy(v));
                    }
                }
            }
            Some(_) => return no("a tuple local set twice by `let`"),
            None if !first => return no("a tuple local assigned before it is set"),
            None => {
                let mut regs = vec![];
                for v in vals {
                    let t = self.out.ty(v);
                    let r = self.reg(t);
                    self.emit(Some(r), if t.is_ref() { Op::Move(v) } else { Op::Copy(v) });
                    if t.is_ref() {
                        self.scopes.last_mut().expect("inside a block").push(r);
                    }
                    regs.push(r);
                }
                self.tuples.insert(local, regs);
            }
        }
        Ok(())
    }

    /// The tuple this function returns, built from `e`.
    pub(super) fn tuple_result(&mut self, e: &HExpr) -> R<Reg> {
        let vals = self.tuple(e)?;
        Ok(self.def(NTy::Tup(self.out.hir as u32), Op::TupNew(vals)))
    }
}
