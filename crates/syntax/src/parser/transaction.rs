//! `transaction [read | serializable | snapshot | read serializable] db as
//! tx [lock_timeout 2s] [statement_timeout 30s] { … }` (ADR 0083 section
//! 8, ADR 0084 Revision 2 and PG3c).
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
        let mut limits = TxLimits::default();
        while let Tok::Ident(w) = self.peek() {
            let lock = match w.as_str() {
                "lock_timeout" => true,
                "statement_timeout" => false,
                _ => break,
            };
            let word = if lock { "lock_timeout" } else { "statement_timeout" };
            let at = self.span();
            self.bump();
            let ms = self.duration(word)?;
            let slot = if lock { &mut limits.lock } else { &mut limits.statement };
            if slot.is_some() {
                return self.error(at, format!("`{word}` is written twice"), format!("write `{word}` once"));
            }
            *slot = Some(TxLimit { ms, span: at.to(self.prev_span()) });
        }
        if !self.is_sym(Sym::LBrace) {
            let span = self.span();
            return self.error(span, "expected `{` and the transaction's body", "write `transaction db as tx { … }`");
        }
        let body = self.block()?;
        let span = start.to(self.prev_span());
        Ok(Expr { kind: ExprKind::Transaction { mode, handle: Box::new(handle), name, name_span, limits, body }, span })
    }

    /// A limit's duration after `word`: a whole number and its unit, `ms`,
    /// `s`, `m` or `h`, with no space between, from 1ms to a day; in
    /// milliseconds.
    fn duration(&mut self, word: &str) -> PResult<u32> {
        let help = "write a whole number and its unit with no space: `500ms`, `2s`, `1m` or `1h`, at most `24h`";
        let at = self.span();
        let &Tok::Int(n) = self.peek() else {
            return self.error(at, format!("expected a duration such as `2s` after `{word}`"), help);
        };
        self.bump();
        let unit = match self.peek() {
            Tok::Ident(u) if self.span().start == at.end => match u.as_str() {
                "ms" => Some(1),
                "s" => Some(1000),
                "m" => Some(60_000),
                "h" => Some(3_600_000),
                _ => None,
            },
            _ => None,
        };
        let Some(unit) = unit else {
            return self.error(at, format!("expected a duration such as `2s` after `{word}`"), help);
        };
        self.bump();
        let span = at.to(self.prev_span());
        if n == 0 {
            return self.error(span, format!("a `{word}` of 0 would turn the limit off"), format!("leave `{word}` out for the server's own setting"));
        }
        if n > i128::from(TX_LIMIT_MAX_MS / unit) {
            return self.error(span, format!("a `{word}` is at most a day"), help);
        }
        Ok(n as u32 * unit)
    }
}
