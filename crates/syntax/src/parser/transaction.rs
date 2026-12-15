//! `transaction [read | serializable | snapshot | read serializable] db as
//! tx { … }` (ADR 0083 section 8, ADR 0084 Revision 2).
use super::*;

impl Parser {
    /// `transaction [mode] db as tx { … }`, at `transaction` (ADR 0083
    /// section 8). The mode's words, `read`, `serializable` and `snapshot`,
    /// are words only here, before the handle: `transaction read as tx`
    /// uses a handle named `read`, and `transaction read serializable as
    /// tx` a `read` block on a handle named `serializable`.
    pub(super) fn transaction(&mut self, start: Span) -> PResult<Expr> {
        self.bump();
        // A word is the mode's when a name, not `as`, follows it.
        let word = |p: &Self, at: usize, words: &[&str]| matches!(p.peek_at(at), Tok::Ident(w) if words.contains(&w.as_str()))
            && matches!(p.peek_at(at + 1), Tok::Ident(n) if n != "as");
        let mode = if word(self, 0, &["read"]) && word(self, 1, &["serializable"]) {
            self.bump();
            self.bump();
            TxMode::ReadSerializable
        } else if word(self, 0, &["read", "serializable", "snapshot"]) {
            let mode = match self.peek() {
                Tok::Ident(w) if w == "read" => TxMode::Read,
                Tok::Ident(w) if w == "serializable" => TxMode::Serializable,
                _ => TxMode::Snapshot,
            };
            self.bump();
            mode
        } else {
            TxMode::Write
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
