//! Tokens.
//!
//! Newlines end statements, except inside `(` / `[`, and except before a line
//! that starts with `.` (top-to-bottom method chains).
//! Spellings from other languages (`&&`, `!`, `;`, `===`, `++`) are refused
//! where they're written, with the fix — and lexed as the right token so
//! parsing continues.

use crate::diag::{Diagnostic, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// Wide enough for every integer type; the checker decides if it fits.
    Int(i128),
    Float(f64),
    /// `'a'`, `'\n'`, `'\x7f'`: one byte (ADR 0082).
    Byte(u8),
    Str(Vec<StrPiece>),
    Ident(String),
    Kw(Kw),
    Sym(Sym),
    Newline,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StrPiece {
    Lit(String),
    /// Source text of an interpolation hole, and its byte offset in the file.
    Hole { src: String, offset: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kw {
    Fn, Type, Mut, If, Then, Else, Match, Catch, None, While, For, In, Return, Fail, Break, Continue, True, False, And, Or, Not, Assert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sym {
    LParen, RParen, LBracket, RBracket, LBrace, RBrace,
    Comma, Dot, DotDot, DotDotEq, Ellipsis, Colon, Arrow, FatArrow,
    Eq, EqEq, NotEq, Lt, Le, Gt, Ge,
    Plus, Minus, Star, Slash, SlashSlash, Percent,
    PlusEq, MinusEq, StarEq, SlashEq, Bar, Question, Bang,
    Amp, Caret, Tilde, Shl, Shr, AmpEq, BarEq, CaretEq, ShlEq, ShrEq,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

pub fn keyword(s: &str) -> Option<Kw> {
    Some(match s {
        "fn" => Kw::Fn,
        "type" => Kw::Type,
        "mut" => Kw::Mut,
        "if" => Kw::If,
        "then" => Kw::Then,
        "else" => Kw::Else,
        "match" => Kw::Match,
        "catch" => Kw::Catch,
        "none" => Kw::None,
        "while" => Kw::While,
        "for" => Kw::For,
        "in" => Kw::In,
        "return" => Kw::Return,
        "fail" => Kw::Fail,
        "break" => Kw::Break,
        "continue" => Kw::Continue,
        "true" => Kw::True,
        "false" => Kw::False,
        "and" => Kw::And,
        "or" => Kw::Or,
        "not" => Kw::Not,
        "assert" => Kw::Assert,
        _ => return None,
    })
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    base: usize,
    toks: Vec<Token>,
    diags: Vec<Diagnostic>,
    delims: Vec<u8>,
    whitespace_end: usize,
}

/// Lex `src`; `base` is the byte offset of `src` within its file (for holes).
pub fn lex(src: &str, base: usize) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lx = Lexer { src, bytes: src.as_bytes(), pos: 0, base, toks: Vec::new(), diags: Vec::new(), delims: Vec::new(), whitespace_end: 0 };
    lx.run();
    (lx.toks, lx.diags)
}

impl<'a> Lexer<'a> {
    fn span(&self, start: usize, end: usize) -> Span {
        Span::new(self.base + start, self.base + end)
    }

    fn push(&mut self, tok: Tok, start: usize) {
        let span = self.span(start, self.pos);
        self.toks.push(Token { tok, span });
    }

    fn err(&mut self, start: usize, end: usize, msg: &str, help: &str) {
        let d = Diagnostic::new(self.span(start, end), msg).help(help);
        if self.diags.len() < 128 {
            self.diags.push(d);
        }
    }

    fn peek(&self, off: usize) -> u8 {
        *self.bytes.get(self.pos + off).unwrap_or(&0)
    }

    fn newline(&mut self, start: usize) {
        if matches!(self.delims.last(), Some(b'(') | Some(b'[')) {
            return;
        }
        // A following line starting with `.` (but not `..`) or `|` (a sum
        // type's next variant, an or-pattern's next alternative) continues this one.
        let mut p = self.pos.max(self.whitespace_end);
        while p < self.bytes.len() && matches!(self.bytes[p], b' ' | b'\t' | b'\r' | b'\n') {
            p += 1;
        }
        self.whitespace_end = p;
        let next = self.bytes.get(p).copied();
        let after = self.bytes.get(p + 1).copied();
        if (next == Some(b'.') && after != Some(b'.')) || (next == Some(b'|') && after != Some(b'|')) {
            return;
        }
        if matches!(self.toks.last(), Some(Token { tok: Tok::Newline, .. }) | None) {
            return;
        }
        let span = self.span(start, start + 1);
        self.toks.push(Token { tok: Tok::Newline, span });
    }

    fn run(&mut self) {
        while self.pos < self.bytes.len() {
            if self.toks.len() >= 262_144 {
                self.diags.push(Diagnostic::new(self.span(self.pos, self.pos), "source token budget exceeded"));
                break;
            }
            let start = self.pos;
            let c = self.bytes[self.pos];
            match c {
                b' ' | b'\t' | b'\r' => self.pos += 1,
                b'\n' => {
                    self.pos += 1;
                    self.newline(start);
                }
                b'#' => {
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'0'..=b'9' => self.number(),
                b'"' => self.string(),
                b'\'' => self.byte_literal(),
                c if c == b'_' || c.is_ascii_alphabetic() => {
                    while self.pos < self.bytes.len() && (self.bytes[self.pos] == b'_' || self.bytes[self.pos].is_ascii_alphanumeric()) {
                        self.pos += 1;
                    }
                    let word = &self.src[start..self.pos];
                    let tok = match keyword(word) {
                        Some(k) => Tok::Kw(k),
                        None => Tok::Ident(word.to_string()),
                    };
                    self.push(tok, start);
                }
                _ => self.symbol(),
            }
        }
        let end = self.bytes.len();
        if !matches!(self.toks.last(), Some(Token { tok: Tok::Newline, .. }) | None) {
            let span = self.span(end, end);
            self.toks.push(Token { tok: Tok::Newline, span });
        }
        let span = self.span(end, end);
        self.toks.push(Token { tok: Tok::Eof, span });
    }

    fn number(&mut self) {
        let start = self.pos;
        // `0x` and `0b` literals, for masks and bit patterns (ADR 0011).
        let radix = match (self.peek(0), self.peek(1)) {
            (b'0', b'x') => 16,
            (b'0', b'b') => 2,
            _ => 10,
        };
        if radix != 10 {
            self.pos += 2;
            let digits_at = self.pos;
            while self.pos < self.bytes.len() && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_') {
                self.pos += 1;
            }
            let text: String = self.src[digits_at..self.pos].chars().filter(|&c| c != '_').collect();
            match u64::from_str_radix(&text, radix) {
                Ok(v) => self.push(Tok::Int(v as i128), start),
                Err(_) => {
                    let (what, help) = if radix == 16 { ("hex", "use digits 0-9 and a-f, at most 16 of them") } else { ("binary", "use digits 0 and 1, at most 64 of them") };
                    self.err(start, self.pos, &format!("invalid {what} literal"), help);
                    self.push(Tok::Int(0), start);
                }
            }
            return;
        }
        let digits = |lx: &mut Lexer| {
            while lx.pos < lx.bytes.len() && (lx.bytes[lx.pos].is_ascii_digit() || lx.bytes[lx.pos] == b'_') {
                lx.pos += 1;
            }
        };
        digits(self);
        // After a `.` it's a tuple index: `p.0.1` is two indexes, not `0.1`.
        let index = matches!(self.toks.last(), Some(Token { tok: Tok::Sym(Sym::Dot), .. }));
        let mut is_float = false;
        if !index && self.peek(0) == b'.' && self.peek(1).is_ascii_digit() {
            is_float = true;
            self.pos += 1;
            digits(self);
        }
        if !index
            && matches!(self.peek(0), b'e' | b'E')
            && (self.peek(1).is_ascii_digit() || (matches!(self.peek(1), b'+' | b'-') && self.peek(2).is_ascii_digit()))
        {
            is_float = true;
            self.pos += 2;
            digits(self);
        }
        let text: String = self.src[start..self.pos].chars().filter(|&c| c != '_').collect();
        if is_float {
            let v = text.parse::<f64>().unwrap_or(0.0);
            self.push(Tok::Float(v), start);
        } else {
            match text.parse::<u64>() {
                Ok(v) => self.push(Tok::Int(v as i128), start),
                Err(_) => {
                    self.err(start, self.pos, "integer literal is too large for any integer type", "the largest is u64's 18446744073709551615");
                    self.push(Tok::Int(0), start);
                }
            }
        }
    }

    fn string(&mut self) {
        let start = self.pos;
        if self.src[self.pos..].starts_with("\"\"\"") {
            // Raw string: no escapes, no interpolation, may span lines.
            self.pos += 3;
            match self.src[self.pos..].find("\"\"\"") {
                Some(i) => {
                    let text = self.src[self.pos..self.pos + i].to_string();
                    self.pos += i + 3;
                    self.push(Tok::Str(vec![StrPiece::Lit(text)]), start);
                }
                None => {
                    self.pos = self.bytes.len();
                    self.err(start, start + 3, "unterminated raw string", "close it with `\"\"\"`");
                    self.push(Tok::Str(vec![]), start);
                }
            }
            return;
        }
        self.pos += 1;
        let mut pieces = Vec::new();
        let mut lit = String::new();
        loop {
            if self.pos >= self.bytes.len() || self.bytes[self.pos] == b'\n' {
                self.err(start, start + 1, "unterminated string", "close it with `\"` on the same line, or use a raw string `\"\"\"…\"\"\"`");
                break;
            }
            let c = self.bytes[self.pos];
            match c {
                b'"' => {
                    self.pos += 1;
                    break;
                }
                b'\\' => {
                    let esc = self.peek(1);
                    let ch = match esc {
                        b'n' => Some('\n'),
                        b't' => Some('\t'),
                        b'r' => Some('\r'),
                        b'0' => Some('\0'),
                        b'\\' => Some('\\'),
                        b'"' => Some('"'),
                        _ => None,
                    };
                    // An unknown escape takes the whole character after the
                    // `\`, so scanning stays on a character boundary.
                    let width = 1 + self.src[self.pos + 1..].chars().next().map_or(0, char::len_utf8);
                    match ch {
                        Some(ch) => lit.push(ch),
                        None => self.err(self.pos, self.pos + width, "unknown escape sequence", "valid escapes: \\n \\t \\r \\0 \\\\ \\\"; write `{{` or `}}` for a brace"),
                    }
                    self.pos += width;
                }
                b'{' if self.peek(1) == b'{' => {
                    lit.push('{');
                    self.pos += 2;
                }
                b'}' if self.peek(1) == b'}' => {
                    lit.push('}');
                    self.pos += 2;
                }
                b'{' => {
                    let hole_start = self.pos + 1;
                    let mut depth = 1;
                    let mut p = hole_start;
                    while p < self.bytes.len() && self.bytes[p] != b'\n' {
                        match self.bytes[p] {
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            b'"' => {
                                // skip a nested string literal
                                p += 1;
                                while p < self.bytes.len() && self.bytes[p] != b'"' && self.bytes[p] != b'\n' {
                                    if self.bytes[p] == b'\\' {
                                        p += 1;
                                    }
                                    p += 1;
                                }
                            }
                            _ => {}
                        }
                        p += 1;
                    }
                    if depth != 0 {
                        self.err(self.pos, self.pos + 1, "unclosed `{` in string", "close the interpolation with `}`, or write `{{` for a literal brace");
                        self.pos = p;
                        continue;
                    }
                    if !lit.is_empty() {
                        pieces.push(StrPiece::Lit(std::mem::take(&mut lit)));
                    }
                    pieces.push(StrPiece::Hole { src: self.src[hole_start..p].to_string(), offset: self.base + hole_start });
                    self.pos = p + 1;
                }
                b'}' => {
                    self.err(self.pos, self.pos + 1, "unmatched `}` in string", "write `}}` for a literal brace");
                    self.pos += 1;
                }
                _ => {
                    let ch = self.src[self.pos..].chars().next().unwrap();
                    lit.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        if !lit.is_empty() || pieces.is_empty() {
            pieces.push(StrPiece::Lit(lit));
        }
        self.push(Tok::Str(pieces), start);
    }

    /// `'a'`: one ASCII character or an escape, as a `byte` (ADR 0082).
    /// A character outside ASCII is more than one byte in UTF-8, so it is
    /// refused rather than read as a Unicode scalar.
    fn byte_literal(&mut self) {
        let start = self.pos;
        let len = self.bytes.len();
        self.pos += 1;
        let at_end = |lx: &Lexer, p: usize| p >= len || lx.bytes[p] == b'\n';
        if at_end(self, self.pos) {
            self.err(start, start + 1, "unterminated byte literal", "a byte literal is one character between single quotes, such as 'a'");
            self.push(Tok::Byte(0), start);
            return;
        }
        let mut value = 0u8;
        let mut ascii = true;
        match self.bytes[self.pos] {
            b'\'' => {
                self.pos += 1;
                self.err(start, self.pos, "empty byte literal", "a byte literal holds one character, such as 'a'; an empty string is \"\"");
                self.push(Tok::Byte(0), start);
                return;
            }
            b'\\' if at_end(self, self.pos + 1) => {
                self.err(start, start + 1, "unterminated byte literal", "a byte literal is one character between single quotes, such as 'a'");
                self.pos += 1;
                self.push(Tok::Byte(0), start);
                return;
            }
            b'\\' => {
                let esc_at = self.pos;
                let simple = match self.bytes[self.pos + 1] {
                    b'n' => Some(b'\n'),
                    b't' => Some(b'\t'),
                    b'r' => Some(b'\r'),
                    b'0' => Some(0),
                    b'\\' => Some(b'\\'),
                    b'\'' => Some(b'\''),
                    _ => None,
                };
                if let Some(v) = simple {
                    value = v;
                    self.pos += 2;
                } else if self.bytes[self.pos + 1] == b'x' {
                    self.pos += 2;
                    let digits = self.bytes[self.pos..].iter().take(2).take_while(|b| b.is_ascii_hexdigit()).count();
                    let text = &self.src[self.pos..self.pos + digits];
                    self.pos += digits;
                    match (digits, u8::from_str_radix(text, 16)) {
                        (2, Ok(v)) => value = v,
                        _ => self.err(esc_at, self.pos, "`\\x` takes two hex digits", "write a byte by its value as '\\x00' to '\\xff'"),
                    }
                } else {
                    // An unknown escape takes the whole character after the
                    // `\`, as in a string.
                    let width = 1 + self.src[self.pos + 1..].chars().next().map_or(0, char::len_utf8);
                    self.err(self.pos, self.pos + width, "unknown escape sequence", "valid escapes in a byte literal: \\n \\t \\r \\0 \\\\ \\' and \\xNN");
                    self.pos += width;
                }
            }
            c if c < 0x80 => {
                value = c;
                self.pos += 1;
            }
            _ => {
                ascii = false;
                self.pos += self.src[self.pos..].chars().next().map_or(1, char::len_utf8);
            }
        }
        if self.pos < len && self.bytes[self.pos] == b'\'' {
            self.pos += 1;
            if !ascii {
                let text = &self.src[start + 1..self.pos - 1];
                self.err(
                    start,
                    self.pos,
                    &format!("`'{text}'` is {} bytes in UTF-8, not one byte", text.len()),
                    &format!("a byte literal is one ASCII character; compare with the string \"{text}\", or with its bytes"),
                );
            }
            self.push(Tok::Byte(value), start);
            return;
        }
        // More than one character: a string written with single quotes,
        // as in other languages, or a quote that never closes.
        let line_end = self.bytes[self.pos..].iter().position(|&b| b == b'\n').map_or(len, |i| self.pos + i);
        match self.bytes[self.pos..line_end].iter().position(|&b| b == b'\'') {
            Some(i) => {
                self.pos += i + 1;
                self.err(start, self.pos, "a byte literal holds one character", "strings use double quotes: \"text\"");
            }
            None => self.err(start, start + 1, "unterminated byte literal", "close it with `'`, or use double quotes for a string"),
        }
        self.push(Tok::Byte(0), start);
    }

    fn symbol(&mut self) {
        use Sym::*;
        let start = self.pos;
        let rest = &self.src[self.pos..];
        let table: &[(&str, Option<Sym>)] = &[
            ("...", Some(Ellipsis)),
            ("..=", Some(DotDotEq)),
            ("<<=", Some(ShlEq)),
            (">>=", Some(ShrEq)),
            ("===", None),
            ("!==", None),
            ("->", Some(Arrow)),
            ("=>", Some(FatArrow)),
            ("==", Some(EqEq)),
            ("!=", Some(NotEq)),
            ("<<", Some(Shl)),
            (">>", Some(Shr)),
            ("<=", Some(Le)),
            (">=", Some(Ge)),
            ("//", Some(SlashSlash)),
            ("+=", Some(PlusEq)),
            ("-=", Some(MinusEq)),
            ("*=", Some(StarEq)),
            ("/=", Some(SlashEq)),
            ("..", Some(DotDot)),
            ("&&", None),
            ("||", None),
            ("&=", Some(AmpEq)),
            ("|=", Some(BarEq)),
            ("^=", Some(CaretEq)),
            ("??", None),
            ("?", Some(Question)),
            ("|", Some(Bar)),
            ("&", Some(Amp)),
            ("^", Some(Caret)),
            ("~", Some(Tilde)),
            ("++", None),
            ("--", None),
            ("(", Some(LParen)),
            (")", Some(RParen)),
            ("[", Some(LBracket)),
            ("]", Some(RBracket)),
            ("{", Some(LBrace)),
            ("}", Some(RBrace)),
            (",", Some(Comma)),
            (".", Some(Dot)),
            (":", Some(Colon)),
            ("=", Some(Eq)),
            ("<", Some(Lt)),
            (">", Some(Gt)),
            ("+", Some(Plus)),
            ("-", Some(Minus)),
            ("*", Some(Star)),
            ("/", Some(Slash)),
            ("%", Some(Percent)),
            ("!", Some(Bang)),
            (";", None),
        ];
        // `int??` is two `?`s (the parser explains it); only a spaced
        // `a ?? b` is the operator from other languages.
        let spaced = start == 0 || self.src.as_bytes()[start - 1].is_ascii_whitespace();
        for (text, sym) in table {
            if !rest.starts_with(text) || (*text == "??" && !spaced) {
                continue;
            }
            self.pos += text.len();
            let end = self.pos;
            match sym {
                Some(s) => {
                    match s {
                        LParen => self.delims.push(b'('),
                        LBracket => self.delims.push(b'['),
                        LBrace => self.delims.push(b'{'),
                        RParen | RBracket | RBrace => {
                            self.delims.pop();
                        }
                        _ => {}
                    }
                    self.push(Tok::Sym(*s), start);
                }
                None => {
                    let (msg, help, tok) = match *text {
                        "===" => ("`===` is not an operator in fastc", "use `==`: equality is always strict", Some(Tok::Sym(EqEq))),
                        "!==" => ("`!==` is not an operator in fastc", "use `!=`", Some(Tok::Sym(NotEq))),
                        "&&" => ("`&&` is not an operator in fastc", "use `and`", Some(Tok::Kw(Kw::And))),
                        "||" => ("`||` is not an operator in fastc", "use `or`", Some(Tok::Kw(Kw::Or))),
                        "??" => ("`??` is not an operator in fastc", "use `catch`: `x catch fallback`", Some(Tok::Kw(Kw::Catch))),
                        "++" => ("`++` is not an operator in fastc", "use `x += 1`", None),
                        "--" => ("`--` is not an operator in fastc", "use `x -= 1`", None),
                        ";" => ("fastc doesn't use semicolons", "end the statement with a new line", Some(Tok::Newline)),
                        _ => unreachable!(),
                    };
                    self.err(start, end, msg, help);
                    if let Some(t) = tok {
                        if t == Tok::Newline {
                            self.newline(start);
                        } else {
                            self.push(t, start);
                        }
                    }
                }
            }
            return;
        }
        let ch = rest.chars().next().unwrap();
        self.pos += ch.len_utf8();
        let help = match ch {
            '&' | '^' | '~' => "bitwise operators aren't in fastc yet",
            '`' => "use \"…{expr}…\" for interpolation",
            _ => "",
        };
        self.err(start, self.pos, &format!("unexpected character `{ch}`"), help);
    }
}

#[cfg(test)]
mod resource_tests {
    use super::*;

    #[test]
    fn whitespace_lookahead_preserves_continuations() {
        let source = format!("x\n{} .count()\ny", "\n ".repeat(100_000));
        let (tokens, diagnostics) = lex(&source, 0);
        assert!(diagnostics.is_empty());
        assert_eq!(tokens[1].tok, Tok::Sym(Sym::Dot));
        assert_eq!(tokens.iter().filter(|t| t.tok == Tok::Newline).count(), 2);
    }

    #[test]
    fn unknown_escape_takes_the_whole_character() {
        // Found by the self-hosted lexer comparison (ADR 0071): `\é` used to
        // leave scanning inside `é` and panic.
        let (tokens, diagnostics) = lex("\"\\é x\"", 0);
        assert_eq!(diagnostics.len(), 1);
        assert_eq!((diagnostics[0].span.start, diagnostics[0].span.end), (1, 4));
        assert_eq!(tokens[0].tok, Tok::Str(vec![StrPiece::Lit(" x".into())]));
        let (_, diagnostics) = lex("\"\\", 0);
        assert_eq!((diagnostics[0].span.start, diagnostics[0].span.end), (1, 2));
    }

    #[test]
    fn token_and_diagnostic_budgets() {
        let (tokens, diagnostics) = lex(&"x ".repeat(270_000), 0);
        assert!(tokens.len() <= 262_146);
        assert!(!diagnostics.is_empty());
        assert_eq!(tokens.last().unwrap().tok, Tok::Eof);
        let (_, diagnostics) = lex(&"@ ".repeat(1000), 0);
        assert_eq!(diagnostics.len(), 128);
    }
}
