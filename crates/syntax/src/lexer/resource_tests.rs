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
