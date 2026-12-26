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

    // Contextual loop delimiter: existing identifiers named do remain valid.
    fn loop_body(&mut self) -> PResult<Block> {
        if matches!(self.peek(), Tok::Ident(n) if n == "do") {
            self.bump();
            self.inline_body()
        } else {
            self.block()
        }
    }

    fn inline_body(&mut self) -> PResult<Block> {
        self.skip_newlines();
        let s = self.nested(|p| p.stmt())?;
        let span = s.span;
        Ok(Block { stmts: vec![s], span })
    }

    pub(super) fn stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Kw(Kw::Mut) => {
                self.bump();
                // `mut (a, b) = …` (ADR 0102) and `mut Point(x, y) = …` (ADR 0055).
                let record = matches!(self.peek(), Tok::Ident(n) if n.starts_with(|c: char| c.is_ascii_uppercase())) && *self.peek_at(1) == Tok::Sym(Sym::LParen);
                if self.is_sym(Sym::LParen) || record {
                    return self.mut_unpack(start);
                }
                let (name, name_span) = self.ident("a variable name")?;
                let ty = if self.eat_sym(Sym::Colon) { Some(self.type_expr()?) } else { None };
                self.expect_sym(Sym::Eq, "after the variable name")?;
                let value = self.expr()?;
                StmtKind::Let { name, name_span, mutable: true, ty, value }
            }
            Tok::Ident(name) if matches!(name.as_str(), "let" | "var" | "const") && matches!(self.peek_at(1), Tok::Ident(_) | Tok::Kw(Kw::Mut)) => {
                let span = self.span();
                let help = if *self.peek_at(1) == Tok::Kw(Kw::Mut) {
                    "write `mut x = 1` for a mutable binding (fastc has no `let`)"
                } else {
                    "write `x = 1` for a binding, `mut x = 1` for a mutable one"
                };
                return self.error(span, format!("`{name}` is not a keyword in fastc"), help);
            }
            Tok::Ident(name) if name == "try" && *self.peek_at(1) == Tok::Sym(Sym::LBrace) => {
                let span = self.span();
                return self.error(span, "`try` is not a keyword in fastc", "handle failures on the call: `expr catch fallback` or `expr catch e { … }`");
            }
            Tok::Ident(name) if name == "switch" && !matches!(self.peek_at(1), Tok::Sym(Sym::LParen | Sym::Eq | Sym::Dot | Sym::Colon) | Tok::Newline | Tok::Eof) => {
                let span = self.span();
                return self.error(span, "`switch` is not a keyword in fastc", "use `match`: `match x { 1 => … }`");
            }
            Tok::Sym(Sym::SlashSlash) => {
                let span = self.span();
                return self.error(span, "`//` is integer division in fastc, not a comment", "comments start with `#`");
            }
            Tok::Ident(name) if *self.peek_at(1) == Tok::Sym(Sym::Colon) => {
                let name_span = self.bump().span;
                self.bump(); // :
                let ty = Some(self.type_expr()?);
                self.expect_sym(Sym::Eq, "after the type")?;
                let value = self.expr()?;
                StmtKind::Let { name, name_span, mutable: false, ty, value }
            }
            Tok::Ident(word) if word == "region" && matches!(self.peek_at(1), Tok::Ident(_)) && *self.peek_at(2) == Tok::Sym(Sym::LBrace) => {
                self.bump();
                let (name, name_span) = self.ident("the region's name")?;
                let body = self.block()?;
                StmtKind::Region { name, name_span, body }
            }
            Tok::Kw(Kw::If) => return self.if_stmt(),
            Tok::Kw(Kw::Assert) => return self.assert_stmt(),
            Tok::Kw(Kw::While) => {
                self.bump();
                let cond = self.head_expr()?;
                let body = self.loop_body()?;
                StmtKind::While { cond, body }
            }
            Tok::Kw(Kw::For) => {
                self.bump();
                let pat = self.pattern()?;
                if !self.eat_kw(Kw::In) {
                    let span = self.span();
                    return self.error(span, "expected `in` after the loop variable", "write `for x in xs { … }` or `for i in 0..n { … }`");
                }
                let iter = self.head_expr()?;
                let body = self.loop_body()?;
                StmtKind::For { pat, iter, body }
            }
            Tok::Kw(Kw::Fail) => {
                self.bump();
                if matches!(self.peek(), Tok::Newline | Tok::Sym(Sym::RBrace) | Tok::Kw(Kw::Else) | Tok::Eof) {
                    return self.error(start, "`fail` needs an error value", "write `fail ErrorType(...)`");
                }
                StmtKind::Fail(self.expr()?)
            }
            Tok::Kw(Kw::Return) => {
                self.bump();
                if matches!(self.peek(), Tok::Newline | Tok::Sym(Sym::RBrace) | Tok::Kw(Kw::Else) | Tok::Eof) {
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
                                if op.is_none() && matches!(e.kind, ExprKind::Tuple(_)) && self.is_sym(Sym::Colon) {
                    let span = e.span.to(self.span());
                    return self.error(span, "names unpacked from a tuple can't be given types",
                        "write `(a, b) = …`: each name takes its type from the value");
                }
                match op {
                    None => StmtKind::Expr(e),
                    Some(op) => {
                        let op_span = self.bump().span;
                        let value = self.expr()?;
                        match (&e.kind, op) {
                            (ExprKind::Tuple(_), None) => match destructure_pat(&e) {
                                Some(pat) => StmtKind::Destructure { pat, value, mutable: false },
                                None if assignable(&e) => StmtKind::TupleAssign { target: e, value },
                                None => return self.error(e.span, "can't unpack into this", UNPACK_HELP),
                            },
                            (ExprKind::Tuple(_), Some(_)) => {
                                let sym = self.src.get(op_span.start as usize..op_span.end as usize).unwrap_or("op=").to_string();
                                return self.error(op_span, format!("`{sym}` doesn't unpack tuples"), "write each part out: `(a, b) = (a + x, b + y)`");
                            }
                            // `Point(x, y) = p`: a record pattern (ADR 0055).
                            (ExprKind::Call { .. }, None) if record_call(&e) => match destructure_pat(&e) {
                                Some(pat) => StmtKind::Destructure { pat, value, mutable: false },
                                None => return self.error(e.span, "can't unpack into this", RECORD_HELP),
                            },
                            (ExprKind::Name(name), None) => StmtKind::Set { name: name.clone(), name_span: e.span, value },
                            (ExprKind::Name(_), Some(_)) | (ExprKind::Index(..) | ExprKind::Field { .. }, _) => StmtKind::Assign { target: e, op, value },
                            _ => return self.error(op_span, "can't assign to this", ASSIGN_HELP),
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
            let value = self.head_expr()?;
            let then = if self.eat_kw(Kw::Then) {
                self.inline_body()?
            } else {
                self.block()?
            };
            let saved = self.pos;
            self.skip_newlines();
            let els = if self.eat_kw(Kw::Else) {
                self.skip_newlines();
                Some(if self.is_sym(Sym::LBrace) {
                    self.block()?
                } else {
                    self.inline_body()?
                })
            } else {
                self.pos = saved;
                None
            };
            return Ok(Stmt { kind: StmtKind::IfLet { name, name_span, value, then, els }, span: start.to(self.prev_span()) });
        }
        let cond = self.head_expr()?;
        if self.eat_kw(Kw::Then) {
            self.skip_newlines();
            let a = self.nested(|p| p.stmt())?;
            // Preserve the existing expression form, including a following
            // line's else, without consuming a statement separator otherwise.
            let saved = self.pos;
            self.skip_newlines();
            if self.eat_kw(Kw::Else) {
                self.skip_newlines();
                if self.is_sym(Sym::LBrace) {
                    let els = self.block()?;
                    let span = start.to(els.span);
                    let then = Block { span: a.span, stmts: vec![a] };
                    return Ok(Stmt { kind: StmtKind::If { cond, then, els: Some(Box::new(Else::Block(els))) }, span });
                }
                let b = self.nested(|p| p.stmt())?;
                if let (StmtKind::Expr(x), StmtKind::Expr(y)) = (&a.kind, &b.kind) {
                    let span = start.to(b.span);
                    let e = Expr { kind: ExprKind::IfElse(Box::new(cond), Box::new(x.clone()), Box::new(y.clone())), span };
                    return Ok(Stmt { kind: StmtKind::Expr(e), span });
                }
                let span = start.to(b.span);
                let then = Block { span: a.span, stmts: vec![a] };
                let els = Block { span: b.span, stmts: vec![b] };
                return Ok(Stmt { kind: StmtKind::If { cond, then, els: Some(Box::new(Else::Block(els))) }, span });
            }
            self.pos = saved;
            let span = start.to(a.span);
            let then = Block { span: a.span, stmts: vec![a] };
            return Ok(Stmt { kind: StmtKind::If { cond, then, els: None }, span });
        }
        let then = self.block()?;
        let saved = self.pos;
        self.skip_newlines();
        let els = if self.eat_kw(Kw::Else) {
            self.skip_newlines();
            if self.is_kw(Kw::If) {
                Some(Box::new(Else::If(Box::new(self.if_stmt()?))))
            } else if self.is_sym(Sym::LBrace) {
                Some(Box::new(Else::Block(self.block()?)))
            } else {
                Some(Box::new(Else::Block(self.inline_body()?)))
            }
        } else if matches!(self.peek(), Tok::Ident(w) if matches!(w.as_str(), "elif" | "elsif")) {
            let span = self.span();
            let word = match self.peek() { Tok::Ident(w) => w.clone(), _ => String::new() };
            return self.error(span, format!("`{word}` is not a keyword in fastc"), "write `else if`");
        } else {
            self.pos = saved;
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

const ASSIGN_HELP: &str = "the left side of `=` must be a variable, `xs[i]` or `p.field`";

const RECORD_HELP: &str = "a record pattern lists names, `_`, or tuples and records of them: `Point(x, _) = p`; `match` tests a value";

const UNPACK_HELP: &str = "the left side lists names, `_`, `xs[i]`, `m[k]`, `p.field` or tuples of them: `(a, (xs[i], _)) = …`";

impl Parser {
    /// `mut (a, b) = value`, after `mut` (ADR 0102): every name declared
    /// mutable.
    fn mut_unpack(&mut self, start: Span) -> PResult<Stmt> {
        let e = self.expr()?;
        if self.is_sym(Sym::Colon) {
            let span = e.span.to(self.span());
            return self.error(span, "names unpacked from a tuple can't be given types", "write `mut (a, b) = …`: each name takes its type from the value");
        }
        let pat = match destructure_pat(&e) {
            Some(pat) if matches!(pat.kind, PatKind::Tuple(_) | PatKind::Variant { .. }) => pat,
            _ => {
                if let Some(place) = first_place(&e) {
                    let text = self.src.get(place.span.start as usize..place.span.end as usize).unwrap_or("").to_string();
                    return self.error(place.span, format!("`mut` declares names; `{text}` isn't one"), "drop `mut` to assign to it");
                }
                if record_call(&e) {
                    return self.error(e.span, "can't unpack into this", RECORD_HELP);
                }
                return self.error(e.span, "can't unpack into this", "`mut (…) = …` lists names, `_` or tuples of them: `mut (a, (b, _)) = …`");
            }
        };
        self.expect_sym(Sym::Eq, "after the names")?;
        let value = self.expr()?;
        Ok(Stmt { kind: StmtKind::Destructure { pat, value, mutable: true }, span: start.to(self.prev_span()) })
    }
}

/// Whether a tuple's leaves are all names, `_` or places (ADR 0102).
fn assignable(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(_) | ExprKind::Index(..) | ExprKind::Field { .. } => true,
        ExprKind::Tuple(items) => items.iter().all(assignable),
        _ => false,
    }
}

/// The first `xs[i]` or `p.field` among the leaves of a tuple or a
/// record pattern.
fn first_place(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        ExprKind::Index(..) | ExprKind::Field { .. } => Some(e),
        ExprKind::Tuple(items) => items.iter().find_map(first_place),
        ExprKind::Call { args, .. } if record_call(e) => args.iter().find_map(|a| first_place(&a.value)),
        _ => None,
    }
}

/// Whether `e` is written as a constructor, `Point(…)`: as the pattern
/// parser reads a capitalized name.
fn record_call(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { name, .. } if name.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// The pattern written on the left of `(a, b) = value` or
/// `Point(x, y) = value`: names, `_`, tuples and record patterns of them.
fn destructure_pat(e: &Expr) -> Option<Pat> {
    let kind = match &e.kind {
        ExprKind::Name(n) if n == "_" => PatKind::Wild,
        ExprKind::Name(n) => PatKind::Bind(n.clone()),
        ExprKind::Tuple(items) => PatKind::Tuple(items.iter().map(destructure_pat).collect::<Option<_>>()?),
        // `Point(x, y)`, `Rect(w: width, h:)` (ADR 0055): the record
        // pattern the constructor call is written as.
        ExprKind::Call { name, targs, args, .. } if record_call(e) && targs.is_empty() && !args.is_empty() => {
            let mut fields = Vec::new();
            for a in args {
                if a.spread {
                    return None;
                }
                fields.push(match &a.label {
                    // `h:` binds the field to its own name.
                    Some((n, span)) if a.value.span == *span => FieldPat { name: n.clone(), span: *span, pat: None },
                    Some((n, span)) => FieldPat { name: n.clone(), span: *span, pat: Some(destructure_pat(&a.value)?) },
                    None => {
                        let pat = destructure_pat(&a.value)?;
                        FieldPat { name: String::new(), span: pat.span, pat: Some(pat) }
                    }
                });
            }
            PatKind::Variant { name: name.clone(), fields }
        }
        _ => return None,
    };
    Some(Pat { kind, span: e.span })
}
