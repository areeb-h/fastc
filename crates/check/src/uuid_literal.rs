//! A string literal where std.uuid's `Uuid` is expected (ADR 0100 section
//! 5): read when compiling, by the same rules as `parse`, and made into
//! the value, so the program parses nothing at run time.

use super::*;
use crate::builtins::KnownType;

/// Why some text isn't canonical UUID text: std.uuid's `UuidError`.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    Length(usize),
    Character(usize),
    Form(&'static str),
}

impl Refusal {
    /// std.uuid's `message(e)` for the same error.
    pub fn message(&self) -> String {
        match self {
            Refusal::Length(found) => format!("a UUID is 36 characters, `8-4-4-4-12` hexadecimal digits, not {found}"),
            Refusal::Character(at) => format!("the character at byte {at} isn't where a UUID has it: hexadecimal digits with hyphens after the 8th, 12th, 16th and 20th"),
            Refusal::Form(m) => m.to_string(),
        }
    }
}

fn digit(c: u8) -> Option<u64> {
    (c as char).to_digit(16).map(u64::from)
}

/// The two halves of canonical text, refused as std.uuid's `parse`
/// refuses it.
pub fn parse(text: &str) -> Result<(u64, u64), Refusal> {
    let b = text.as_bytes();
    if b.len() == 36 {
        let (mut hi, mut lo, mut n) = (0u64, 0u64, 0);
        for (i, &c) in b.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return Err(Refusal::Character(i));
                }
                continue;
            }
            let d = digit(c).ok_or(Refusal::Character(i))?;
            if n < 16 {
                hi = hi << 4 | d;
            } else {
                lo = lo << 4 | d;
            }
            n += 1;
        }
        return Ok((hi, lo));
    }
    if b.len() == 38 && text.starts_with('{') && text.ends_with('}') {
        return Err(Refusal::Form("this UUID is in braces, which `parse` doesn't read: take them off with `text[1..37]`"));
    }
    if text.to_lowercase().starts_with("urn:uuid:") {
        return Err(Refusal::Form("this is a UUID's URN, which `parse` doesn't read: read it with `parse_urn`"));
    }
    if b.len() == 32 && b.iter().all(|&c| digit(c).is_some()) {
        return Err(Refusal::Form("this UUID has no hyphens, which `parse` doesn't read: read it with `parse_hex`"));
    }
    Err(Refusal::Length(b.len()))
}

impl Checker<'_> {
    /// `parts`, a string, as the `Uuid` it writes, when `expected` is
    /// std.uuid's `Uuid`; `None` for any other type.
    pub(crate) fn uuid_literal(&mut self, cx: &mut FnCx, parts: &[ast::StrPart], expected: Option<&Ty>, span: Span) -> Option<(HExprKind, Ty)> {
        let t = expected?;
        if !self.is_known_type(t, KnownType::Uuid) {
            return None;
        }
        let mut text = String::new();
        for p in parts {
            match p {
                ast::StrPart::Lit(s) => text.push_str(s),
                ast::StrPart::Hole(h, _) => {
                    self.expr(cx, h, None);
                    self.err(span, "a `Uuid` written as a string is read when compiling, and this one has `{…}` holes", "make the text first and read it with `parse(text)?`, which can fail");
                    return Some((HExprKind::Int(0), Ty::Error));
                }
            }
        }
        match parse(&text) {
            Ok((hi, lo)) => {
                let half = |v: u64| HExpr { kind: HExprKind::Int(v as i64), ty: Ty::Fixed(Fixed::U64) };
                Some((HExprKind::Record { spread: None, fields: vec![(0, half(hi)), (1, half(lo))] }, t.clone()))
            }
            Err(r) => {
                let help = match &r {
                    Refusal::Character(at) => {
                        let c = text[*at..].chars().next().unwrap_or(' ');
                        format!("byte {at} is `{}`; write the canonical text, as `\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\"`", c.escape_default())
                    }
                    Refusal::Form(_) => "a literal is read as `parse` reads text: write the canonical `8-4-4-4-12` form".to_string(),
                    Refusal::Length(_) => "write the canonical text, as `\"6ba7b810-9dad-11d1-80b4-00c04fd430c8\"`".to_string(),
                };
                self.err(span, format!("this string isn't a UUID: {}", r.message()), help);
                Some((HExprKind::Int(0), Ty::Error))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_as_parse_does() {
        assert_eq!(parse("6BA7B810-9dad-11d1-80b4-00c04fd430c8"), Ok((0x6ba7b8109dad11d1, 0x80b400c04fd430c8)));
        assert_eq!(parse("6ba7b810-9dad-11d1-80b4-00c04fd430cg"), Err(Refusal::Character(35)));
        assert_eq!(parse("6ba7b810_9dad-11d1-80b4-00c04fd430c8"), Err(Refusal::Character(8)));
        assert!(matches!(parse("{6ba7b810-9dad-11d1-80b4-00c04fd430c8}"), Err(Refusal::Form(m)) if m.contains("braces")));
        assert!(matches!(parse("urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8"), Err(Refusal::Form(m)) if m.contains("parse_urn")));
        assert!(matches!(parse("6ba7b8109dad11d180b400c04fd430c8"), Err(Refusal::Form(m)) if m.contains("parse_hex")));
        assert_eq!(parse("abc"), Err(Refusal::Length(3)));
    }
}
