//! `test "name" { … }` and `assert` (ADR 0052).

use super::{PResult, Parser};
use crate::ast::*;
use crate::diag::Span;
use crate::lexer::{Sym, Tok};

/// Names an `assert` binds for a side it must not evaluate twice.
const LEFT: &str = "_assert_left";
const RIGHT: &str = "_assert_right";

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
        let panics = if matches!(self.peek(), Tok::Ident(n) if n == "panics") {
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
        Ok(TestDecl { name, name_span, panics, span: start.to(body.span), body })
    }

    /// `assert cond` or `assert cond, message`. It becomes
    /// `if cond {} else { panic(report) }`; for a comparison the report
    /// shows both sides, each evaluated once.
    pub(super) fn assert_stmt(&mut self) -> PResult<Stmt> {
        let start = self.bump().span; // assert
        let cond = self.expr()?;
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
        let report = Expr { kind: ExprKind::Str(parts), span };
        let panic = stmt(StmtKind::Expr(Expr {
            kind: ExprKind::Call { name: "panic".into(), name_span: start, targs: Vec::new(), args: vec![Arg { label: None, spread: false, value: report }] },
            span,
        }), span);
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
        ExprKind::Int(_) | ExprKind::Byte(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Name(_) | ExprKind::None => true,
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
