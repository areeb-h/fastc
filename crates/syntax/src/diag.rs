//! Source files, spans and diagnostics.
//!
//! Format: an `error:` line, a `-->` location,
//! the source line with a caret, and at most one `help:` line. No help line
//! at all when there is no hint — a bare `help:` is worse than silence.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Span {
        Span { start: start as u32, end: end as u32 }
    }
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

/// Stable lexical rule identities, independent of diagnostic wording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LexRule {
    RadixLiteral,
    IntegerRange,
    UnterminatedRawString,
    UnterminatedString,
    Escape,
    InterpolationOpen,
    InterpolationClose,
    UnsupportedSyntax,
    Character,
}

impl LexRule {
    pub const fn code(self) -> &'static str {
        match self {
            Self::RadixLiteral => "FC_LEX_RADIX_LITERAL",
            Self::IntegerRange => "FC_LEX_INTEGER_RANGE",
            Self::UnterminatedRawString => "FC_LEX_UNTERMINATED_RAW_STRING",
            Self::UnterminatedString => "FC_LEX_UNTERMINATED_STRING",
            Self::Escape => "FC_LEX_ESCAPE",
            Self::InterpolationOpen => "FC_LEX_INTERPOLATION_OPEN",
            Self::InterpolationClose => "FC_LEX_INTERPOLATION_CLOSE",
            Self::UnsupportedSyntax => "FC_LEX_UNSUPPORTED_SYNTAX",
            Self::Character => "FC_LEX_CHARACTER",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic { message: message.into(), span, help: None }
    }
    pub fn help(mut self, help: impl Into<String>) -> Diagnostic {
        let h = help.into();
        self.help = if h.is_empty() { None } else { Some(h) };
        self
    }
}

pub struct SourceFile {
    pub path: String,
    pub text: String,
    line_starts: Vec<usize>,
}

impl SourceFile {
    pub fn new(path: impl Into<String>, text: impl Into<String>) -> SourceFile {
        let text = text.into();
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        SourceFile { path: path.into(), text, line_starts }
    }

    /// 1-based line and Unicode scalar column. Interior UTF-8 byte offsets
    /// round down to the preceding character boundary; past EOF clamps to EOF.
    pub fn line_col(&self, pos: u32) -> (usize, usize) {
        let mut pos = (pos as usize).min(self.text.len());
        while !self.text.is_char_boundary(pos) {
            pos -= 1;
        }
        let line = match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        let col = self.text[start..pos].chars().count() + 1;
        (line + 1, col)
    }

    pub fn line_text(&self, line: usize) -> &str {
        let start = self.line_starts[line - 1];
        let end = self.line_starts.get(line).copied().unwrap_or(self.text.len());
        self.text[start..end].trim_end_matches(['\n', '\r'])
    }

    pub fn line_of(&self, pos: u32) -> usize {
        self.line_col(pos).0
    }

    pub fn render(&self, d: &Diagnostic) -> String {
        let (line, col) = self.line_col(d.span.start);
        // A bidirectional control character shown as it is would reorder
        // the line on screen; one replacement character stands for it, so
        // the caret still lines up.
        let text: String = self.line_text(line).chars().map(|c| if crate::lexer::is_bidi_control(c) { '\u{FFFD}' } else { c }).collect();
        let gutter = line.to_string();
        let pad = " ".repeat(gutter.len());
        let (end_line, end_col) = self.line_col(d.span.end.max(d.span.start.saturating_add(1)));
        let width = if end_line == line && end_col > col { end_col - col } else { 1 };
        let caret_pad: String = text.chars().take(col - 1).map(|c| if c == '\t' { '\t' } else { ' ' }).collect();
        let mut out = format!(
            "error: {}\n{pad}--> {}:{line}:{col}\n{gutter} | {text}\n{pad} | {caret_pad}{}\n",
            d.message,
            self.path,
            "^".repeat(width)
        );
        if let Some(h) = &d.help {
            out.push_str(&format!("help: {h}\n"));
        }
        out
    }

    /// Serialize one diagnostic using the existing v1 field contract.
    pub fn diagnostic_json(&self, d: &Diagnostic) -> String {
        let (line, col) = self.line_col(d.span.start);
        let (end_line, end_col) = self.line_col(d.span.end);
        format!(
            "{{\"file\":{},\"line\":{line},\"col\":{col},\"end_line\":{end_line},\"end_col\":{end_col},\"message\":{},\"help\":{}}}",
            json_str(&self.path), json_str(&d.message),
            d.help.as_deref().map(json_str).unwrap_or_else(|| "null".into())
        )
    }

    pub fn to_json(&self, diags: &[Diagnostic]) -> String {
        let mut out = String::from("[");
        for (i, d) in diags.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&self.diagnostic_json(d));
        }
        out.push(']');
        out
    }
}

pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Levenshtein distance between names, ignoring ASCII case, for "did you
/// mean" suggestions. Names are ASCII identifiers and module paths, so
/// bytes are characters (ADR 0091: the Fastc port compares the same).
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<u8> = a.bytes().map(|c| c.to_ascii_lowercase()).collect();
    let b: Vec<u8> = b.bytes().map(|c| c.to_ascii_lowercase()).collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The unique candidate within one edit of `name`, or None.
/// No fallback: a wrong suggestion is worse than none.
pub fn near_match<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut found: Option<&str> = None;
    for c in candidates {
        if c != name && edit_distance(name, c) <= 1 && name.len() > 1 {
            if found.is_some_and(|f| f != c) {
                return None;
            }
            found = Some(c);
        }
    }
    found
}

#[cfg(test)]
mod position_tests {
    use super::*;

    #[test]
    fn unicode_positions_and_rendering_are_total() {
        let sf = SourceFile::new("unicode.fc", "é🙂\nx");
        assert_eq!(sf.line_col(0), (1, 1));
        assert_eq!(sf.line_col(1), (1, 1));
        assert_eq!(sf.line_col(2), (1, 2));
        assert_eq!(sf.line_col(5), (1, 2));
        assert_eq!(sf.line_col(6), (1, 3));
        assert_eq!(sf.line_col(7), (2, 1));
        assert_eq!(sf.line_col(u32::MAX), (2, 2));
        let d = Diagnostic::new(Span::new(0, 0), "example");
        assert!(sf.render(&d).contains("^"));
        let d = Diagnostic::new(Span { start: u32::MAX, end: u32::MAX }, "example");
        assert!(sf.render(&d).contains("^"));
    }
}
