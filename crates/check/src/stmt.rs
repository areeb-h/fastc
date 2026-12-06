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
                } else if let Some(id) = self.lookup(cx, name) {
                    let l = &cx.locals[id];
                    let ty = l.ty.clone();
                    if !l.mutable {
                        let help = match l.kind {
                            LocalKind::Param => format!("parameters can't be changed; copy it first: `mut {name}2 = {name}`"),
                            LocalKind::LoopVar => "loop variables can't be changed; use a new name".to_string(),
                            LocalKind::Pattern | LocalKind::Caught => format!("names from a pattern can't be changed; copy it first: `mut {name}2 = {name}`"),
                            LocalKind::Var => format!("to change it, declare it with `mut {name} = …`; for a new value, use a new name"),
                        };
                        self.err(*name_span, format!("`{name}` is immutable"), help);
                        return None;
                    }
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
                    HStmtKind::Let { local: id, value: v }
                }
            }
            StmtKind::Let { name, name_span, mutable, ty, value } => {
                let declared = ty.as_ref().map(|t| self.resolve_type(t));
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
            StmtKind::Expr(e) => HStmtKind::Expr(self.expr(cx, e, None)),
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
            StmtKind::While { cond, body } => {
                let c = self.cond(cx, cond);
                cx.loops += 1;
                let b = self.block(cx, body);
                cx.loops -= 1;
                HStmtKind::While { cond: c, body: b }
            }
            StmtKind::For { var, var_span, iter, body } => {
                cx.scopes.push(Vec::new());
                let result = match &iter.kind {
                    ExprKind::Range { start, end, inclusive } => {
                        let s = self.expr(cx, start, Some(&Ty::Int));
                        let e = self.expr(cx, end, Some(&Ty::Int));
                        self.expect_ty(&s.ty, &Ty::Int, start.span, || "ranges are made of ints".into());
                        self.expect_ty(&e.ty, &Ty::Int, end.span, || "ranges are made of ints".into());
                        let v = (var != "_").then(|| self.declare(cx, var, *var_span, Ty::Int, LocalKind::LoopVar, false));
                        cx.loops += 1;
                        let b = self.block(cx, body);
                        cx.loops -= 1;
                        Some(HStmtKind::ForRange { var: v, start: s, end: e, inclusive: *inclusive, body: b })
                    }
                    _ => {
                        let a = self.expr(cx, iter, None);
                        let elem = match &a.ty {
                            Ty::Array(t) => Some((**t).clone()),
                            Ty::Error => None,
                            other => {
                                let help = if *other == Ty::Int { "use a range: `for i in 0..n`" } else { "" };
                                self.err(iter.span, format!("can't loop over {}", other.name()), help);
                                None
                            }
                        };
                        elem.map(|elem| {
                            let v = (var != "_").then(|| self.declare(cx, var, *var_span, elem, LocalKind::LoopVar, false));
                            cx.loops += 1;
                            let b = self.block(cx, body);
                            cx.loops -= 1;
                            HStmtKind::ForArray { var: v, arr: a, body: b }
                        })
                    }
                };
                self.pop_scope(cx);
                result?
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

    /// `x op= v`, `xs[i] = v`, `p.field = v`, and deeper paths like `p.xs[i].y += 1`.
    pub(crate) fn assign(&mut self, cx: &mut FnCx, target: &Expr, op: Option<BinOp>, value: &Expr, line: usize) -> Option<HStmt> {
        let Some((place, slot_ty)) = self.place(cx, target) else {
            self.expr(cx, value, None);
            return None;
        };
        let id = place.local;
        let name = cx.locals[id].name.clone();
        if !cx.locals[id].mutable {
            let root = if place.path.is_empty() { target.span } else { root_span(target) };
            self.err(root, format!("`{name}` is immutable"), format!("declare it with `mut {name} = …` to change it"));
            return None;
        }
        if !place.path.is_empty() {
            cx.locals[id].used = true;
        }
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
        Some(StmtKind::Return(_)) => true,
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
