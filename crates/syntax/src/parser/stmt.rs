//! Blocks and statements.

use super::*;

impl Parser {
    pub(super) fn block(&mut self) -> PResult<Block> {
        self.nested(|p| p.block_inner())
    }

    fn block_inner(&mut self) -> PResult<Block> {
        let start = self.expect_sym(Sym::LBrace, "to start a block")?;
        let mut stmts = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) || *self.peek() == Tok::Eof {
                break;
            }
            match self.stmt() {
                Ok(s) => {
                    stmts.push(s);
                    match self.peek() {
                        Tok::Newline => {
                            self.bump();
                        }
                        Tok::Sym(Sym::RBrace) | Tok::Eof => {}
                        t => {
                            let found = Self::describe(t);
                            let span = self.span();
                            let _: PResult<()> = self.error(span, format!("expected a new line after the statement, found {found}"), "put each statement on its own line");
                            self.synchronize();
                        }
                    }
                }
                Err(()) => self.synchronize(),
            }
        }
        let end = self.expect_sym(Sym::RBrace, "to close the block")?;
        Ok(Block { stmts, span: start.to(end) })
    }

    pub(super) fn stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Kw(Kw::Mut) => {
                self.bump();
                let (name, name_span) = self.ident("a variable name")?;
                let ty = if self.eat_sym(Sym::Colon) { Some(self.type_expr()?) } else { None };
                self.expect_sym(Sym::Eq, "after the variable name")?;
                let value = self.expr()?;
                StmtKind::Let { name, name_span, mutable: true, ty, value }
            }
            Tok::Ident(name) if matches!(name.as_str(), "let" | "var" | "const") && matches!(self.peek_at(1), Tok::Ident(_)) => {
                let span = self.span();
                return self.error(span, format!("`{name}` is not a keyword in fastc"), "write `x = 1` for a binding, `mut x = 1` for a mutable one");
            }
            Tok::Ident(name) if *self.peek_at(1) == Tok::Sym(Sym::Colon) => {
                let name_span = self.bump().span;
                self.bump(); // :
                let ty = Some(self.type_expr()?);
                self.expect_sym(Sym::Eq, "after the type")?;
                let value = self.expr()?;
                StmtKind::Let { name, name_span, mutable: false, ty, value }
            }
            Tok::Kw(Kw::If) => return self.if_stmt(),
            Tok::Kw(Kw::While) => {
                self.bump();
                let cond = self.expr()?;
                let body = self.block()?;
                StmtKind::While { cond, body }
            }
            Tok::Kw(Kw::For) => {
                self.bump();
                let pat = self.pattern()?;
                if !self.eat_kw(Kw::In) {
                    let span = self.span();
                    return self.error(span, "expected `in` after the loop variable", "write `for x in xs { … }` or `for i in 0..n { … }`");
                }
                let iter = self.expr()?;
                let body = self.block()?;
                StmtKind::For { pat, iter, body }
            }
            Tok::Kw(Kw::Return) => {
                self.bump();
                if matches!(self.peek(), Tok::Newline | Tok::Sym(Sym::RBrace) | Tok::Eof) {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::Kw(Kw::Break) => {
                self.bump();
                StmtKind::Break
            }
            Tok::Kw(Kw::Continue) => {
                self.bump();
                StmtKind::Continue
            }
            Tok::Kw(Kw::Fn) => {
                let span = self.span();
                return self.error(span, "functions can only be declared at the top level", "move this `fn` outside the function body");
            }
            _ => {
                let e = self.expr()?;
                let op = match self.peek() {
                    Tok::Sym(Sym::Eq) => Some(None),
                    Tok::Sym(Sym::PlusEq) => Some(Some(BinOp::Add)),
                    Tok::Sym(Sym::MinusEq) => Some(Some(BinOp::Sub)),
                    Tok::Sym(Sym::StarEq) => Some(Some(BinOp::Mul)),
                    Tok::Sym(Sym::SlashEq) => Some(Some(BinOp::Div)),
                    Tok::Sym(Sym::AmpEq) => Some(Some(BinOp::BitAnd)),
                    Tok::Sym(Sym::BarEq) => Some(Some(BinOp::BitOr)),
                    Tok::Sym(Sym::CaretEq) => Some(Some(BinOp::BitXor)),
                    Tok::Sym(Sym::ShlEq) => Some(Some(BinOp::Shl)),
                    Tok::Sym(Sym::ShrEq) => Some(Some(BinOp::Shr)),
                    _ => None,
                };
                match op {
                    None => StmtKind::Expr(e),
                    Some(op) => {
                        let op_span = self.bump().span;
                        let value = self.expr()?;
                        match (&e.kind, op) {
                            (ExprKind::Tuple(_), None) => match destructure_pat(&e) {
                                Some(pat) => StmtKind::Destructure { pat, value },
                                None => return self.error(e.span, "can't unpack into this", "the left side lists names, `_` or tuples of them: `(a, (b, _)) = …`"),
                            },
                            (ExprKind::Name(name), None) => StmtKind::Set { name: name.clone(), name_span: e.span, value },
                            (ExprKind::Name(_), Some(_)) | (ExprKind::Index(..) | ExprKind::Field { .. }, _) => StmtKind::Assign { target: e, op, value },
                            _ => return self.error(op_span, "can't assign to this", "the left side of `=` must be a variable, `xs[i]` or `p.field`"),
                        }
                    }
                }
            }
        };
        Ok(Stmt { kind, span: start.to(self.prev_span()) })
    }

    pub(super) fn if_stmt(&mut self) -> PResult<Stmt> {
        self.nested(|p| p.if_stmt_inner())
    }

    fn if_stmt_inner(&mut self) -> PResult<Stmt> {
        let start = self.bump().span; // if
        if matches!(self.peek(), Tok::Ident(w) if w == "let") && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump(); // let
            let (name, name_span) = self.ident("a name")?;
            self.expect_sym(Sym::Eq, "after the name in `if let`")?;
            let value = self.expr()?;
            let then = self.block()?;
            let els = if self.eat_kw(Kw::Else) {
                if self.is_kw(Kw::If) {
                    let s = self.if_stmt()?;
                    let span = s.span;
                    Some(Block { stmts: vec![s], span })
                } else {
                    Some(self.block()?)
                }
            } else {
                None
            };
            return Ok(Stmt { kind: StmtKind::IfLet { name, name_span, value, then, els }, span: start.to(self.prev_span()) });
        }
        let cond = self.expr()?;
        if self.eat_kw(Kw::Then) {
            // `if c then a else b` used as a statement
            let e = self.if_expr_rest(start, cond)?;
            let span = e.span;
            return Ok(Stmt { kind: StmtKind::Expr(e), span });
        }
        let then = self.block()?;
        let els = if self.eat_kw(Kw::Else) {
            if self.is_kw(Kw::If) {
                Some(Box::new(Else::If(self.if_stmt()?)))
            } else {
                Some(Box::new(Else::Block(self.block()?)))
            }
        } else {
            None
        };
        Ok(Stmt { kind: StmtKind::If { cond, then, els }, span: start.to(self.prev_span()) })
    }

    pub(super) fn if_expr_rest(&mut self, start: Span, cond: Expr) -> PResult<Expr> {
        self.skip_newlines();
        let a = self.expr()?;
        self.skip_newlines();
        if !self.eat_kw(Kw::Else) {
            let span = self.span();
            return self.error(span, "`if … then …` needs an `else` when used as a value", "write `if c then a else b`");
        }
        self.skip_newlines();
        let b = self.expr()?;
        let span = start.to(b.span);
        Ok(Expr { kind: ExprKind::IfElse(Box::new(cond), Box::new(a), Box::new(b)), span })
    }
}

/// The pattern written as the tuple on the left of `(a, b) = value`.
fn destructure_pat(e: &Expr) -> Option<Pat> {
    let kind = match &e.kind {
        ExprKind::Name(n) if n == "_" => PatKind::Wild,
        ExprKind::Name(n) => PatKind::Bind(n.clone()),
        ExprKind::Tuple(items) => PatKind::Tuple(items.iter().map(destructure_pat).collect::<Option<_>>()?),
        _ => return None,
    };
    Some(Pat { kind, span: e.span })
}
