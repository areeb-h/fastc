//! `test "name" { … }` and `assert` (ADR 0052).

use super::{PResult, Parser};
use crate::ast::*;
use crate::diag::Span;
use crate::lexer::{Kw, Sym, Tok};

/// Names an `assert` binds for a side it must not evaluate twice.
/// Names no program can write, so an `assert` never meets one of its own.
pub(crate) const LEFT: &str = "_assert.left";
pub(crate) const RIGHT: &str = "_assert.right";
/// The error an `assert … fails` caught.
pub const ERROR: &str = "_assert.error";

impl Parser {
    pub(super) fn at_test_decl(&self) -> bool {
        matches!(self.peek(), Tok::Ident(n) if n == "test") && matches!(self.peek_at(1), Tok::Str(_))
    }

    pub(super) fn test_decl(&mut self) -> PResult<TestDecl> {
        let start = self.bump().span; // test
        let (name, name_span) = self.plain_string("a test name")?;
        if name.trim().is_empty() {
            return self.error(name_span, "a test needs a name", "test \"adds two numbers\" { … }");
        }
        let params = if self.eat_sym(Sym::LParen) { self.property_params()? } else { Vec::new() };
        if !params.is_empty() && self.is_kw(Kw::For) {
            let span = self.span();
            return self.error(span, "a test takes parameters or cases, not both",
                "list the cases' values as a test with cases, or let the parameters be generated");
        }
        let cases = if self.eat_kw(Kw::For) { Some(self.test_cases()?) } else { None };
        let panics = if matches!(self.peek(), Tok::Ident(n) if n == "panics") {
            if !params.is_empty() {
                let span = self.span();
                return self.error(span, "a test with parameters can't expect a panic yet",
                    "check for the failure in the body: `assert f(x) fails Bad(_)`");
            }
            self.bump();
            Some(self.plain_string("the text the panic must contain")?.0)
        } else {
            None
        };
        if !self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "expected `{` to start the test", "test \"name\" { … } or test \"name\" panics \"text\" { … }");
        }
        let body = self.block()?;
        Ok(TestDecl { name, name_span, panics, cases, params, span: start.to(body.span), body })
    }

    /// A property's parameters (ADR 0101), after its `(`: plain types,
    /// each argument generated.
    fn property_params(&mut self) -> PResult<Vec<Param>> {
        let params = self.params("parameter")?;
        self.expect_sym(Sym::RParen, "to close the test's parameters")?;
        for p in &params {
            let refused = [(p.default.as_ref().map(|d| d.span), "have a default value"), (p.borrow, "be `borrow`"), (p.mutable, "be `mut`")];
            if let Some((Some(at), what)) = refused.into_iter().find(|(s, _)| s.is_some()) {
                return self.error(at, format!("a test's parameter can't {what}"),
                    "give each parameter a plain type; every argument is generated");
            }
        }
        if params.is_empty() {
            let span = self.prev_span();
            return self.error(span, "a test's parameters can't be empty",
                "remove the `()`, or name what is generated: test \"name\" (xs: [int]) { … }");
        }
        Ok(params)
    }

    /// `for pattern in [ … ]` after a test's name (ADR 0093 T3): an array
    /// literal, so the cases are known without running anything.
    fn test_cases(&mut self) -> PResult<Cases> {
        let pat = self.pattern()?;
        if !self.eat_kw(Kw::In) {
            let span = self.span();
            return self.error(span, "expected `in` after the cases' pattern", "test \"adds\" for (a, b, sum) in [(1, 2, 3), (2, 2, 4)] { … }");
        }
        if !self.is_sym(Sym::LBracket) {
            let span = self.span();
            return self.error(span, "a test's cases are an array literal written here", "list them: `for (a, b) in [(1, 2), (3, 4)]`");
        }
        let list = self.head_expr()?;
        match list.kind {
            ExprKind::Array(items) if items.is_empty() => self.error(list.span, "a test needs at least one case", "list them: `for (a, b) in [(1, 2), (3, 4)]`"),
            ExprKind::Array(items) => Ok(Cases { pat, items, span: list.span }),
            _ => self.error(list.span, "a test's cases are an array literal written here", "list them: `for (a, b) in [(1, 2), (3, 4)]`"),
        }
    }

    /// `assert cond` or `assert cond, message`. It becomes
    /// `if cond {} else { panic(report) }`; for a comparison the report
    /// shows both sides, each evaluated once.
    pub(super) fn assert_stmt(&mut self) -> PResult<Stmt> {
        let start = self.bump().span; // assert
        let cond = self.expr()?;
        if matches!(self.peek(), Tok::Ident(n) if n == "fails") {
            return self.assert_fails(start, cond);
        }
        let message = if self.eat_sym(Sym::Comma) { Some(self.expr()?) } else { None };
        let span = start.to(self.prev_span());
        let text = self.src.get(cond.span.start as usize..cond.span.end as usize).unwrap_or("").to_string();
        let mut parts = Vec::new();
        if let Some(m) = message {
            parts.push(StrPart::Hole(Box::new(m), None));
            parts.push(StrPart::Lit("\n  ".into()));
        }
        parts.push(StrPart::Lit(format!("assert {text}")));
        let mut stmts = Vec::new();
        let cond = match cond.kind {
            ExprKind::Binary(op @ (BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), l, r) => {
                let l = once(*l, LEFT, &mut stmts);
                let r = once(*r, RIGHT, &mut stmts);
                parts.push(StrPart::Lit("\n  left:  ".into()));
                parts.push(StrPart::Hole(Box::new(l.clone()), None));
                parts.push(StrPart::Lit("\n  right: ".into()));
                parts.push(StrPart::Hole(Box::new(r.clone()), None));
                Expr { kind: ExprKind::Binary(op, Box::new(l), Box::new(r)), span: cond.span }
            }
            kind => Expr { kind, span: cond.span },
        };
        let panic = panic_call(start, Expr { kind: ExprKind::Str(parts), span }, span);
        let empty = Block { stmts: Vec::new(), span };
        let check = StmtKind::If { cond, then: empty, els: Some(Box::new(Else::Block(Block { stmts: vec![panic], span }))) };
        if stmts.is_empty() {
            return Ok(stmt(check, span));
        }
        stmts.push(stmt(check, span));
        // A scope of its own, so the bound sides end with the check.
        let truth = Expr { kind: ExprKind::Bool(true), span };
        Ok(stmt(StmtKind::If { cond: truth, then: Block { stmts, span }, els: None }, span))
    }
}

impl Parser {
    /// `assert value fails [pattern] [, message]` (ADR 0093 T2). It becomes
    ///
    /// ```text
    /// for _ in 0..1 {
    ///     panic("assert …\n  returned: {value catch _assert.error {
    ///         match _assert.error {
    ///             pattern if true => {}
    ///             _ => { panic("assert …\n  failed with: {_assert.error}") }
    ///         }
    ///         break
    ///     }}")
    /// }
    /// ```
    ///
    /// The guard keeps the last arm reachable when the pattern matches every
    /// error. Without a pattern, any error leaves the loop.
    fn assert_fails(&mut self, start: Span, value: Expr) -> PResult<Stmt> {
        self.bump(); // fails
        let pat = if matches!(self.peek(), Tok::Sym(Sym::Comma) | Tok::Newline | Tok::Sym(Sym::RBrace) | Tok::Eof) {
            None
        } else {
            Some(self.pattern()?)
        };
        let text = self.src.get(value.span.start as usize..self.prev_span().end as usize).unwrap_or("").to_string();
        let message = if self.eat_sym(Sym::Comma) { Some(self.expr()?) } else { None };
        let span = start.to(self.prev_span());
        let report = |what: &str, shown: Expr| {
            let mut parts = Vec::new();
            if let Some(m) = &message {
                parts.push(StrPart::Hole(Box::new(m.clone()), None));
                parts.push(StrPart::Lit("\n  ".into()));
            }
            parts.push(StrPart::Lit(format!("assert {text}\n  {what}: ")));
            parts.push(StrPart::Hole(Box::new(shown), None));
            panic_call(start, Expr { kind: ExprKind::Str(parts), span }, span)
        };
        let leave = stmt(StmtKind::Break, span);
        let (bind, handler) = match pat {
            None => (None, Handler::Jump(leave)),
            Some(pat) => {
                let error = Expr { kind: ExprKind::Name(ERROR.into()), span };
                let shown = Expr { kind: ExprKind::Shown { value: Box::new(error.clone()), must_fail: false }, span };
                let truth = Expr { kind: ExprKind::Bool(true), span };
                let arms = vec![
                    Arm { pat, guard: Some(truth), body: ArmBody::Block(Block { stmts: Vec::new(), span }), span },
                    Arm { pat: Pat { kind: PatKind::Wild, span }, guard: None, body: ArmBody::Block(Block { stmts: vec![report("failed with", shown)], span }), span },
                ];
                let check = stmt(StmtKind::Expr(Expr { kind: ExprKind::Match { scrut: Box::new(error), arms }, span }), span);
                (Some((ERROR.to_string(), span)), Handler::Block(Block { stmts: vec![check, leave], span }))
            }
        };
        let caught = Expr { kind: ExprKind::Catch { value: Box::new(value), bind, handler: Box::new(handler) }, span };
        let shown = Expr { kind: ExprKind::Shown { value: Box::new(caught), must_fail: true }, span };
        let once = Expr {
            kind: ExprKind::Range { start: Box::new(Expr { kind: ExprKind::Int(0), span }), end: Box::new(Expr { kind: ExprKind::Int(1), span }), inclusive: false },
            span,
        };
        let body = Block { stmts: vec![report("returned", shown)], span };
        Ok(stmt(StmtKind::For { pat: Pat { kind: PatKind::Wild, span }, iter: once, body }, span))
    }
}

/// `panic(report)`, located at the `assert`.
fn panic_call(at: Span, report: Expr, span: Span) -> Stmt {
    stmt(StmtKind::Expr(Expr {
        kind: ExprKind::Call { name: "panic".into(), name_span: at, targs: Vec::new(), args: vec![Arg { label: None, spread: false, value: report }] },
        span,
    }), span)
}

fn stmt(kind: StmtKind, span: Span) -> Stmt {
    Stmt { kind, span }
}

/// `e` itself when evaluating it again is harmless, else a name bound to it.
fn once(e: Expr, name: &str, stmts: &mut Vec<Stmt>) -> Expr {
    if pure(&e) {
        return e;
    }
    let span = e.span;
    stmts.push(stmt(StmtKind::Set { name: name.into(), name_span: span, value: e }, span));
    Expr { kind: ExprKind::Name(name.into()), span }
}

/// No calls, so no effects: evaluating it twice gives the same value.
fn pure(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Byte(_) | ExprKind::Float(..) | ExprKind::Bool(_) | ExprKind::Name(_) | ExprKind::None => true,
        ExprKind::Str(parts) => parts.iter().all(|p| match p {
            StrPart::Lit(_) => true,
            StrPart::Hole(e, _) => pure(e),
        }),
        ExprKind::Array(xs) | ExprKind::Tuple(xs) => xs.iter().all(pure),
        ExprKind::Map(kvs) => kvs.iter().all(|(k, v)| pure(k) && pure(v)),
        ExprKind::Unary(_, x) | ExprKind::Field { base: x, .. } => pure(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => pure(a) && pure(b),
        ExprKind::Range { start, end, .. } => pure(start) && pure(end),
        ExprKind::Slice { base, start, end } => pure(base)
            && start.as_deref().is_none_or(pure) && end.as_deref().is_none_or(pure),
        _ => false,
    }
}
