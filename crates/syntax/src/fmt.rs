//! The formatter.
//!
//! Indentation, conservative token-gap spacing and bounded list wrapping.
//! Spacing is accepted only when re-lexing preserves every token spelling.

use crate::lexer::{lex, Sym, Tok};

fn indent(src: &str) -> String {
    let (toks, _) = lex(src, 0);

    // For every line: its indent level, and whether it sits inside a raw
    // string. The level counts the lines that opened brackets still open
    // here, so `print(match x {` indents its body once, not twice. A line
    // that starts with closers is level with the line that opened them. A
    // line continuing the one above (starting with `.` or `|`, or after a
    // line ending in `=`) goes one deeper.
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let n = line_starts.len();
    let mut level = vec![0i32; n];
    let mut in_string = vec![false; n];

    let line_of = |pos: usize| match line_starts.binary_search(&pos) {
        Ok(i) => i,
        Err(i) => i - 1,
    };
    // Number of distinct lines among the open brackets (pushed in line order).
    let open_lines = |stack: &[usize]| stack.iter().enumerate().filter(|(i, l)| *i == 0 || stack[i - 1] != **l).count() as i32;

    let mut stack: Vec<usize> = Vec::new(); // line of each open bracket
    let mut prev_last: Option<Tok> = None; // last token of the previous code line
    let mut ti = 0;
    for line in 0..n {
        let start = line_starts[line];
        let end = line_starts.get(line + 1).copied().unwrap_or(src.len());
        let mut first: Option<Tok> = None;
        let mut last: Option<Tok> = None;
        let mut leading_closers = 0;
        let mut only_closers = true;
        let at_start = stack.clone();
        while ti < toks.len() && (toks[ti].span.start as usize) < end {
            let t = &toks[ti];
            let ts = t.span.start as usize;
            if ts >= start && t.tok != Tok::Newline && t.tok != Tok::Eof {
                if first.is_none() {
                    first = Some(t.tok.clone());
                }
                last = Some(t.tok.clone());
                if only_closers && matches!(t.tok, Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace)) {
                    leading_closers += 1;
                } else {
                    only_closers = false;
                }
            }
            // A `sql { … }` block's lines are SQL text, kept as written.
            if let Tok::Str(_) | Tok::Sql(..) = t.tok {
                let last = line_of((t.span.end as usize).saturating_sub(1));
                let first = line_of(ts) + 1;
                for flag in in_string.iter_mut().take(last.min(n - 1) + 1).skip(first) {
                    *flag = true;
                }
            }
            match t.tok {
                Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => stack.push(line_of(ts)),
                Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => {
                    stack.pop();
                }
                _ => {}
            }
            ti += 1;
        }
        let Some(first) = first else {
            level[line] = open_lines(&at_start); // a comment-only line
            continue;
        };
        let still_open = &at_start[..at_start.len().saturating_sub(leading_closers)];
        // At the top level, a line starting with one of a type's clause
        // words continues its declaration.
        let clause = still_open.is_empty() && matches!(&first, Tok::Ident(w) if ["json", "sealed", "opaque", "literal", "without", "layout", "table"].contains(&w.as_str()));
        let continues = matches!(first, Tok::Sym(Sym::Dot | Sym::Bar)) || prev_last == Some(Tok::Sym(Sym::Eq)) || clause;
        level[line] = open_lines(still_open) + continues as i32;
        prev_last = last;
    }

    let mut out = String::with_capacity(src.len());
    let mut blank_run = 0;
    for line in 0..n {
        let start = line_starts[line];
        let end = line_starts.get(line + 1).map(|e| e - 1).unwrap_or(src.len());
        let raw = src[start..end].trim_end_matches('\r');
        if in_string[line] {
            out.push_str(raw);
            out.push('\n');
            blank_run = 0;
            continue;
        }
        let text = raw.trim();
        if text.is_empty() {
            blank_run += 1;
            if blank_run == 1 && !out.is_empty() {
                out.push('\n');
            }
            continue;
        }
        blank_run = 0;
        let level = level[line];
        for _ in 0..level.max(0) {
            out.push_str("    ");
        }
        out.push_str(text);
        out.push('\n');
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    if out.is_empty() {
        return out;
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}


 // Wrap only single-line square-bracket groups with multiple elements.
 // When nested lists are both too long, the outermost wraps and the inner
 // ones stay on their lines; comments and raw strings are never rewritten.
 // Brackets attached to a name, as type arguments (`Route[Db, E]`) and
 // type parameters (`fn f[T, U]`) are, never wrap.
fn wrap_lists(src: &str) -> String {
    let (tokens, errors) = lex(src, 0);
    if !errors.is_empty() { return src.to_owned(); }
    let mut stack: Vec<(Sym, usize, Vec<usize>)> = Vec::new();
    // Each list to wrap, as (start, the gaps that become newlines). A list
    // closes after the lists inside it, so one that qualifies replaces
    // those already chosen within it.
    let mut chosen: Vec<(usize, Vec<(usize, usize)>)> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token.tok {
            Tok::Sym(sym @ (Sym::LParen | Sym::LBracket | Sym::LBrace)) => {
                let attached = sym == Sym::LBracket && i > 0
                    && matches!(tokens[i - 1].tok, Tok::Ident(_)) && tokens[i - 1].span.end == token.span.start;
                stack.push((if attached { Sym::LParen } else { sym }, i, Vec::new()));
            }
            Tok::Sym(Sym::Comma) => {
                if let Some((Sym::LBracket, _, commas)) = stack.last_mut() {
                    commas.push(i);
                }
            }
            Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => {
                let Some((kind, first, commas)) = stack.pop() else { continue };
                if kind != Sym::LBracket || token.tok != Tok::Sym(Sym::RBracket) || commas.is_empty() { continue; }
                let start = tokens[first].span.start as usize;
                let end = token.span.end as usize;
                if src[start..end].contains(['\n', '#']) { continue; }
                let line_start = src[..start].rfind('\n').map_or(0, |p| p + 1);
                let line_end = src[end..].find('\n').map_or(src.len(), |p| end + p);
                if src[line_start..line_end].chars().count() <= 100 { continue; }
                let mut edits = Vec::new();
                let mut gaps = vec![first];
                gaps.extend(commas);
                for j in gaps {
                    let a = tokens[j].span.end as usize;
                    let b = tokens[j+1].span.start as usize;
                    if src[a..b].bytes().all(|c| matches!(c, b' ' | b'\t')) {
                        edits.push((a,b));
                    }
                }
                let a = tokens[i-1].span.end as usize;
                let b = token.span.start as usize;
                if src[a..b].bytes().all(|c| matches!(c, b' ' | b'\t')) {
                    edits.push((a,b));
                }
                chosen.retain(|(s, _)| *s < start);
                chosen.push((start, edits));
            }
            _ => {}
        }
    }
    let mut edits: Vec<(usize, usize)> = chosen.into_iter().flat_map(|(_, e)| e).collect();
    edits.sort_unstable();
    edits.dedup();
    let mut out = String::with_capacity(src.len());
    let mut cursor = 0;
    for (a,b) in edits {
        if a < cursor { continue; }
        out.push_str(&src[cursor..a]);
        out.push('\n');
        cursor = b;
    }
    out.push_str(&src[cursor..]);
    out
}

pub fn format(src: &str) -> String {
    let (tokens, errors) = lex(src, 0);
    if !errors.is_empty() {
        return src.to_owned();
    }
    let mut out = String::with_capacity(src.len());
    let mut cursor = 0;
    for pair in tokens.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let start = a.span.end as usize;
        let end = b.span.start as usize;
        if start > end || start < cursor || end > src.len() {
            continue;
        }
        let gap = &src[start..end];
        if !gap.bytes().all(|c| matches!(c, b' ' | b'\t')) {
            continue;
        }
        if matches!(a.tok, Tok::Newline | Tok::Eof) || matches!(b.tok, Tok::Newline | Tok::Eof) {
            continue;
        }
        let space = if matches!(b.tok, Tok::Sym(Sym::Comma | Sym::Colon | Sym::RParen | Sym::RBracket | Sym::Dot))
            || matches!(a.tok, Tok::Sym(Sym::LParen | Sym::LBracket | Sym::Dot)) {
            Some("")
        } else if matches!(a.tok, Tok::Sym(Sym::Comma | Sym::Colon))
            || matches!(a.tok, Tok::Sym(Sym::Eq | Sym::EqEq | Sym::NotEq | Sym::Arrow | Sym::FatArrow | Sym::PlusEq | Sym::MinusEq))
            || matches!(b.tok, Tok::Sym(Sym::Eq | Sym::EqEq | Sym::NotEq | Sym::Arrow | Sym::FatArrow | Sym::PlusEq | Sym::MinusEq)) {
            Some(" ")
        } else {
            None
        };
        if let Some(space) = space {
            out.push_str(&src[cursor..start]);
            out.push_str(space);
            cursor = end;
        }
    }
    out.push_str(&src[cursor..]);
    let candidate = indent(&wrap_lists(&indent(&out)));
    let (after, errors) = lex(&candidate, 0);
    let spellings = |source: &str, ts: &[crate::lexer::Token]| {
        ts.iter().map(|t| {
            if matches!(t.tok, Tok::Newline | Tok::Eof) {
                format!("{:?}", t.tok)
            } else {
                source[t.span.start as usize..t.span.end as usize].to_owned()
            }
        }).collect::<Vec<_>>()
    };
    if errors.is_empty() && spellings(src, &tokens) == spellings(&candidate, &after) {
        candidate
    } else {
        src.to_owned()
    }
}

#[cfg(test)]
mod spacing_tests {
    use super::*;

    #[test]
    fn normalizes_safe_gaps_and_preserves_literals() {
        let source = "type Expense(category:str,amount:int)\nfn main() {\nx=Expense(\"a,b\",25) # keep\nprint(x.amount)\n}\n";
        let expected = "type Expense(category: str, amount: int)\nfn main() {\n    x = Expense(\"a,b\", 25) # keep\n    print(x.amount)\n}\n";
        assert_eq!(format(source), expected);
        assert_eq!(format(expected), expected);
    }

    #[test]
    fn wraps_long_flat_lists() {
        let source = format!("fn main() {{\n    xs = [\"{}\", \"{}\"]\n}}\n", "a".repeat(50), "b".repeat(50));
        let formatted = format(&source);
        assert!(formatted.contains("xs = [\n        \""));
        assert!(formatted.contains("\n    ]"));
        assert_eq!(format(&formatted), formatted);
    }

    #[test]
    fn wraps_the_outermost_of_nested_long_lists() {
        let source = format!("fn main() {{\n    notes = [Note(tags: [a, b, c]), Note(title: \"{}\", tags: [])]\n}}\n", "t".repeat(60));
        let expected = format!("fn main() {{\n    notes = [\n        Note(tags: [a, b, c]),\n        Note(title: \"{}\", tags: [])\n    ]\n}}\n", "t".repeat(60));
        assert_eq!(format(&source), expected);
        assert_eq!(format(&expected), expected);
    }

    #[test]
    fn keeps_type_arguments_together() {
        let source = format!("fn ask(routes: [Route[Db, Missing | Unauthorized]], {}: str, q: str = \"\") {{\n}}\n", "p".repeat(60));
        assert_eq!(format(&source), source);
    }

    #[test]
    fn indents_a_json_clause_on_its_own_line() {
        let source = "type U(id: int, email: str)\njson(visible: [email: owner])\nfn main() {\njson(1)\n}\n";
        let expected = "type U(id: int, email: str)\n    json(visible: [email: owner])\nfn main() {\n    json(1)\n}\n";
        assert_eq!(format(source), expected);
    }

    #[test]
    fn indents_sealed_and_opaque_on_their_own_line() {
        let source = "type Key(bytes: [byte])\nsealed opaque json(case: camel)\nfn main() {\nsealed = 1\n}\n";
        let expected = "type Key(bytes: [byte])\n    sealed opaque json(case: camel)\nfn main() {\n    sealed = 1\n}\n";
        assert_eq!(format(source), expected);
    }

    #[test]
    fn keeps_sql_block_text_and_formats_around_it() {
        let source = "fn q(id:int)->Sql=sql {\n      SELECT  a,b   -- keep   this\n   FROM t WHERE id=$id\n}\nfn main() {\n  _x = q(1)\n}\n";
        let expected = "fn q(id: int) -> Sql = sql {\n      SELECT  a,b   -- keep   this\n   FROM t WHERE id=$id\n}\nfn main() {\n    _x = q(1)\n}\n";
        assert_eq!(format(source), expected);
        assert_eq!(format(expected), expected);
    }

    #[test]
    fn keeps_a_transaction_limits_number_and_unit_together() {
        let source = "fn f(db: Db) {\ntransaction db as tx lock_timeout 2s statement_timeout   500ms {\n}\n}\n";
        let expected = "fn f(db: Db) {\n    transaction db as tx lock_timeout 2s statement_timeout   500ms {\n    }\n}\n";
        assert_eq!(format(source), expected);
        assert_eq!(format(expected), expected);
    }

    #[test]
    fn leaves_lexically_invalid_source_untouched() {
        let source = "fn main() { x = 1 && 2 }";
        assert_eq!(format(source), source);
    }
}
