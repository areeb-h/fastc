//! `match` and patterns.

use super::*;

impl Parser {
    /// `match value { pattern => body … }`, one arm per line.
    pub(super) fn match_expr(&mut self) -> PResult<Expr> {
        let start = self.bump().span; // match
        let scrut = self.head_expr()?;
        self.expect_sym(Sym::LBrace, "to start the arms of the `match`")?;
        let mut arms = Vec::new();
        let mut comma_reported = false;
        let mut failed = false;
        loop {
            self.skip_newlines();
            if self.is_sym(Sym::RBrace) || *self.peek() == Tok::Eof {
                break;
            }
            // An arm that fails is skipped to the next line, like a
            // statement: the diagnostic stays, the `match` goes on.
            let Ok(arm) = self.arm() else {
                failed = true;
                self.synchronize();
                continue;
            };
            arms.push(arm);
            match self.peek() {
                Tok::Newline => {
                    self.bump();
                }
                Tok::Sym(Sym::RBrace) => {}
                Tok::Sym(Sym::Comma) => {
                    let span = self.bump().span;
                    if !comma_reported {
                        comma_reported = true;
                        let _: PResult<()> = self.error(span, "`match` arms are separated by new lines, not commas", "put each arm on its own line");
                    }
                }
                                t => {
                    let span = self.span();
                    let assign = matches!(t, Tok::Sym(Sym::Eq | Sym::PlusEq | Sym::MinusEq | Sym::StarEq | Sym::SlashEq
                        | Sym::AmpEq | Sym::BarEq | Sym::CaretEq | Sym::ShlEq | Sym::ShrEq));
                    let _: PResult<()> = if assign {
                        let arm = arms.last().map_or(span, |a: &Arm| a.span);
                        self.error(arm.to(span), "an arm's value is an expression, so it can't assign",
                            "make the arm a block: `pattern => { name = value }`")
                    } else {
                        let found = Self::describe(t);
                        self.error(span, format!("expected a new line after the arm, found {found}"), "put each arm on its own line")
                    };
                    // Go on at the next arm, so later arms aren't misread.
                    self.skip_rest_of_arm();
                }
            }
        }
        let end = self.expect_sym(Sym::RBrace, "to close the `match`")?;
        if arms.is_empty() && !failed {
            return self.error(start.to(end), "this `match` has no arms", "add one per case: `pattern => value`");
        }
        Ok(Expr { kind: ExprKind::Match { scrut: Box::new(scrut), arms }, span: start.to(end) })
    }

        /// Skips to the new line ending this arm, or to the `}` ending the
    /// `match`, passing over nested brackets.
    fn skip_rest_of_arm(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Newline if depth == 0 => return,
                Tok::Sym(Sym::RBrace) if depth == 0 => return,
                Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => depth += 1,
                Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => depth = depth.saturating_sub(1),
                _ => {}
            }
            self.bump();
        }
    }

    fn arm(&mut self) -> PResult<Arm> {
        let start = self.span();
        let pat = self.pattern()?;
        let guard = if self.eat_kw(Kw::If) { Some(self.guard_expr()?) } else { None };
        if !self.is_sym(Sym::FatArrow) {
            let span = self.span();
            let found = Self::describe(self.peek());
            return self.error(span, format!("expected `=>` after the pattern, found {found}"), "write `pattern => value`");
        }
        self.bump();
        // `=> fail E`, `=> return x`, `=> break`, `=> continue`: the arm
        // leaves, as `=> { fail E }` does (ADR 0082).
        let body = match self.peek() {
            Tok::Sym(Sym::LBrace) => ArmBody::Block(self.block()?),
            Tok::Kw(Kw::Return | Kw::Fail | Kw::Break | Kw::Continue) => {
                let s = self.nested(|p| p.stmt())?;
                let span = s.span;
                ArmBody::Block(Block { stmts: vec![s], span })
            }
            _ => ArmBody::Expr(self.expr()?),
        };
        Ok(Arm { pat, guard, body, span: start.to(self.prev_span()) })
    }

    /// One pattern, possibly `a | b | c`.
    pub(super) fn pattern(&mut self) -> PResult<Pat> {
        self.nested(|p| p.pattern_inner())
    }

    fn pattern_inner(&mut self) -> PResult<Pat> {
        let first = self.pattern_one()?;
        if !self.is_sym(Sym::Bar) {
            return Ok(first);
        }
        let mut alts = vec![first];
        while self.eat_sym(Sym::Bar) {
            alts.push(self.pattern_one()?);
        }
        let span = alts[0].span.to(alts[alts.len() - 1].span);
        Ok(Pat { kind: PatKind::Or(alts), span })
    }

    fn pattern_one(&mut self) -> PResult<Pat> {
        let start = self.span();
        let kind = match self.peek().clone() {
            Tok::Sym(Sym::LParen) => {
                self.bump();
                let mut items = vec![self.pattern()?];
                while self.eat_sym(Sym::Comma) && !self.is_sym(Sym::RParen) {
                    items.push(self.pattern()?);
                }
                let end = self.expect_sym(Sym::RParen, "to close the tuple pattern")?;
                if items.len() == 1 {
                    let p = items.pop().unwrap();
                    return Ok(Pat { kind: p.kind, span: start.to(end) });
                }
                PatKind::Tuple(items)
            }
            Tok::Ident(n) if n == "_" => {
                self.bump();
                PatKind::Wild
            }
            Tok::Ident(n) if n.starts_with(|c: char| c.is_ascii_uppercase()) || self.qualified_pattern() => {
                self.bump();
                // `shapes.Circle(r)`: a variant reached through a module,
                // named as a qualified constructor call names it.
                let n = if self.is_sym(Sym::Dot) {
                    self.bump();
                    // `Shape.` with no name after it, as while typing.
                    let (variant, _) = self.ident("a variant name")?;
                    format!("{n}.{variant}")
                } else {
                    n
                };
                let mut fields = Vec::new();
                if self.eat_sym(Sym::LParen) {
                    while !self.is_sym(Sym::RParen) {
                        // By name: `field: pattern`, or `field:` to bind it to its own
                        // name. Anything else is a pattern matched by position.
                        let named = matches!((self.peek(), self.peek_at(1)), (Tok::Ident(_), Tok::Sym(Sym::Colon)));
                        if named {
                            let (name, span) = self.ident("a field name")?;
                            self.bump(); // :
                            let pat = if matches!(self.peek(), Tok::Sym(Sym::Comma | Sym::RParen)) { None } else { Some(self.pattern()?) };
                            fields.push(FieldPat { name, span, pat });
                        } else {
                            let pat = self.pattern()?;
                            fields.push(FieldPat { name: String::new(), span: pat.span, pat: Some(pat) });
                        }
                        if !self.eat_sym(Sym::Comma) {
                            break;
                        }
                    }
                    let end = self.expect_sym(Sym::RParen, "to close the pattern")?;
                    if fields.is_empty() {
                        return self.error(start.to(end), format!("`{n}()` lists no fields"), format!("write `{n}` to match any {n}"));
                    }
                }
                PatKind::Variant { name: n, fields }
            }
            Tok::Ident(n) => {
                self.bump();
                PatKind::Bind(n)
            }
            Tok::Int(_) | Tok::Sym(Sym::Minus) => {
                let lo = self.pattern_int()?;
                if self.is_sym(Sym::DotDot) || self.is_sym(Sym::DotDotEq) {
                    let inclusive = self.bump().tok == Tok::Sym(Sym::DotDotEq);
                    let hi = self.pattern_int()?;
                    PatKind::Range { lo, hi, inclusive }
                } else {
                    PatKind::Int(lo)
                }
            }
            Tok::Byte(lo) => {
                self.bump();
                if self.is_sym(Sym::DotDot) || self.is_sym(Sym::DotDotEq) {
                    let inclusive = self.bump().tok == Tok::Sym(Sym::DotDotEq);
                    let Tok::Byte(hi) = *self.peek() else {
                        let (span, found) = (self.span(), Self::describe(self.peek()));
                        return self.error(span, format!("expected a byte to end the range, found {found}"), "a range of bytes is written 'a'..='z'");
                    };
                    self.bump();
                    PatKind::ByteRange { lo, hi, inclusive }
                } else {
                    PatKind::Byte(lo)
                }
            }
            Tok::Float(_, exact) => {
                let what = if exact.suffix { "decimals can't be patterns" } else { "floats can't be matched exactly" };
                return self.error(start, what, "use a guard instead: `x if x < 0.5 => …`");
            }
            Tok::Kw(Kw::True) => {
                self.bump();
                PatKind::Bool(true)
            }
            Tok::Kw(Kw::None) => {
                self.bump();
                PatKind::None
            }
            Tok::Kw(Kw::False) => {
                self.bump();
                PatKind::Bool(false)
            }
            Tok::Str(pieces) => {
                self.bump();
                let mut text = String::new();
                for p in pieces {
                    match p {
                        StrPiece::Lit(s) => text.push_str(&s),
                        StrPiece::Hole { .. } => {
                            return self.error(start, "a string pattern can't contain `{…}`", "match a plain string, or use a guard: `s if s == \"{x}\" => …`");
                        }
                    }
                }
                PatKind::Str(text)
            }
            Tok::Sym(Sym::LBracket) => {
                return self.error(start, "array patterns aren't supported yet", "use a guard: `xs if xs.count() == 0 => …`");
            }
            t => {
                let found = Self::describe(&t);
                return self.error(
                    start,
                    format!("expected a pattern, found {found}"),
                    "a pattern is a literal (`0`, `\"a\"`, `true`), a range (`1..10`), a variant (`Circle(r)`), a name, or `_`",
                );
            }
        };
        Ok(Pat { kind, span: start.to(self.prev_span()) })
    }

    /// At `module.Variant` written without spaces: a lowercase name, a
    /// `.` touching it and a capitalized name touching the `.`.
    fn qualified_pattern(&self) -> bool {
        let at = |n: usize| &self.toks[(self.pos + n).min(self.toks.len() - 1)];
        matches!((&at(0).tok, &at(1).tok, &at(2).tok), (Tok::Ident(m), Tok::Sym(Sym::Dot), Tok::Ident(v))
            if m != "_" && v.starts_with(|c: char| c.is_ascii_uppercase()))
            && at(0).span.end == at(1).span.start && at(1).span.end == at(2).span.start
    }

    /// An integer literal in a pattern, possibly negative.
    fn pattern_int(&mut self) -> PResult<i64> {
        let neg = self.eat_sym(Sym::Minus);
        match self.peek().clone() {
            Tok::Int(v) => {
                let span = self.bump().span;
                match i64::try_from(if neg { -v } else { v }) {
                    Ok(v) => Ok(v),
                    Err(_) => self.error(span, "a pattern's number must fit in an int", "match it with a guard instead: `x if x == …`"),
                }
            }
            t => {
                let span = self.span();
                let found = Self::describe(&t);
                self.error(span, format!("expected a whole number in the pattern, found {found}"), "")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::parser::parse_module;

    fn errors(src: &str) -> Vec<String> {
        parse_module(src).2.into_iter().map(|d| d.message).collect()
    }

    #[test]
    fn an_assigning_arm_is_named_and_the_next_arms_still_parse() {
        let errors = errors("fn f(t: int) {\n    mut b = false\n    match t {\n        1 => b = true\n        2 => {}\n        _ => b += 1\n    }\n}\n");
        assert_eq!(errors, ["an arm's value is an expression, so it can't assign"; 2]);
    }

    #[test]
    fn typed_names_unpacked_from_a_tuple_are_refused_with_the_fix() {
        let errors = errors("fn main() {\n    (a, b): (int, str) = (1, \"a\")\n}\n");
        assert_eq!(errors, ["names unpacked from a tuple can't be given types"]);
    }
}
