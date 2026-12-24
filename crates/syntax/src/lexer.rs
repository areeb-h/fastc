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
    /// `sql { … }` or `sql NAME { … }` (ADR 0083 section 3): the database's
    /// name and the body, read in SQL mode.
    Sql(Option<String>, Vec<SqlPiece>),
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

/// A piece of a `sql { … }` body.
#[derive(Clone, Debug, PartialEq)]
pub enum SqlPiece {
    /// SQL text, verbatim, and its byte offset in the file.
    Text { text: String, offset: usize },
    /// `$name` or `$name.field.field`: the names, and the offset of `$`.
    Path { names: Vec<String>, offset: usize },
    /// `$(expr)`: the expression's source and its offset in the file.
    Hole { src: String, offset: usize },
    /// `@{pred(args)}`: a predicate spliced in (ADR 0083 section 9), the
    /// call's source and its offset in the file.
    Splice { src: String, offset: usize },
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
    /// The nesting level of the head of an `if`, `while`, `for` or
    /// `match` being lexed: `sql {` at that level is a name and the body
    /// (ADR 0082's head rule), not a block.
    head: Option<usize>,
}

/// Lex `src`; `base` is the byte offset of `src` within its file (for holes).
pub fn lex(src: &str, base: usize) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lx = Lexer { src, bytes: src.as_bytes(), pos: 0, base, toks: Vec::new(), diags: Vec::new(), delims: Vec::new(), whitespace_end: 0, head: None };
    // A hole's text (`base` past 0) is part of a source already scanned.
    if base == 0 {
        lx.bidi_controls();
    }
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
        if self.head == Some(self.delims.len()) {
            self.head = None;
        }
        let span = self.span(start, start + 1);
        self.toks.push(Token { tok: Tok::Newline, span });
    }

    /// After the word `sql` at `start`: when `{` or a name and `{` follow
    /// on the same line, reads the block and gives true. Not after
    /// `catch` (`catch sql { … }` names the error), and not at the level of
    /// a head, where `if sql {` is a name and the body.
    fn sql_block(&mut self, start: usize) -> bool {
        if matches!(self.toks.last(), Some(Token { tok: Tok::Kw(Kw::Catch), .. })) || self.head == Some(self.delims.len()) {
            return false;
        }
        let skip = |mut p: usize| {
            while p < self.bytes.len() && matches!(self.bytes[p], b' ' | b'\t') {
                p += 1;
            }
            p
        };
        let mut p = skip(self.pos);
        let mut database = None;
        if p < self.bytes.len() && (self.bytes[p] == b'_' || self.bytes[p].is_ascii_alphabetic()) {
            let name_start = p;
            while p < self.bytes.len() && (self.bytes[p] == b'_' || self.bytes[p].is_ascii_alphanumeric()) {
                p += 1;
            }
            let name = &self.src[name_start..p];
            if keyword(name).is_some() {
                return false;
            }
            database = Some(name.to_string());
            p = skip(p);
        }
        if self.bytes.get(p) != Some(&b'{') {
            return false;
        }
        self.pos = p + 1;
        let pieces = self.sql_body(start);
        self.push(Tok::Sql(database, pieces), start);
        true
    }

    /// The body of a `sql` block, up to its balancing `}`, which it eats.
    /// Quotes and comments are passed over, so a brace or `$` inside one
    /// is text (ADR 0083 section 3).
    fn sql_body(&mut self, start: usize) -> Vec<SqlPiece> {
        let mut pieces = Vec::new();
        let mut text_start = self.pos;
        let mut depth = 0usize;
        let flush = |lx: &Lexer, pieces: &mut Vec<SqlPiece>, from: usize, to: usize| {
            if to > from {
                pieces.push(SqlPiece::Text { text: lx.src[from..to].to_string(), offset: lx.base + from });
            }
        };
        loop {
            let Some(&c) = self.bytes.get(self.pos) else {
                self.err(start, start + 3, "unclosed `sql {` block", "close it with `}`; braces inside quotes or comments don't count");
                flush(self, &mut pieces, text_start, self.pos);
                return pieces;
            };
            match c {
                b'}' if depth == 0 => {
                    flush(self, &mut pieces, text_start, self.pos);
                    self.pos += 1;
                    return pieces;
                }
                b'}' => {
                    depth -= 1;
                    self.pos += 1;
                }
                b'{' => {
                    depth += 1;
                    self.pos += 1;
                }
                b'\'' | b'"' | b'`' => {
                    // `E'…'` takes backslash escapes (PostgreSQL).
                    let escapes = c == b'\'' && self.pos > 0 && matches!(self.bytes[self.pos - 1], b'E' | b'e')
                        && (self.pos < 2 || !(self.bytes[self.pos - 2] == b'_' || self.bytes[self.pos - 2].is_ascii_alphanumeric()));
                    let quote_at = self.pos;
                    self.pos += 1;
                    loop {
                        match self.bytes.get(self.pos) {
                            None => {
                                self.err(quote_at, quote_at + 1, "unclosed quote in a `sql` block", "close it; a quote is doubled inside, as in 'it''s'");
                                break;
                            }
                            // A backslash ending the file escapes nothing.
                            Some(b'\\') if escapes => self.pos = (self.pos + 2).min(self.bytes.len()),
                            Some(&q) if q == c => {
                                self.pos += 1;
                                if self.bytes.get(self.pos) == Some(&c) {
                                    self.pos += 1;
                                } else {
                                    break;
                                }
                            }
                            Some(_) => self.pos += 1,
                        }
                    }
                }
                b'-' if self.peek(1) == b'-' => {
                    while self.pos < self.bytes.len() && self.bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'/' if self.peek(1) == b'*' => {
                    let open = self.pos;
                    match self.src[self.pos + 2..].find("*/") {
                        Some(i) => self.pos += 2 + i + 2,
                        None => {
                            self.pos = self.bytes.len();
                            self.err(open, open + 2, "unclosed comment in a `sql` block", "close it with `*/`");
                        }
                    }
                }
                b'@' if self.peek(1) == b'{' => {
                    let at = self.pos;
                    flush(self, &mut pieces, text_start, at);
                    let src_start = at + 2;
                    match self.fastc_until(src_start, b'}') {
                        Some(e) => {
                            pieces.push(SqlPiece::Splice { src: self.src[src_start..e].to_string(), offset: self.base + src_start });
                            self.pos = e + 1;
                        }
                        None => {
                            self.err(at, at + 2, "unclosed `@{` in a `sql` block", "close the predicate's call with `}`");
                            self.pos = self.bytes.len();
                        }
                    }
                    text_start = self.pos;
                }
                b'$' => {
                    let at = self.pos;
                    let next = self.peek(1);
                    if next == b'(' {
                        flush(self, &mut pieces, text_start, at);
                        let src_start = at + 2;
                        let end = self.fastc_parens(src_start);
                        match end {
                            Some(e) => {
                                pieces.push(SqlPiece::Hole { src: self.src[src_start..e].to_string(), offset: self.base + src_start });
                                self.pos = e + 1;
                            }
                            None => {
                                self.err(at, at + 2, "unclosed `$(` in a `sql` block", "close the expression with `)`");
                                self.pos = self.bytes.len();
                            }
                        }
                        text_start = self.pos;
                    } else if next == b'_' || next.is_ascii_alphabetic() {
                        // `$tag$`: dollar quoting (PostgreSQL), text to the closing tag.
                        let mut p = at + 1;
                        while p < self.bytes.len() && (self.bytes[p] == b'_' || self.bytes[p].is_ascii_alphanumeric()) {
                            p += 1;
                        }
                        if self.bytes.get(p) == Some(&b'$') {
                            self.dollar_quote(at, p + 1);
                            continue;
                        }
                        flush(self, &mut pieces, text_start, at);
                        let mut names = vec![self.src[at + 1..p].to_string()];
                        while self.bytes.get(p) == Some(&b'.') && self.bytes.get(p + 1).is_some_and(|&b| b == b'_' || b.is_ascii_alphabetic()) {
                            let s = p + 1;
                            p = s;
                            while p < self.bytes.len() && (self.bytes[p] == b'_' || self.bytes[p].is_ascii_alphanumeric()) {
                                p += 1;
                            }
                            names.push(self.src[s..p].to_string());
                        }
                        pieces.push(SqlPiece::Path { names, offset: self.base + at });
                        self.pos = p;
                        text_start = p;
                    } else if next == b'$' {
                        self.dollar_quote(at, at + 2);
                    } else {
                        // `$1` and a lone `$` stay text; the checker refuses
                        // them, naming `$x`.
                        self.pos += 1;
                    }
                }
                _ => self.pos += 1,
            }
        }
    }

    /// Dollar-quoted text from `open` (the tag ends before `body`) to its
    /// closing tag.
    fn dollar_quote(&mut self, open: usize, body: usize) {
        let tag = self.src[open..body].to_string();
        match self.src[body..].find(&tag) {
            Some(i) => self.pos = body + i + tag.len(),
            None => {
                self.pos = self.bytes.len();
                self.err(open, body, &format!("unclosed `{tag}` quote in a `sql` block"), &format!("close it with `{tag}`"));
            }
        }
    }

    /// The offset of the `)` closing a Fastc expression that starts at
    /// `from`, passing over strings, byte literals and nested brackets.
    fn fastc_parens(&self, from: usize) -> Option<usize> {
        self.fastc_until(from, b')')
    }

    /// Where Fastc source from `from` ends at an unnested `close`.
    fn fastc_until(&self, from: usize, close: u8) -> Option<usize> {
        let mut depth = 0usize;
        let mut p = from;
        while p < self.bytes.len() {
            match self.bytes[p] {
                c if c == close && depth == 0 => return Some(p),
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => depth = depth.saturating_sub(1),
                b'"' => {
                    p += 1;
                    while p < self.bytes.len() && self.bytes[p] != b'"' && self.bytes[p] != b'\n' {
                        if self.bytes[p] == b'\\' {
                            p += 1;
                        }
                        p += 1;
                    }
                }
                b'\'' => {
                    p += 1;
                    while p < self.bytes.len() && self.bytes[p] != b'\'' && self.bytes[p] != b'\n' {
                        if self.bytes[p] == b'\\' {
                            p += 1;
                        }
                        p += 1;
                    }
                }
                b'#' => {
                    while p < self.bytes.len() && self.bytes[p] != b'\n' {
                        p += 1;
                    }
                }
                _ => {}
            }
            p += 1;
        }
        None
    }

    /// Refuses every bidirectional control character in the source, in a
    /// string, a comment or anywhere else: it can make the text display
    /// in an order other than the one it compiles in. A string holds one
    /// written as an escape, `\u{202E}`.
    fn bidi_controls(&mut self) {
        let found: Vec<(usize, char)> = self.src.char_indices().filter(|&(_, c)| is_bidi_control(c)).collect();
        for (at, c) in found {
            let code = c as u32;
            self.err(
                at,
                at + c.len_utf8(),
                &format!("bidirectional control character U+{code:04X} in source"),
                &format!("it can make code display differently from how it compiles; remove it, or write `\\u{{{code:04X}}}` in a string"),
            );
        }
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
                    if word == "sql" && self.sql_block(start) {
                        continue;
                    }
                    let tok = match keyword(word) {
                        Some(k) => Tok::Kw(k),
                        None => Tok::Ident(word.to_string()),
                    };
                    match tok {
                        Tok::Kw(Kw::If | Kw::While | Kw::For | Kw::Match) if self.head.is_none() => self.head = Some(self.delims.len()),
                        Tok::Kw(Kw::Then) if self.head == Some(self.delims.len()) => self.head = None,
                        _ => {}
                    }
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
            // Too large a literal reads as infinity, which no literal is.
            if v.is_infinite() {
                self.err(start, self.pos, "float literal is too large for a float", "the largest float is about 1.8e308");
            }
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
                b'\\' if self.peek(1) == b'u' => {
                    let (ch, width) = unicode_escape(&self.bytes[self.pos..]);
                    match ch {
                        Some(ch) => lit.push(ch),
                        None => self.err(self.pos, self.pos + width, "invalid unicode escape", "write `\\u{…}` with 1 to 6 hex digits naming a Unicode scalar value, like `\\u{e9}`"),
                    }
                    self.pos += width;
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
                        None => self.err(self.pos, self.pos + width, "unknown escape sequence", "valid escapes: \\n \\t \\r \\0 \\\\ \\\" \\u{…}; write `{{` or `}}` for a brace"),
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
                    let Some(p) = hole_end(self.bytes, hole_start) else {
                        self.err(self.pos, self.pos + 1, "unclosed `{` in string", "close the interpolation with `}`, or write `{{` for a literal brace");
                        self.pos = self.bytes[hole_start..].iter().position(|&c| c == b'\n').map_or(self.bytes.len(), |n| hole_start + n);
                        continue;
                    };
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

    /// After a top-level `predicate NAME(…)` (ADR 0083 section 9), whose
    /// `{ … }` body is SQL, read as a `sql` block's is.
    fn predicate_head(&self) -> bool {
        if !self.delims.is_empty() || !matches!(self.toks.last(), Some(Token { tok: Tok::Sym(Sym::RParen), .. })) {
            return false;
        }
        let mut depth = 0usize;
        let mut i = self.toks.len();
        while i > 0 {
            i -= 1;
            match self.toks[i].tok {
                Tok::Sym(Sym::RParen) => depth += 1,
                Tok::Sym(Sym::LParen) => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Tok::Newline => return false,
                _ => {}
            }
        }
        let word = |j: usize, w: &str| matches!(&self.toks.get(j).map(|t| &t.tok), Some(Tok::Ident(x)) if x == w);
        if depth != 0 || i < 2 || !matches!(self.toks[i - 1].tok, Tok::Ident(_)) || !word(i - 2, "predicate") {
            return false;
        }
        match i.checked_sub(3) {
            None => true,
            Some(j) => matches!(self.toks[j].tok, Tok::Newline) || (word(j, "export") && (j == 0 || matches!(self.toks[j - 1].tok, Tok::Newline))),
        }
    }

    fn symbol(&mut self) {
        use Sym::*;
        let start = self.pos;
        let rest = &self.src[self.pos..];
        if rest.starts_with('{') && self.predicate_head() {
            self.pos += 1;
            let pieces = self.sql_body(start);
            self.push(Tok::Sql(None, pieces), start);
            return;
        }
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
                        LBrace => {
                            if self.head == Some(self.delims.len()) {
                                self.head = None;
                            }
                            self.delims.push(b'{')
                        }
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
        if is_bidi_control(ch) {
            // `bidi_controls` refused it.
            return;
        }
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
    fn unicode_escapes_and_bidirectional_controls() {
        let (tokens, diagnostics) = lex("\"a\\u{e9}\\u{1F600}{x}\"", 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let Tok::Str(pieces) = &tokens[0].tok else { panic!("{:?}", tokens[0].tok) };
        assert_eq!(pieces[0], StrPiece::Lit("a\u{e9}\u{1F600}".into()));
        for bad in ["\"\\u\"", "\"\\u{}\"", "\"\\u{110000}\"", "\"\\u{dfff}\"", "\"\\u{1234567}\"", "\"\\u{12\""] {
            let (_, diagnostics) = lex(bad, 0);
            assert_eq!(diagnostics.len(), 1, "{bad}: {diagnostics:?}");
        }
        // Raw in a comment, a string or between tokens: one error each.
        let src = "# \u{202E}\nx = \"\u{2066}\"\u{200F}\n";
        let (_, diagnostics) = lex(src, 0);
        let at: Vec<u32> = diagnostics.iter().map(|d| d.span.start).collect();
        assert_eq!(at, [2, 11, 15], "{diagnostics:?}");
        assert!(diagnostics.iter().all(|d| d.message.starts_with("bidirectional control character U+")));
    }

    #[test]
    fn interpolation_scans_skip_nested_strings() {
        let src = "\"{\"w{\"a:b\":>4}\"}-\"";
        let (tokens, diagnostics) = lex(src, 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let Tok::Str(pieces) = &tokens[0].tok else { panic!("{:?}", tokens[0].tok) };
        assert!(matches!(&pieces[0], StrPiece::Hole { src, .. } if src == "\"w{\"a:b\":>4}\""), "{pieces:?}");
        // Every short arrangement of the characters the scans care about
        // lexes without a panic, and a hole ends where its `}` is.
        let alphabet = ['"', '{', '}', '\\', 'u', ':', '\'', 'a'];
        let mut text = Vec::new();
        for n in 0..=5u32 {
            for k in 0..alphabet.len().pow(n) {
                text.clear();
                let mut k = k;
                for _ in 0..n {
                    text.push(alphabet[k % alphabet.len()]);
                    k /= alphabet.len();
                }
                let body: String = text.iter().collect();
                let _ = lex(&format!("\"{body}\""), 0);
                if let Some(end) = hole_end(body.as_bytes(), 0) {
                    assert_eq!(body.as_bytes()[end], b'}', "{body}");
                }
            }
        }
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

    fn sql_count(src: &str) -> usize {
        let (tokens, diagnostics) = lex(src, 0);
        assert!(diagnostics.is_empty(), "{src}: {diagnostics:?}");
        tokens.iter().filter(|t| matches!(t.tok, Tok::Sql(..))).count()
    }

    #[test]
    fn sql_block_head_rule() {
        // ADR 0082's head rule: in the head of `if`, `while`, `for` or
        // `match`, `sql {` at the head's own level is a name and a body.
        assert_eq!(sql_count("if sql {\n}"), 0);
        assert_eq!(sql_count("while sql { }"), 0);
        assert_eq!(sql_count("match sql {\n}"), 0);
        assert_eq!(sql_count("for x in sql { }"), 0);
        assert_eq!(sql_count("x = f() catch sql { 0 }"), 0);
        // Nested inside the head, or once the head ends, it is a block.
        assert_eq!(sql_count("if ok(sql { SELECT 1 }) {\n}"), 1);
        assert_eq!(sql_count("if a { q = sql { SELECT 1 } }"), 1);
        assert_eq!(sql_count("if a then sql { SELECT 1 } else b"), 1);
        assert_eq!(sql_count("q = sql { SELECT 1 }"), 1);
        assert_eq!(sql_count("q = sql main { SELECT 1 }"), 1);
        // On the next line, `{` doesn't open a block.
        assert_eq!(sql_count("q = sql\n{ }"), 0);
    }

    #[test]
    fn sql_block_pieces() {
        let (tokens, diagnostics) = lex("sql { SELECT '$a', \"$b\" -- $c }\n FROM t WHERE x = $d.e AND $$ $f $$ = $(g + 1) }", 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let Tok::Sql(None, pieces) = &tokens[0].tok else { panic!("{:?}", tokens[0].tok) };
        let values: Vec<String> = pieces.iter().filter_map(|p| match p {
            SqlPiece::Path { names, .. } => Some(names.join(".")),
            SqlPiece::Hole { src, .. } => Some(format!("({src})")),
            SqlPiece::Splice { src, .. } => Some(format!("@{{{src}}}")),
            SqlPiece::Text { .. } => None,
        }).collect();
        assert_eq!(values, ["d.e", "(g + 1)"]);
        let (tokens, diagnostics) = lex("sql { SELECT 1 WHERE @{p(a, f(b))} AND '@{q}' }", 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let Tok::Sql(None, pieces) = &tokens[0].tok else { panic!("{:?}", tokens[0].tok) };
        let splices: Vec<&str> = pieces.iter().filter_map(|p| match p {
            SqlPiece::Splice { src, .. } => Some(src.as_str()),
            _ => None,
        }).collect();
        // Inside a quoted string `@{q}` is text.
        assert_eq!(splices, ["p(a, f(b))"]);
        // Found by the self-hosted lexer port: a backslash ending the file
        // inside `E'…'` used to slice past the end.
        let (_, diagnostics) = lex("x = sql { E'a\\", 0);
        assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    }

    #[test]
    fn predicate_bodies_are_sql() {
        let (tokens, diagnostics) = lex("predicate cheap(max: int) { price < $max }
export predicate x() { 1 = 1 }
", 0);
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let bodies = tokens.iter().filter(|t| matches!(t.tok, Tok::Sql(None, _))).count();
        assert_eq!(bodies, 2);
        // Only a declaration at the start of a line reads its body as SQL.
        let (tokens, _) = lex("f = g(predicate) { }
x = predicate(a) {}
", 0);
        assert!(!tokens.iter().any(|t| matches!(t.tok, Tok::Sql(..))));
        // An unclosed body is reported.
        let (_, diagnostics) = lex("predicate p() { a = 1
", 0);
        assert!(!diagnostics.is_empty());
    }
}

/// What an interpolation scan is inside: a string literal, or a hole with
/// its count of open `{`.
enum Scan {
    Str,
    Hole(u32),
}

/// The index of the `}` closing the interpolation hole whose source starts
/// at `p`, on the same line. String literals inside it are skipped whole,
/// holes of their own included, and so are byte literals, so a `}`, `"` or
/// `:` in them neither closes the hole nor ends the string. `None` if the
/// line ends first. A stack, not recursion, holds the nesting.
pub(crate) fn hole_end(b: &[u8], p: usize) -> Option<usize> {
    scan_nested(b, p, Scan::Hole(1))
}

/// The index of the `"` closing the string literal whose opening `"` is at
/// `p`, skipping its holes as `hole_end` does.
pub(crate) fn string_end(b: &[u8], p: usize) -> Option<usize> {
    scan_nested(b, p + 1, Scan::Str)
}

/// The index just past a byte literal (`'a'`, `'\n'`, `'\x41'`) at `p`, if one is
/// there.
pub(crate) fn byte_literal_end(b: &[u8], p: usize) -> Option<usize> {
    match b.get(p + 1) {
        Some(b'\\') if b.get(p + 2) == Some(&b'x') && b.get(p + 5) == Some(&b'\'') => Some(p + 6),
        Some(b'\\') if b.get(p + 3) == Some(&b'\'') => Some(p + 4),
        Some(c) if *c != b'\'' && *c != b'\n' && b.get(p + 2) == Some(&b'\'') => Some(p + 3),
        _ => None,
    }
}

fn scan_nested(b: &[u8], mut p: usize, first: Scan) -> Option<usize> {
    let mut stack = vec![first];
    while p < b.len() && b[p] != b'\n' {
        let top = stack.last_mut()?;
        match top {
            Scan::Str => match b[p] {
                b'"' => {
                    stack.pop();
                    if stack.is_empty() {
                        return Some(p);
                    }
                }
                // `\u{…}` takes its braces with it.
                b'\\' if b.get(p + 1) == Some(&b'u') => p += unicode_escape(&b[p..]).1 - 1,
                b'\\' => p += 1,
                b'{' | b'}' if b.get(p + 1) == Some(&b[p]) => p += 1,
                b'{' => stack.push(Scan::Hole(1)),
                _ => {}
            },
            Scan::Hole(depth) => match b[p] {
                b'{' => *depth += 1,
                b'}' => {
                    *depth -= 1;
                    if *depth == 0 {
                        stack.pop();
                        if stack.is_empty() {
                            return Some(p);
                        }
                    }
                }
                b'"' => stack.push(Scan::Str),
                b'\'' => {
                    if let Some(end) = byte_literal_end(b, p) {
                        p = end;
                        continue;
                    }
                }
                _ => {}
            },
        }
        p += 1;
    }
    None
}

/// A bidirectional control character: an embedding, override or isolate,
/// or a directional mark.
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// The `\u{…}` escape at the start of `b` (its `\u` read): the character
/// it names, if it names one, and the bytes it takes.
pub(crate) fn unicode_escape(b: &[u8]) -> (Option<char>, usize) {
    if b.get(2) != Some(&b'{') {
        return (None, 2);
    }
    let n = b[3..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
    if b.get(3 + n) != Some(&b'}') {
        return (None, 3 + n);
    }
    let digits = std::str::from_utf8(&b[3..3 + n]).unwrap_or("");
    let code = if (1..=6).contains(&n) { u32::from_str_radix(digits, 16).ok() } else { None };
    (code.and_then(char::from_u32), 4 + n)
}
