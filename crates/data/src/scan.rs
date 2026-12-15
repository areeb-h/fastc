//! The checks every `sql { … }` block gets whatever the schema (ADR 0083
//! sections 3, 4 and 7): one statement, no refused statement, and no
//! parameter written in the engine's own form. Text inside quotes and
//! comments is passed over by the engine's quoting rules.

use crate::engine::{Engine, NativeParameter};

/// A block's body: SQL text with its byte offset in the file, and the
/// places `$` values go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str, usize),
    Value,
}

/// Something refused, at a byte range of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub help: String,
}

/// The block's problems, in source order.
pub fn check(engine: &dyn Engine, pieces: &[Piece]) -> Vec<Problem> {
    scan(engine, pieces, false)
}

/// A predicate body's problems (ADR 0083 section 9): what a block refuses,
/// and anything that would let its text escape the parentheses it is
/// spliced in, so precedence is kept: a `;`, or a parenthesis that closes
/// one the body didn't open or is left open. `@{…}` and `$` values count
/// as values.
pub fn predicate(engine: &dyn Engine, pieces: &[Piece]) -> Vec<Problem> {
    scan(engine, pieces, true)
}

fn scan(engine: &dyn Engine, pieces: &[Piece], predicate: bool) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut words: Vec<(String, usize)> = Vec::new();
    let mut ended: Option<usize> = None;
    let mut empty = true;
    let quoting = engine.quoting();
    let natives = engine.native_parameters();
    let mut first_offset = 0;
    for piece in pieces {
        let (text, base) = match piece {
            Piece::Value => {
                if let Some(at) = ended.take() {
                    problems.push(more_than_one(at));
                }
                empty = false;
                continue;
            }
            Piece::Text(t, b) => (*t, *b),
        };
        if first_offset == 0 {
            first_offset = base;
        }
        let b = text.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            match c {
                b' ' | b'\t' | b'\r' | b'\n' => i += 1,
                b'-' if b.get(i + 1) == Some(&b'-') => {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                }
                b'/' if b.get(i + 1) == Some(&b'*') => i = comment_end(b, i, quoting.nested_block_comments),
                _ => {
                    if let Some(at) = ended.take() {
                        problems.push(more_than_one(at));
                    }
                    empty = false;
                    match c {
                        b';' if predicate => {
                            problems.push(Problem {
                                start: base + i,
                                end: base + i + 1,
                                message: "a predicate is one SQL condition, so it holds no `;`".into(),
                                help: "write one condition, joined with AND or OR".into(),
                            });
                            i += 1;
                        }
                        b'(' if predicate => {
                            open.push(base + i);
                            i += 1;
                        }
                        b')' if predicate => {
                            if open.pop().is_none() {
                                problems.push(Problem {
                                    start: base + i,
                                    end: base + i + 1,
                                    message: "this `)` closes a parenthesis the predicate didn't open".into(),
                                    help: "a predicate is spliced in parentheses of its own, so its own must balance".into(),
                                });
                            }
                            i += 1;
                        }
                        b';' => {
                            ended = Some(base + i);
                            i += 1;
                        }
                        b'\'' => {
                            let escapes = quoting.escape_strings && i > 0 && matches!(b[i - 1], b'E' | b'e');
                            i = quote_end(b, i, b'\'', escapes);
                        }
                        b'"' => i = quote_end(b, i, b'"', false),
                        b'`' if quoting.backtick_and_bracket_identifiers => i = quote_end(b, i, b'`', false),
                        b'[' if quoting.backtick_and_bracket_identifiers && !after_word(b, i) => i = quote_end(b, i, b']', false),
                        b'$' if quoting.dollar_quoting && dollar_tag(b, i).is_some() => {
                            let tag_end = dollar_tag(b, i).unwrap();
                            let tag = &text[i..tag_end];
                            i = text[tag_end..].find(tag).map_or(b.len(), |k| tag_end + k + tag.len());
                        }
                        b'?' | b':' | b'@' | b'$' => {
                            let start = i;
                            i += 1;
                            let name_end = i + b[i..].iter().take_while(|&&x| x == b'_' || x.is_ascii_alphanumeric()).count();
                            let digits = b[i..name_end].iter().all(u8::is_ascii_digit);
                            let form = match c {
                                b'?' if name_end > i && digits => Some(NativeParameter::NumberedQuestion),
                                b'?' => Some(NativeParameter::Question),
                                b':' if name_end > i && !digits && b.get(start.wrapping_sub(1)) != Some(&b':') && b.get(i) != Some(&b':') => Some(NativeParameter::Colon),
                                b'@' if name_end > i => Some(NativeParameter::At),
                                b'$' if name_end > i && digits => Some(NativeParameter::DollarNumber),
                                _ => None,
                            };
                            let refused = match form {
                                // `$1` is SQLite's `$AAAA` form too; a lone `$` or `?` is
                                // never Fastc's.
                                Some(NativeParameter::DollarNumber) | Some(NativeParameter::Question) => true,
                                Some(f) => natives.contains(&f),
                                None => false,
                            };
                            if refused {
                                let written = &text[start..name_end.max(start + 1)];
                                problems.push(Problem {
                                    start: base + start,
                                    end: base + name_end.max(start + 1),
                                    message: format!("`{written}` is {}'s own parameter form, which a `sql` block doesn't take", engine.title()),
                                    help: "bind a value with `$name`, `$a.field` or `$(expression)`".into(),
                                });
                            }
                            i = name_end.max(start + 1);
                        }
                        c if c == b'_' || c.is_ascii_alphabetic() => {
                            let start = i;
                            while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
                                i += 1;
                            }
                            if words.len() < 3 {
                                words.push((text[start..i].to_ascii_uppercase(), base + start));
                            }
                        }
                        _ => i += 1,
                    }
                }
            }
        }
    }
    if predicate {
        for at in open {
            problems.push(Problem { start: at, end: at + 1, message: "this `(` is never closed".into(),
                help: "a predicate is spliced in parentheses of its own, so its own must balance".into() });
        }
        problems.sort_by_key(|p| p.start);
        return problems;
    }
    if empty {
        problems.push(Problem { start: first_offset, end: first_offset, message: "this `sql` block holds no statement".into(), help: "write one statement, such as `sql { SELECT 1 }`".into() });
        return problems;
    }
    let leading: Vec<&str> = words.iter().map(|(w, _)| w.as_str()).collect();
    if let Some(r) = engine.refused_statement(&leading) {
        let (word, at) = &words[0];
        problems.insert(0, Problem { start: *at, end: at + word.len(), message: r.message, help: r.help });
    }
    problems
}

fn more_than_one(at: usize) -> Problem {
    Problem {
        start: at,
        end: at + 1,
        message: "a `sql` block holds one statement".into(),
        help: "write each statement in its own block; `exec` runs a setup script of several".into(),
    }
}

/// Whether `b[i]` follows a name or a closing bracket, as `[` does in an
/// array subscript rather than a quoted identifier.
pub(crate) fn after_word(b: &[u8], i: usize) -> bool {
    i > 0 && (b[i - 1] == b'_' || b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b']' || b[i - 1] == b')')
}

/// The end of a quote opened at `i` by `open` and closed by `close`; a
/// doubled closing quote is one character.
pub(crate) fn quote_end(b: &[u8], i: usize, close: u8, escapes: bool) -> usize {
    let mut p = i + 1;
    while p < b.len() {
        if escapes && b[p] == b'\\' {
            p += 2;
            continue;
        }
        if b[p] == close {
            if b.get(p + 1) == Some(&close) && close != b']' {
                p += 2;
                continue;
            }
            return p + 1;
        }
        p += 1;
    }
    b.len()
}

pub(crate) fn comment_end(b: &[u8], i: usize, nested: bool) -> usize {
    let mut depth = 0;
    let mut p = i;
    while p + 1 < b.len() {
        if b[p] == b'/' && b[p + 1] == b'*' && (nested || depth == 0) {
            depth += 1;
            p += 2;
        } else if b[p] == b'*' && b[p + 1] == b'/' {
            depth -= 1;
            p += 2;
            if depth == 0 {
                return p;
            }
        } else {
            p += 1;
        }
    }
    b.len()
}

/// The end of a `$tag$` opening dollar quote at `i`.
pub(crate) fn dollar_tag(b: &[u8], i: usize) -> Option<usize> {
    let mut p = i + 1;
    if b.get(p).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    while p < b.len() && (b[p] == b'_' || b[p].is_ascii_alphanumeric()) {
        p += 1;
    }
    (b.get(p) == Some(&b'$')).then_some(p + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine as find;

    fn problems(engine: &str, pieces: &[Piece]) -> Vec<String> {
        check(find(engine).unwrap(), pieces).into_iter().map(|p| p.message).collect()
    }

    #[test]
    fn a_plain_select_with_values_passes() {
        let p = [Piece::Text("SELECT id FROM books WHERE genre = ", 10), Piece::Value, Piece::Text(" AND year > ", 50), Piece::Value];
        assert!(problems("sqlite", &p).is_empty());
        assert!(problems("postgres", &p).is_empty());
    }

    #[test]
    fn native_parameters_are_refused_outside_quotes() {
        for native in ["?", "?1", ":name", "@name", "$1"] {
            let text = format!("SELECT * FROM t WHERE a = {native}");
            let found = problems("sqlite", &[Piece::Text(&text, 0)]);
            assert_eq!(found.len(), 1, "{native}: {found:?}");
            assert!(found[0].contains("own parameter form"), "{found:?}");
        }
        assert!(problems("sqlite", &[Piece::Text("SELECT '?', \":x\", 'a@b' -- ? :x\n FROM t /* @y */", 0)]).is_empty());
        // PostgreSQL's casts and slices aren't parameters.
        assert!(problems("postgres", &[Piece::Text("SELECT a::text, b[1:2] FROM t", 0)]).is_empty());
        assert_eq!(problems("postgres", &[Piece::Text("SELECT $1", 0)]).len(), 1);
        assert!(problems("postgres", &[Piece::Text("SELECT $f$ ? $1 $f$", 0)]).is_empty());
    }

    #[test]
    fn one_statement_per_block() {
        assert!(problems("sqlite", &[Piece::Text("SELECT 1;", 0)]).is_empty());
        assert!(problems("sqlite", &[Piece::Text("SELECT 1; -- done\n", 0)]).is_empty());
        let two = problems("sqlite", &[Piece::Text("SELECT 1; SELECT 2", 0)]);
        assert_eq!(two, ["a `sql` block holds one statement"]);
        assert_eq!(problems("sqlite", &[Piece::Text("SELECT 1;", 0), Piece::Value]).len(), 1);
        assert!(problems("sqlite", &[Piece::Text("SELECT ';' FROM t", 0)]).is_empty());
    }

    #[test]
    fn refused_statements_and_empty_blocks() {
        assert!(problems("sqlite", &[Piece::Text("  begin transaction", 0)])[0].contains("controls the transaction"));
        assert!(problems("sqlite", &[Piece::Text("-- note\nATTACH 'x' AS y", 0)])[0].contains("another database file"));
        assert!(problems("postgres", &[Piece::Text("SET SESSION AUTHORIZATION x", 0)])[0].contains("session"));
        assert_eq!(problems("sqlite", &[Piece::Text("  -- nothing\n", 0)]), ["this `sql` block holds no statement"]);
        assert_eq!(problems("sqlite", &[]), ["this `sql` block holds no statement"]);
    }

    #[test]
    fn offsets_point_at_the_problem() {
        let found = check(find("sqlite").unwrap(), &[Piece::Text("SELECT ", 100), Piece::Value, Piece::Text(" WHERE a = ?", 120)]);
        assert_eq!((found[0].start, found[0].end), (131, 132));
    }

    fn predicate_problems(engine: &str, pieces: &[Piece]) -> Vec<String> {
        predicate(find(engine).unwrap(), pieces).into_iter().map(|p| p.message).collect()
    }

    #[test]
    fn a_predicate_keeps_its_parentheses_and_holds_no_semicolon() {
        let ok = [Piece::Text("(genre = ", 0), Piece::Value, Piece::Text(" OR year > 1) AND f(x) = ')' -- (\n", 9)];
        assert!(predicate_problems("sqlite", &ok).is_empty());
        assert!(predicate_problems("postgres", &ok).is_empty());
        // A parenthesis that closes one the body didn't open would end the
        // splice's own parentheses early.
        let found = predicate_problems("sqlite", &[Piece::Text("a = 1) OR (b = 2", 0)]);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("didn't open"), "{found:?}");
        assert!(found[1].contains("never closed"), "{found:?}");
        let found = predicate_problems("sqlite", &[Piece::Text("a = 1; DELETE FROM t", 0)]);
        assert!(found.iter().any(|m| m.contains("no `;`")), "{found:?}");
        // A block alone allows a trailing `;`.
        assert!(problems("sqlite", &[Piece::Text("SELECT 1;", 0)]).is_empty());
        // Native parameters are still refused.
        assert_eq!(predicate_problems("sqlite", &[Piece::Text("a = ?", 0)]).len(), 1);
    }
}
