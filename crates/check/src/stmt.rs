//! Blocks, statements and assignment.

use super::*;

impl Checker<'_> {
    pub(crate) fn block(&mut self, cx: &mut FnCx, b: &ast::Block) -> HBlock {
        cx.scopes.push(Vec::new());
        let stmts = b.stmts.iter().filter_map(|s| self.stmt(cx, s)).collect();
        self.pop_scope(cx);
        HBlock { stmts, end_line: self.line(Span::new(b.span.end as usize - 1, b.span.end as usize)) }
    }

    // ------------------------------------------------------------ statements

    pub(crate) fn stmt(&mut self, cx: &mut FnCx, s: &Stmt) -> Option<HStmt> {
        let line = self.line(s.span);
        let kind = match &s.kind {
            StmtKind::Set { name, name_span, value } => {
                if name == "_" {
                    let v = self.expr(cx, value, None);
                    HStmtKind::Expr(v)
                } else if !fastc_syntax::testing::is_assert_side(name) && self.lookup(cx, name).is_some() {
                    let (id, ty) = self.set_target(cx, name, *name_span)?;
                    let v = self.expr(cx, value, Some(&ty));
                    let v = self.fit(v, &ty, value.span, || format!("`{name}` holds {}", ty.name()));
                    HStmtKind::Assign { local: id, value: v }
                } else {
                    let v = self.expr(cx, value, None);
                    let Some(ty) = self.bindable(&v, value.span) else {
                        self.declare_broken(cx, name, *name_span);
                        return None;
                    };
                    let id = self.declare(cx, name, *name_span, ty, LocalKind::Var, false);
                    if fastc_syntax::testing::is_assert_side(name) {
                        cx.asserted.push((id, value.clone(), v.clone()));
                    }
                    HStmtKind::Let { local: id, value: v }
                }
            }
            StmtKind::Let { name, name_span, mutable, ty, value } => {
                let declared = ty.as_ref().map(|t| self.resolve_type(t));
                // One whose values would be too large is refused, and so is
                // the variable, with nothing more said of its value.
                if let (Some(d), Some(t)) = (&declared, ty) {
                    if self.refuse_too_large_value(d, t.span(), "a value of this type") {
                        self.declare_broken(cx, name, *name_span);
                        return None;
                    }
                }
                if self.lookup(cx, name).is_some() {
                    self.err(*name_span, format!("`{name}` is already declared"), "use a new name; fastc doesn't shadow bindings");
                    return None;
                }
                let v = self.expr(cx, value, declared.as_ref());
                let (v, ty) = match declared {
                    Some(t) => (self.fit(v, &t, value.span, || format!("`{name}` is declared as {}", t.name())), t),
                    None => {
                        let Some(ty) = self.bindable(&v, value.span) else {
                            self.declare_broken(cx, name, *name_span);
                            return None;
                        };
                        (v, ty)
                    }
                };
                let id = self.declare(cx, name, *name_span, ty, LocalKind::Var, *mutable);
                HStmtKind::Let { local: id, value: v }
            }
            StmtKind::Assign { target, op, value } => return self.assign(cx, target, *op, value, line),
            StmtKind::Expr(e) => {
                let outer = cx.statement_at.replace(e.span);
                let v = self.expr(cx, e, None);
                cx.statement_at = outer;
                HStmtKind::Expr(v)
            }
            StmtKind::If { cond, then, els } => {
                let c = self.cond(cx, cond);
                let t = self.block(cx, then);
                let e = els.as_ref().map(|e| match e.as_ref() {
                    ast::Else::Block(b) => self.block(cx, b),
                    ast::Else::If(s) => {
                        let st = self.stmt(cx, s);
                        HBlock { stmts: st.into_iter().collect(), end_line: line }
                    }
                });
                HStmtKind::If { cond: c, then: t, els: e }
            }
            StmtKind::Region { name, name_span, body } => {
                let site = FnSite { span: *name_span, module: self.current_module };
                HStmtKind::Region { name: name.clone(), site, body: self.block(cx, body) }
            }
            StmtKind::While { cond, body } => {
                let c = self.cond(cx, cond);
                cx.loops += 1;
                let b = self.block(cx, body);
                cx.loops -= 1;
                HStmtKind::While { cond: c, body: b }
            }
            StmtKind::For { pat, iter, body } => self.for_stmt(cx, pat, iter, body, line)?,
            StmtKind::Destructure { pat, value, mutable: false } if self.assigns_existing(cx, pat) => {
                self.tuple_assign(cx, crate::tuple_assign::Left::Pat(pat), value, line)?
            }
            StmtKind::Destructure { pat, value, mutable } => self.destructure(cx, pat, value, *mutable, line)?,
            StmtKind::TupleAssign { target, value } => self.tuple_assign(cx, crate::tuple_assign::Left::Expr(target), value, line)?,
            StmtKind::Fail(_) if !cx.lambdas.is_empty() && cx.failing_lambda().is_none() => {
                self.err(s.span, "`fail` can't leave a lambda", "give it a failing function type, like `fn(int) -> int fails E`, or write a named function");
                return None;
            }
            StmtKind::Fail(value) => self.failed(cx, value),
            StmtKind::Return(_) if cx.open_transaction().is_some() => {
                self.err(s.span, "`return` can't leave a `transaction` block",
                    "end the block, then return: give the block a value, `x = transaction db as tx { … }`, and return it after (transaction.early_exit)");
                return None;
            }
            StmtKind::Return(_) if !cx.lambdas.is_empty() => {
                self.err(s.span, "`return` can't leave a lambda", "a lambda gives its body's value; for more, write a named function");
                return None;
            }
            StmtKind::Return(value) => {
                let ret = cx.ret.clone();
                match value {
                    Some(e) => self.returned(cx, e, false),
                    None => {
                        if ret != Ty::Unit && !ret.has_error() {
                            self.err(s.span, format!("`return` needs a value of type {}", ret.name()), "");
                        }
                        HStmtKind::Return(None)
                    }
                }
            }
            StmtKind::IfLet { name, name_span, value, then, els } => self.if_let(cx, name, *name_span, value, then, els.as_ref())?,
            StmtKind::Break | StmtKind::Continue => {
                if cx.loops == 0 && cx.open_transaction().is_some() {
                    let w = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                    self.err(s.span, format!("`{w}` can't leave a `transaction` block"),
                        "end the block, then leave the loop: give the block a value and test it after (transaction.early_exit)");
                    return None;
                }
                if cx.loops == 0 {
                    let w = if matches!(s.kind, StmtKind::Break) { "break" } else { "continue" };
                    self.err(s.span, format!("`{w}` outside of a loop"), "");
                    return None;
                }
                if matches!(s.kind, StmtKind::Break) {
                    HStmtKind::Break
                } else {
                    HStmtKind::Continue
                }
            }
        };
        Some(HStmt { kind, line })
    }

    /// The type a new binding gets from its value, or an error.
    pub(crate) fn bindable(&mut self, v: &HExpr, span: Span) -> Option<Ty> {
        match &v.ty {
            // A `match` whose block arm ends without a value (ADR 0075).
            Ty::Unit if matches!(&v.kind, HExprKind::Match { arms, .. } if arms.iter().any(|a| matches!(a.body, HArmBody::Block(_)))) => {
                self.err(span, "this `match` gives no value, so it can't be bound to a name",
                    "a `{ … }` arm gives its last line: end each with the value it gives, or leave with `return`, `fail`, `break` or `continue`");
                None
            }
            Ty::Unit => {
                self.err(span, "this returns nothing, so it can't be bound to a name", "call it on its own line");
                None
            }
            t if t.has_error() => None,
            t => Some(t.clone()),
        }
    }

    /// A name whose value had an error: declared anyway, so its uses don't
    /// report "not defined" too.
    fn declare_broken(&mut self, cx: &mut FnCx, name: &str, span: Span) {
        let id = self.declare(cx, name, span, Ty::Error, LocalKind::Var, false);
        cx.locals[id].used = true;
    }

    /// An existing variable `name = …` changes: it must be `mut` and not
    /// one a lambda captured. Its id and type, or `None` after reporting.
    pub(crate) fn set_target(&mut self, cx: &mut FnCx, name: &str, span: Span) -> Option<(LocalId, Ty)> {
        let id = self.lookup(cx, name)?;
        if self.captured(cx, id) {
            self.captured_err(cx, id, span, name);
            return None;
        }
        let l = &cx.locals[id];
        let ty = l.ty.clone();
        if !l.mutable {
            let help = match l.kind {
                LocalKind::Param => param_help(name, &ty),
                LocalKind::LoopVar => "loop variables can't be changed; use a new name".to_string(),
                LocalKind::Pattern | LocalKind::Caught => format!("names from a pattern can't be changed; copy it first: `mut {name}2 = {name}`"),
                LocalKind::Var => format!("to change it, declare it with `mut {name} = …`; for a new value, use a new name"),
            };
            self.err(span, format!("`{name}` is immutable"), help);
            return None;
        }
        Some((id, ty))
    }

    /// The place `xs[i] = …`, `p.field = …` or `x op= …` changes: its root
    /// must be `mut` and not captured. The place and the type it holds, or
    /// `None` after reporting.
    pub(crate) fn place_target(&mut self, cx: &mut FnCx, target: &Expr) -> Option<(Place, Ty)> {
        let (place, slot_ty) = self.place(cx, target)?;
        let id = place.local;
        let name = cx.locals[id].name.clone();
        if self.captured(cx, id) {
            let root = if place.path.is_empty() { target.span } else { root_span(target) };
            self.captured_err(cx, id, root, &name);
            return None;
        }
        if !cx.locals[id].mutable {
            let root = if place.path.is_empty() { target.span } else { root_span(target) };
            let help = if cx.locals[id].kind == LocalKind::Param { param_help(&name, &cx.locals[id].ty) } else { format!("declare it with `mut {name} = …` to change it") };
            self.err(root, format!("`{name}` is immutable"), help);
            return None;
        }
        if !place.path.is_empty() {
            cx.locals[id].used = true;
        }
        Some((place, slot_ty))
    }

    /// `x op= v`, `xs[i] = v`, `p.field = v`, and deeper paths like `p.xs[i].y += 1`.
    pub(crate) fn assign(&mut self, cx: &mut FnCx, target: &Expr, op: Option<BinOp>, value: &Expr, line: usize) -> Option<HStmt> {
        let Some((place, slot_ty)) = self.place_target(cx, target) else {
            self.expr(cx, value, None);
            return None;
        };
        let id = place.local;
        if slot_ty.has_error() {
            self.expr(cx, value, None);
            return None;
        }
        let v = self.expr(cx, value, Some(&slot_ty));
        let kind = match op {
            None => {
                let v = self.fit(v, &slot_ty, value.span, || format!("the target holds {}", slot_ty.name()));
                if place.path.is_empty() {
                    HStmtKind::Assign { local: id, value: v }
                } else {
                    HStmtKind::PlaceSet { place, value: v }
                }
            }
            Some(op) if crate::operator::Op::of_binary(op).is_some() && Self::takes_operator(&slot_ty) && !v.ty.has_error() => {
                // `x += y` on a record, sum or type parameter is
                // `x = x + y`, the operator a function (ADR 0120).
                let o = crate::operator::Op::of_binary(op).expect("an operator");
                if place.path.iter().any(|s| !matches!(s, Step::Field(_))) {
                    self.err(target.span, format!("`{}=` on {} changes a variable or a field", o.symbol(), slot_ty.name()),
                        format!("write it out: `x = x {} y`", o.symbol()));
                    return None;
                }
                // As for numbers, the value first, then the target read.
                let held = self.declare(cx, "_operand", value.span, v.ty.clone(), LocalKind::Var, false);
                cx.locals[held].used = true;
                cx.scopes.last_mut().expect("a scope").retain(|&l| l != held);
                let operand = HExpr { kind: HExprKind::Local(held), ty: v.ty.clone() };
                let read = if place.path.is_empty() {
                    HExpr { kind: HExprKind::Local(id), ty: slot_ty.clone() }
                } else {
                    self.expr(cx, target, None)
                };
                let span = target.span.to(value.span);
                let (kind, ty) = self.operator_call(o, vec![read, operand], span);
                if ty.has_error() {
                    return None;
                }
                let call = HExpr { kind, ty: ty.clone() };
                let kind = HExprKind::Inline { binds: vec![(held, v)], body: Box::new(call), at: At::NONE };
                if ty != slot_ty {
                    self.err(span, format!("`{}=` can't pass on a failure: {}'s `{}` can fail", o.symbol(), slot_ty.name(), o.function()),
                        format!("write it out: `x = (x {} y)?`", o.symbol()));
                    return None;
                }
                let v = HExpr { kind, ty };
                if place.path.is_empty() {
                    HStmtKind::Assign { local: id, value: v }
                } else {
                    HStmtKind::PlaceSet { place, value: v }
                }
            }
            Some(op) if matches!(slot_ty, Ty::Decimal(_)) && !v.ty.has_error() => {
                // The result has more digits than the target, so a
                // compound assignment would hide a check.
                let Ty::Decimal(d) = &slot_ty else { unreachable!() };
                let sym = op.text();
                self.err(target.span, format!("`{sym}=` on a decimal gives more digits than {} holds", slot_ty.name()),
                    format!("write the check: `x = (x {sym} y).fit({}, {})`", d.digits, d.scale));
                return None;
            }
            Some(op) => {
                let arith = self.arith_op(op, &slot_ty, &v.ty, target.span, value.span)?;
                if (arith == Arith::IntDivFloat) && slot_ty == Ty::Int {
                    self.err(target.span, "`/=` on an int would make a float", "use `//=`-style integer division: `x = x // n`");
                    return None;
                }
                if place.path.is_empty() {
                    HStmtKind::Compound { local: id, op: arith, value: v }
                } else {
                    HStmtKind::PlaceCompound { place, op: arith, value: v }
                }
            }
        };
        Some(HStmt { kind, line })
    }

    pub(crate) fn cond(&mut self, cx: &mut FnCx, e: &Expr) -> HExpr {
        let v = self.expr(cx, e, Some(&Ty::Bool));
        if v.ty != Ty::Bool && !v.ty.has_error() {
            let help = match &v.ty {
                Ty::Int | Ty::Float => "compare explicitly, like `x != 0`",
                Ty::Str => "compare explicitly, like `s.count() > 0`",
                Ty::Array(_) => "compare explicitly, like `xs.count() > 0`",
                Ty::Map(..) => "compare explicitly, like `m.count() > 0`",
                _ => "",
            };
            self.err(e.span, format!("a condition must be a bool, found {}", v.ty.name()), help);
        }
        v
    }

    // ------------------------------------------------------------ expressions
}

/// The variable at the root of a place expression, for error locations.
fn root_span(e: &Expr) -> Span {
    match &e.kind {
        ExprKind::Field { base, .. } | ExprKind::Index(base, _) => root_span(base),
        _ => e.span,
    }
}

/// Does every path through these statements end in `return`?
pub(crate) fn block_returns(stmts: &[Stmt]) -> bool {
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Fail(_)) => true,
        Some(StmtKind::Region { body, .. }) => block_returns(&body.stmts),
        Some(StmtKind::IfLet { then, els: Some(els), .. }) => block_returns(&then.stmts) && block_returns(&els.stmts),
        // Every arm returns; the checker makes sure the arms cover every value.
        Some(StmtKind::Expr(Expr { kind: ExprKind::Match { arms, .. }, .. })) => {
            arms.iter().all(|a| matches!(&a.body, ast::ArmBody::Block(b) if block_returns(&b.stmts)))
        }
        Some(StmtKind::If { then, els: Some(els), .. }) => {
            block_returns(&then.stmts)
                && match els.as_ref() {
                    ast::Else::Block(b) => block_returns(&b.stmts),
                    ast::Else::If(s) => block_returns(std::slice::from_ref(s)),
                }
        }
        _ => false,
    }
}

/// Whether `stmts` leave on every path, so they give no value: with
/// `return` or `fail` (`block_returns`), or with `break` or `continue`,
/// also through `if`, `if let` and `match` whose every branch leaves. Not
/// for a function's end, where `break` and `continue` can't be.
pub(crate) fn block_leaves(stmts: &[Stmt]) -> bool {
    match stmts.last().map(|s| &s.kind) {
        Some(StmtKind::Return(_) | StmtKind::Fail(_) | StmtKind::Break | StmtKind::Continue) => true,
        Some(StmtKind::Region { body, .. }) => block_leaves(&body.stmts),
        Some(StmtKind::IfLet { then, els: Some(els), .. }) => block_leaves(&then.stmts) && block_leaves(&els.stmts),
        Some(StmtKind::Expr(Expr { kind: ExprKind::Match { arms, .. }, .. })) => {
            arms.iter().all(|a| matches!(&a.body, ast::ArmBody::Block(b) if block_leaves(&b.stmts)))
        }
        Some(StmtKind::If { then, els: Some(els), .. }) => {
            block_leaves(&then.stmts)
                && match els.as_ref() {
                    ast::Else::Block(b) => block_leaves(&b.stmts),
                    ast::Else::If(s) => block_leaves(std::slice::from_ref(s)),
                }
        }
        _ => false,
    }
}

/// The help for changing an immutable parameter: copy it, or take the
/// caller's variable as a `mut` parameter (ADR 0073).
pub(crate) fn param_help(name: &str, ty: &Ty) -> String {
    format!("parameters can't be changed; copy it first, `mut {name}2 = {name}`, or write `{name}: mut {}` to change the caller's variable", ty.name())
}
