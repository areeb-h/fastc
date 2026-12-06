//! Recursive-descent parser with Pratt expressions.
//!
//! Binding power, loosest first:
//!   or < and < not < comparisons (non-associative) < ranges < + - < * / // % < unary - < postfix

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{lex, Kw, StrPiece, Sym, Tok, Token};

mod pat;

pub fn parse(src: &str) -> (Program, Vec<Diagnostic>) {
    let (toks, mut diags) = lex(src, 0);
    let mut p = Parser { toks, pos: 0, diags: Vec::new() };
    let prog = p.program();
    diags.append(&mut p.diags);
    diags.sort_by_key(|d| d.span.start);
    (prog, diags)
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    diags: Vec<Diagnostic>,
}

type PResult<T> = Result<T, ()>;

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        &self.toks[(self.pos + n).min(self.toks.len() - 1)].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn prev_span(&self) -> Span {
        self.toks[self.pos.saturating_sub(1)].span
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn is_sym(&self, s: Sym) -> bool {
        *self.peek() == Tok::Sym(s)
    }
    fn is_kw(&self, k: Kw) -> bool {
        *self.peek() == Tok::Kw(k)
    }
    fn eat_sym(&mut self, s: Sym) -> bool {
        if self.is_sym(s) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn eat_kw(&mut self, k: Kw) -> bool {
        if self.is_kw(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn skip_newlines(&mut self) {
        while *self.peek() == Tok::Newline {
            self.bump();
        }
    }

    fn error<T>(&mut self, span: Span, msg: impl Into<String>, help: impl Into<String>) -> PResult<T> {
        self.diags.push(Diagnostic::new(span, msg).help(help));
        Err(())
    }

    fn describe(tok: &Tok) -> String {
        match tok {
            Tok::Int(_) => "a number".into(),
            Tok::Float(_) => "a number".into(),
            Tok::Str(_) => "a string".into(),
            Tok::Ident(n) => format!("`{n}`"),
            Tok::Kw(k) => format!("`{}`", format!("{k:?}").to_lowercase()),
            Tok::Sym(s) => format!("`{}`", sym_text(*s)),
            Tok::Newline => "the end of the line".into(),
            Tok::Eof => "the end of the file".into(),
        }
    }

    fn expect_sym(&mut self, s: Sym, what: &str) -> PResult<Span> {
        if self.is_sym(s) {
            return Ok(self.bump().span);
        }
        let found = Self::describe(self.peek());
        let span = self.span();
        self.error(span, format!("expected `{}` {what}, found {found}", sym_text(s)), "")
    }

    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        match self.peek().clone() {
            Tok::Ident(n) => {
                let s = self.bump().span;
                Ok((n, s))
            }
            Tok::Kw(k) => {
                let span = self.span();
                let kw = format!("{k:?}").to_lowercase();
                self.error(span, format!("`{kw}` is a keyword and can't be used as {what}"), format!("pick another name, like `{kw}_`"))
            }
            t => {
                let span = self.span();
                self.error(span, format!("expected {what}, found {}", Self::describe(&t)), "")
            }
        }
    }

    /// Skip to the start of the next statement after an error.
    fn synchronize(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Newline if depth <= 0 => {
                    self.bump();
                    return;
                }
                Tok::Sym(Sym::LBrace) => depth += 1,
                Tok::Sym(Sym::RBrace) => {
                    if depth <= 0 {
                        return;
                    }
                    depth -= 1;
                }
                _ => {}
            }
            self.bump();
        }
    }

    // ------------------------------------------------------------ top level

    fn program(&mut self) -> Program {
        let mut fns = Vec::new();
        let mut types = Vec::new();
        loop {
            self.skip_newlines();
            match self.peek() {
                Tok::Eof => break,
                Tok::Kw(Kw::Fn) => match self.fn_decl() {
                    Ok(f) => fns.push(f),
                    Err(()) => self.synchronize_top(),
                },
                Tok::Kw(Kw::Type) => match self.type_decl() {
                    Ok(t) => types.push(t),
                    Err(()) => self.synchronize_top(),
                },
                Tok::Ident(n) if matches!(n.as_str(), "function" | "def" | "func" | "fun") => {
                    let span = self.span();
                    let n = n.clone();
                    let _: PResult<()> = self.error(span, format!("`{n}` is not a keyword in fastc"), "functions are declared with `fn`");
                    self.synchronize_top();
                }
                _ => {
                    let span = self.span();
                    let _: PResult<()> = self.error(
                        span,
                        "only `fn` and `type` declarations are allowed at the top level",
                        "put statements inside `fn main() { … }`",
                    );
                    self.synchronize_top();
                }
            }
        }
        Program { fns, types }
    }

    fn synchronize_top(&mut self) {
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Kw(Kw::Fn | Kw::Type) if self.toks[self.pos.saturating_sub(1)].tok == Tok::Newline || self.pos == 0 => return,
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn fn_decl(&mut self) -> PResult<FnDecl> {
        let start = self.bump().span; // fn
        let (name, name_span) = self.ident("a function name")?;
        self.expect_sym(Sym::LParen, "after the function name")?;
        let params = self.params("parameter")?;
        self.expect_sym(Sym::RParen, "to close the parameter list")?;
        let (ret, fails) = if self.eat_sym(Sym::Arrow) {
            let ret = if self.is_sym(Sym::Bang) { None } else { Some(self.type_expr()?) };
            (ret, if self.is_sym(Sym::Bang) { Some(self.fails()?) } else { None })
        } else if self.is_sym(Sym::Colon) {
            let span = self.span();
            return self.error(span, "return types are written with `->`", "write `fn name(...) -> int { … }`");
        } else {
            (None, None)
        };
        let body = if self.eat_sym(Sym::Eq) {
            self.skip_newlines();
            FnBody::Expr(self.expr()?)
        } else if self.is_sym(Sym::LBrace) {
            FnBody::Block(self.block()?)
        } else {
            let span = self.span();
            let found = Self::describe(self.peek());
            return self.error(span, format!("expected `{{` or `=` to start the body of `{name}`, found {found}"), "");
        };
        Ok(FnDecl { name, name_span, params, ret, fails, body, span: start.to(self.prev_span()) })
    }

    /// `! E | F`, or a bare `!` (the errors are inferred).
    fn fails(&mut self) -> PResult<Fails> {
        let start = self.bump().span; // !
        let mut errs = Vec::new();
        if matches!(self.peek(), Tok::Ident(_)) {
            loop {
                errs.push(self.type_expr()?);
                if !self.eat_sym(Sym::Bar) {
                    break;
                }
            }
        }
        Ok(Fails { errs, span: start.to(self.prev_span()) })
    }

    /// `name: T, …` up to (not including) the closing `)`.
    fn params(&mut self, what: &str) -> PResult<Vec<Param>> {
        let mut params = Vec::new();
        self.skip_newlines();
        while !self.is_sym(Sym::RParen) {
            let (pname, pspan) = self.ident(&format!("a {what} name"))?;
            if !self.is_sym(Sym::Colon) {
                let span = self.span();
                return self.error(span, format!("{what} `{pname}` needs a type"), format!("write `{pname}: int` (or str, float, bool, [T])"));
            }
            self.bump();
            let ty = self.type_expr()?;
            params.push(Param { name: pname, span: pspan, ty });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
            self.skip_newlines();
        }
        self.skip_newlines();
        Ok(params)
    }

    fn type_decl(&mut self) -> PResult<TypeDecl> {
        let start = self.bump().span; // type
        let (name, name_span) = self.ident("a type name")?;
        if self.eat_sym(Sym::Eq) {
            return self.sum_decl(start, name, name_span);
        }
        if self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "records are declared with parentheses", format!("write `type {name}(x: float, y: float)`"));
        }
        self.expect_sym(Sym::LParen, "after the type name")?;
        let fields = self.params("field")?;
        let end = self.expect_sym(Sym::RParen, "to close the field list")?;
        Ok(TypeDecl { name, name_span, body: TypeBody::Record(fields), span: start.to(end) })
    }

    /// After `type Name =`: `A(x: int) | B | C(…)`, which may continue on
    /// lines that start with `|`.
    fn sum_decl(&mut self, start: Span, name: String, name_span: Span) -> PResult<TypeDecl> {
        self.skip_newlines();
        let mut variants = Vec::new();
        loop {
            let (vname, vspan) = self.ident("a variant name")?;
            let fields = if self.eat_sym(Sym::LParen) {
                let f = self.params("field")?;
                self.expect_sym(Sym::RParen, "to close the field list")?;
                if f.is_empty() {
                    return self.error(vspan.to(self.prev_span()), format!("`{vname}()` has no fields"), format!("write `{vname}` without parentheses"));
                }
                f
            } else {
                Vec::new()
            };
            variants.push(Variant { name: vname, span: vspan, fields });
            if self.is_sym(Sym::Comma) {
                let span = self.span();
                return self.error(span, "variants are separated by `|`", format!("write `type {name} = A | B`"));
            }
            if !self.eat_sym(Sym::Bar) {
                break;
            }
        }
        Ok(TypeDecl { name, name_span, body: TypeBody::Sum(variants), span: start.to(self.prev_span()) })
    }

    fn type_expr(&mut self) -> PResult<TypeExpr> {
        if self.is_sym(Sym::LBracket) {
            let start = self.bump().span;
            let inner = self.type_expr()?;
            let end = self.expect_sym(Sym::RBracket, "to close the array type")?;
            return self.optional(TypeExpr::Array(Box::new(inner), start.to(end)));
        }
        let (name, span) = self.ident("a type")?;
        if self.is_sym(Sym::Lt) {
            let span = self.span();
            return self.error(span, "generic types use square brackets, and arrays are written `[T]`", "write `[int]` instead of `Array<int>`");
        }
        self.optional(TypeExpr::Name(name, span))
    }

    /// A type followed by `?`.
    fn optional(&mut self, t: TypeExpr) -> PResult<TypeExpr> {
        if !self.is_sym(Sym::Question) {
            return Ok(t);
        }
        let q = self.bump().span;
        if self.is_sym(Sym::Question) {
            let span = self.span();
            return self.error(span, "`T??` would mean the same as `T?`", "write one `?`");
        }
        let span = t.span().to(q);
        Ok(TypeExpr::Opt(Box::new(t), span))
    }

    // ------------------------------------------------------------ statements

    fn block(&mut self) -> PResult<Block> {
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

    fn stmt(&mut self) -> PResult<Stmt> {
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
                let (var, var_span) = self.ident("a loop variable")?;
                if !self.eat_kw(Kw::In) {
                    let span = self.span();
                    return self.error(span, "expected `in` after the loop variable", "write `for x in xs { … }` or `for i in 0..n { … }`");
                }
                let iter = self.expr()?;
                let body = self.block()?;
                StmtKind::For { var, var_span, iter, body }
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
                    _ => None,
                };
                match op {
                    None => StmtKind::Expr(e),
                    Some(op) => {
                        let op_span = self.bump().span;
                        let value = self.expr()?;
                        match (&e.kind, op) {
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

    fn if_stmt(&mut self) -> PResult<Stmt> {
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

    fn if_expr_rest(&mut self, start: Span, cond: Expr) -> PResult<Expr> {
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

    // ------------------------------------------------------------ expressions

    /// An expression, possibly followed by `catch`, which binds loosest:
    /// `a + f() catch 0` is `(a + f()) catch 0`.
    pub fn expr(&mut self) -> PResult<Expr> {
        let e = self.expr_bp(0)?;
        if !self.eat_kw(Kw::Catch) {
            return Ok(e);
        }
        let bind = match (self.peek().clone(), self.peek_at(1)) {
            (Tok::Ident(n), Tok::Sym(Sym::FatArrow)) => {
                let s = self.bump().span;
                self.bump(); // =>
                Some((n, s))
            }
            _ => None,
        };
        let handler = match self.peek() {
            Tok::Kw(Kw::Return | Kw::Break | Kw::Continue) => Handler::Jump(self.stmt()?),
            _ => Handler::Value(self.expr_bp(0)?),
        };
        let span = e.span.to(self.prev_span());
        Ok(Expr { kind: ExprKind::Catch { value: Box::new(e), bind, handler: Box::new(handler) }, span })
    }

    fn infix(&self) -> Option<(BinOp, u8)> {
        let op = match self.peek() {
            Tok::Kw(Kw::Or) => (BinOp::Or, 1),
            Tok::Kw(Kw::And) => (BinOp::And, 2),
            Tok::Sym(Sym::EqEq) => (BinOp::Eq, 4),
            Tok::Sym(Sym::NotEq) => (BinOp::Ne, 4),
            Tok::Sym(Sym::Lt) => (BinOp::Lt, 4),
            Tok::Sym(Sym::Le) => (BinOp::Le, 4),
            Tok::Sym(Sym::Gt) => (BinOp::Gt, 4),
            Tok::Sym(Sym::Ge) => (BinOp::Ge, 4),
            Tok::Sym(Sym::Plus) => (BinOp::Add, 6),
            Tok::Sym(Sym::Minus) => (BinOp::Sub, 6),
            Tok::Sym(Sym::Star) => (BinOp::Mul, 7),
            Tok::Sym(Sym::Slash) => (BinOp::Div, 7),
            Tok::Sym(Sym::SlashSlash) => (BinOp::IntDiv, 7),
            Tok::Sym(Sym::Percent) => (BinOp::Mod, 7),
            _ => return None,
        };
        Some(op)
    }

    fn expr_bp(&mut self, min_bp: u8) -> PResult<Expr> {
        let mut lhs = self.prefix()?;
        loop {
            // ranges: non-associative, between comparisons and `+`
            if (self.is_sym(Sym::DotDot) || self.is_sym(Sym::DotDotEq)) && min_bp <= 5 {
                let inclusive = self.bump().tok == Tok::Sym(Sym::DotDotEq);
                let end = self.expr_bp(6)?;
                let span = lhs.span.to(end.span);
                lhs = Expr { kind: ExprKind::Range { start: Box::new(lhs), end: Box::new(end), inclusive }, span };
                continue;
            }
            let Some((op, bp)) = self.infix() else { break };
            if bp < min_bp || (bp == min_bp && bp == 4) {
                if bp == 4 && min_bp == 4 + 1 {
                    let span = self.span();
                    return self.error(span, "comparisons can't be chained", "write `a < b and b < c`");
                }
                break;
            }
            let op_span = self.bump().span;
            self.skip_newlines(); // a trailing operator continues the expression
            let rhs = self.expr_bp(bp + 1)?;
            if bp == 4 && self.infix().is_some_and(|(_, b)| b == 4) {
                let span = self.span();
                return self.error(span, "comparisons can't be chained", "write `a < b and b < c`");
            }
            let _ = op_span;
            let span = lhs.span.to(rhs.span);
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    fn prefix(&mut self) -> PResult<Expr> {
        let start = self.span();
        match self.peek().clone() {
            Tok::Kw(Kw::Not) => {
                self.bump();
                let e = self.expr_bp(3)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(e)), span })
            }
            Tok::Sym(Sym::Bang) => {
                self.bump();
                let _: PResult<()> = self.error(start, "`!` is not an operator in fastc", "use `not`");
                let e = self.expr_bp(3)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(e)), span })
            }
            Tok::Sym(Sym::Minus) => {
                self.bump();
                let e = self.expr_bp(8)?;
                let span = start.to(e.span);
                Ok(Expr { kind: ExprKind::Unary(UnOp::Neg, Box::new(e)), span })
            }
            _ => {
                let e = self.primary()?;
                self.postfix(e)
            }
        }
    }

    fn postfix(&mut self, mut e: Expr) -> PResult<Expr> {
        loop {
            if self.is_sym(Sym::Question) {
                let q = self.bump().span;
                let span = e.span.to(q);
                e = Expr { kind: ExprKind::Try(Box::new(e)), span };
            } else if self.is_sym(Sym::Dot) {
                self.bump();
                let (name, name_span) = self.ident("a field or method name")?;
                if self.is_sym(Sym::LParen) {
                    let args = self.args()?;
                    let span = e.span.to(self.prev_span());
                    e = Expr { kind: ExprKind::Method { recv: Box::new(e), name, name_span, args }, span };
                } else {
                    let span = e.span.to(name_span);
                    e = Expr { kind: ExprKind::Field { base: Box::new(e), name, name_span }, span };
                }
            } else if self.is_sym(Sym::LBracket) {
                self.bump();
                let idx = self.expr()?;
                if self.is_sym(Sym::Colon) {
                    let span = self.span();
                    return self.error(span, "slices use ranges: `xs[1..3]` (coming in milestone 2)", "");
                }
                let end = self.expect_sym(Sym::RBracket, "to close the index")?;
                let span = e.span.to(end);
                e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(idx)), span };
            } else if self.is_sym(Sym::LParen) && !matches!(e.kind, ExprKind::Name(_)) {
                let span = self.span();
                return self.error(span, "only named functions can be called", "");
            } else {
                return Ok(e);
            }
        }
    }

    /// Call arguments, which may be labeled (`x: 1`) or spread (`...p`).
    fn call_args(&mut self) -> PResult<Vec<Arg>> {
        self.expect_sym(Sym::LParen, "")?;
        let mut args = Vec::new();
        while !self.is_sym(Sym::RParen) {
            let spread = self.eat_sym(Sym::Ellipsis);
            let label = match (self.peek().clone(), self.peek_at(1)) {
                (Tok::Ident(n), Tok::Sym(Sym::Colon)) if !spread => {
                    let s = self.bump().span;
                    self.bump(); // :
                    Some((n, s))
                }
                _ => None,
            };
            let value = self.expr()?;
            args.push(Arg { label, spread, value });
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "to close the argument list")?;
        Ok(args)
    }

    fn args(&mut self) -> PResult<Vec<Expr>> {
        self.expect_sym(Sym::LParen, "")?;
        let mut args = Vec::new();
        while !self.is_sym(Sym::RParen) {
            args.push(self.expr()?);
            if !self.eat_sym(Sym::Comma) {
                break;
            }
        }
        self.expect_sym(Sym::RParen, "to close the argument list")?;
        Ok(args)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let start = self.span();
        let tok = self.peek().clone();
        let kind = match tok {
            Tok::Int(v) => {
                self.bump();
                ExprKind::Int(v)
            }
            Tok::Float(v) => {
                self.bump();
                ExprKind::Float(v)
            }
            Tok::Kw(Kw::True) => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::Kw(Kw::None) => {
                self.bump();
                ExprKind::None
            }
            Tok::Kw(Kw::False) => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Str(pieces) => {
                self.bump();
                ExprKind::Str(self.str_parts(pieces)?)
            }
            Tok::Ident(name) => {
                self.bump();
                if self.is_sym(Sym::LParen) {
                    let args = self.call_args()?;
                    ExprKind::Call { name, name_span: start, args }
                } else {
                    ExprKind::Name(name)
                }
            }
            Tok::Sym(Sym::LParen) => {
                self.bump();
                let e = self.expr()?;
                let end = self.expect_sym(Sym::RParen, "to close the parenthesis")?;
                return Ok(Expr { kind: e.kind, span: start.to(end) });
            }
            Tok::Sym(Sym::LBracket) => {
                self.bump();
                let mut items = Vec::new();
                while !self.is_sym(Sym::RBracket) {
                    items.push(self.expr()?);
                    if !self.eat_sym(Sym::Comma) {
                        break;
                    }
                }
                self.expect_sym(Sym::RBracket, "to close the array")?;
                ExprKind::Array(items)
            }
            Tok::Kw(Kw::Match) => return self.match_expr(),
            Tok::Kw(Kw::If) => {
                self.bump();
                let cond = self.expr()?;
                if !self.eat_kw(Kw::Then) {
                    let span = self.span();
                    return self.error(span, "expected `then`: an `if` used as a value is written `if c then a else b`", "");
                }
                return self.if_expr_rest(start, cond);
            }
            t => {
                let found = Self::describe(&t);
                return self.error(start, format!("expected a value, found {found}"), "");
            }
        };
        Ok(Expr { kind, span: start.to(self.prev_span()) })
    }

    fn str_parts(&mut self, pieces: Vec<StrPiece>) -> PResult<Vec<StrPart>> {
        let mut parts = Vec::new();
        for piece in pieces {
            match piece {
                StrPiece::Lit(s) => parts.push(StrPart::Lit(s)),
                StrPiece::Hole { src, offset } => {
                    let (expr_src, spec) = split_spec(&src);
                    let spec = match spec {
                        None => None,
                        Some(text) => match parse_spec(text) {
                            Some(s) => Some(s),
                            None => {
                                let at = offset + expr_src.len();
                                return self.error(
                                    Span::new(at, offset + src.len()),
                                    format!("invalid format spec `:{text}`"),
                                    "use [<>^][width][.precision], like `{x:>8}` or `{x:.2}`",
                                );
                            }
                        },
                    };
                    if expr_src.trim().is_empty() {
                        return self.error(Span::new(offset - 1, offset + src.len() + 1), "empty `{}` in string", "put an expression inside, or write `{{}}` for literal braces");
                    }
                    let (mut toks, mut diags) = lex(expr_src, offset);
                    self.diags.append(&mut diags);
                    toks.retain(|t| t.tok != Tok::Newline);
                    let mut sub = Parser { toks, pos: 0, diags: Vec::new() };
                    let e = sub.expr();
                    if e.is_ok() && *sub.peek() != Tok::Eof {
                        let span = sub.span();
                        let _: PResult<()> = sub.error(span, "unexpected text in `{…}`", "");
                    }
                    let failed = !sub.diags.is_empty();
                    self.diags.append(&mut sub.diags);
                    match e {
                        Ok(e) if !failed => parts.push(StrPart::Hole(Box::new(e), spec)),
                        _ => return Err(()),
                    }
                }
            }
        }
        Ok(parts)
    }
}

/// Split `expr:spec` at the last top-level `:`.
fn split_spec(src: &str) -> (&str, Option<&str>) {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut split = None;
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => in_str = !in_str,
            b'\\' if in_str => i += 1,
            b'(' | b'[' | b'{' if !in_str => depth += 1,
            b')' | b']' | b'}' if !in_str => depth -= 1,
            b':' if !in_str && depth == 0 => split = Some(i),
            _ => {}
        }
        i += 1;
    }
    match split {
        Some(i) => (&src[..i], Some(&src[i + 1..])),
        None => (src, None),
    }
}

fn parse_spec(s: &str) -> Option<FmtSpec> {
    let mut chars = s.chars().peekable();
    let align = match chars.peek() {
        Some(c @ ('<' | '>' | '^')) => {
            let c = *c;
            chars.next();
            Some(c)
        }
        _ => None,
    };
    let mut width = String::new();
    while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
        width.push(*c);
        chars.next();
    }
    let mut prec = None;
    if chars.peek() == Some(&'.') {
        chars.next();
        let mut p = String::new();
        while let Some(c) = chars.peek().filter(|c| c.is_ascii_digit()) {
            p.push(*c);
            chars.next();
        }
        prec = Some(p.parse().ok()?);
    }
    if chars.next().is_some() {
        return None;
    }
    let width = if width.is_empty() { None } else { Some(width.parse().ok()?) };
    if align.is_some() && width.is_none() {
        return None;
    }
    Some(FmtSpec { align, width, prec })
}

pub fn sym_text(s: Sym) -> &'static str {
    use Sym::*;
    match s {
        LParen => "(", RParen => ")", LBracket => "[", RBracket => "]", LBrace => "{", RBrace => "}",
        Comma => ",", Dot => ".", DotDot => "..", DotDotEq => "..=", Ellipsis => "...", Colon => ":", Arrow => "->", FatArrow => "=>",
        Eq => "=", EqEq => "==", NotEq => "!=", Lt => "<", Le => "<=", Gt => ">", Ge => ">=",
        Plus => "+", Minus => "-", Star => "*", Slash => "/", SlashSlash => "//", Percent => "%",
        PlusEq => "+=", MinusEq => "-=", StarEq => "*=", SlashEq => "/=", Bar => "|", Question => "?", Bang => "!",
    }
}
