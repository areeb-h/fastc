//! `transaction [read | serializable] db as tx { … }` (ADR 0083 section 8).
use super::*;

impl Parser {
    /// `transaction [read | serializable] db as tx { … }`, at `transaction`
    /// (ADR 0083 section 8). `read` and `serializable` are words only
    /// here: `transaction read as tx` uses a handle named `read`.
    pub(super) fn transaction(&mut self, start: Span) -> PResult<Expr> {
        self.bump();
        let mode = match self.peek() {
            Tok::Ident(w) if matches!(w.as_str(), "read" | "serializable") && matches!(self.peek_at(1), Tok::Ident(n) if n != "as") => {
                let mode = if w == "read" { TxMode::Read } else { TxMode::Serializable };
                self.bump();
                mode
            }
            _ => TxMode::Write,
        };
        let (name, name_span) = self.ident("the database handle")?;
        let mut handle = Expr { kind: ExprKind::Name(name), span: name_span };
        while self.is_sym(Sym::Dot) {
            self.bump();
            let (field, field_span) = self.ident("a field name")?;
            handle = Expr { span: handle.span.to(field_span), kind: ExprKind::Field { base: Box::new(handle), name: field, name_span: field_span } };
        }
        if !matches!(self.peek(), Tok::Ident(w) if w == "as") {
            let span = self.span();
            return self.error(span, "expected `as` and a name for the transaction's handle", "write `transaction db as tx { … }`; the handle is a name or a field, such as `app.db`");
        }
        self.bump();
        let (name, name_span) = self.ident("the transaction's handle")?;
        if !self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "expected `{` and the transaction's body", "write `transaction db as tx { … }`");
        }
        let body = self.block()?;
        let span = start.to(self.prev_span());
        Ok(Expr { kind: ExprKind::Transaction { mode, handle: Box::new(handle), name, name_span, body }, span })
    }
}
