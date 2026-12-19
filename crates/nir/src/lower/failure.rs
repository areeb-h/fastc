//! Failure: calls that can fail, `s.to_int()`, `?` and `catch`.

use super::*;

impl Lower<'_> {
    /// A call to a function that can fail, or `s.to_int()`, evaluated:
    /// the result register, its ok type (None for unit) and its error
    /// type (None for `to_int`, which gives nothing instead).
    pub(super) fn outcome(&mut self, value: &HExpr) -> R<(Reg, Option<NTy>, Option<NTy>)> {
        match &value.kind {
            HExprKind::Builtin(Builtin::Text(TextOp::ToInt), args) => {
                let [s] = args.as_slice() else { return no("to_int with several arguments") };
                let sv = self.arr_expr(s)?;
                let r = self.def(NTy::Opt(Scalar::I64), Op::ToInt(sv.reg));
                self.done(sv);
                Ok((r, Some(NTy::I64), None))
            }
            HExprKind::Builtin(Builtin::Map(fastc_check::hir::MapOp::Get), _) | HExprKind::Remove(..) => {
                let (r, v) = self.map_optional(value)?;
                Ok((r, Some(v), None))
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
    pub(super) fn try_value(&mut self, inner: &HExpr, want: Option<NTy>) -> R<Option<Reg>> {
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
    pub(super) fn catch_value(&mut self, value: &HExpr, bind: Option<LocalId>, handler: &HHandler, t: NTy) -> R<Reg> {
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
