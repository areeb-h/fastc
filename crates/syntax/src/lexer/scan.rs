//! Where a string, an interpolation hole, a byte literal or an escape
//! ends, found without lexing it.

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
