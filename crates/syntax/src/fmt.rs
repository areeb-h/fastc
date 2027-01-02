//! The formatter.
//!
//! Indentation, conservative token-gap spacing and bounded list wrapping.
//! Spacing is accepted only when re-lexing preserves every token spelling.

use crate::lexer::{lex, Kw, Sym, Tok, Token};
use std::collections::HashMap;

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
        // Level with the line that opened the last bracket it closes: not
        // counting brackets opened on that line and still open, as the
        // call's `(` in `f(x catch e {` … `}, 5)`.
        let mut kept = still_open.len();
        if leading_closers > 0 && kept < at_start.len() {
            let opened = at_start[kept];
            while kept > 0 && at_start[kept - 1] == opened {
                kept -= 1;
            }
        }
        // At the top level, a line starting with one of a type's clause
        // words continues its declaration.
        let clause = still_open.is_empty() && matches!(&first, Tok::Ident(w) if ["json", "sealed", "opaque", "literal", "without", "layout", "table"].contains(&w.as_str()));
        let continues = matches!(first, Tok::Sym(Sym::Dot | Sym::Bar)) || prev_last == Some(Tok::Sym(Sym::Eq)) || clause;
        level[line] = open_lines(&at_start[..kept]) + continues as i32;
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

/// The longest line the formatter leaves alone, in characters.
const WIDTH: usize = 100;

/// A place to break a line: its line, rank, depth, first token, and the
/// gaps that become line ends.
type Place = (usize, u8, usize, usize, Vec<(usize, usize)>);

/// An open bracket: its kind when it may wrap, its token, its commas, and
/// the method chain whose call it opens.
type Open = (Option<Sym>, usize, Vec<usize>, Option<usize>);

/// The tokens a group breaks after, given its bracket `open`, its
/// `commas` and its closing bracket `close`: the bracket, each element and
/// the last one. An element goes on the line of the one before, indented
/// by `margin`, when both are plain and it fits in `WIDTH`. A plain
/// element has no brackets and no name (`limit: 5`, a typed parameter), so
/// a list of calls and a record's fields stay one a line.
fn breaks(src: &str, tokens: &[Token], open: usize, commas: &[usize], close: usize, margin: usize) -> Vec<usize> {
    let mut at = vec![open];
    let mut from = open + 1;
    let (mut used, mut shares) = (0, false);
    for last in commas.iter().copied().chain(std::iter::once(close - 1)) {
        if from > last {
            continue; // after a trailing comma
        }
        let element = &tokens[from..=last];
        let named = element.iter().any(|t| t.tok == Tok::Sym(Sym::Colon));
        let plain = !named && !element.iter().any(|t| matches!(t.tok, Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace)));
        let width = src[tokens[from].span.start as usize..tokens[last].span.end as usize].chars().count();
        if from > open + 1 {
            if plain && shares && used + 1 + width <= WIDTH {
                used += 1 + width;
                from = last + 1;
                continue;
            }
            at.push(from - 1);
        }
        (used, shares) = (margin + width, plain);
        from = last + 1;
    }
    at.push(close - 1);
    at
}

/// Breaks over-long lines (docs/next-batches.md B3.4), one place a line
/// a pass; `format` repeats passes until nothing changes. On a line whose
/// code (up to its last token, so not a comment after it) is past `WIDTH`
/// characters, the first of these that it has:
///
/// 1. A sum type's declaration: each case after the first goes on a line
///    of its own, starting with `|` (the lexer reads such a line as the
///    one before continuing).
/// 2. A chain of two or more method calls at the line's own bracket
///    depth: each call after the first goes on a line of its own,
///    starting with `.`, which the lexer reads the same way.
/// 3. The leftmost outermost group in `(…)` or `[…]` with a comma: each
///    element goes on a line of its own (call arguments, parameters,
///    record fields, tuples, lists), but plain ones next to each other
///    share a line while they fit: see `breaks`. Inside them the lexer
///    reads no line ends.
/// 4. A chain of method calls deeper in the line, the leftmost shallowest.
///
/// Never wrapped: brackets attached to a name (type arguments
/// `Route[Db, E]`, type parameters `fn f[T, U]`, indexes), braces (a map
/// or a block: a line end there ends a statement), a group directly
/// before `=>` (a lambda's parameters, a `match` arm's pattern), a group
/// holding a comment or a line end, a group whose closer is followed by
/// more than the closers of brackets opened before it on its line
/// (`print(handle(a, b).status)`, `(is_digit(at(s, p)) or …)`), and a
/// line with none of these:
/// nothing is broken after `=` or before an operator, so a long
/// condition or guard stays on one line.
fn wrap(src: &str) -> String {
    let (tokens, errors) = lex(src, 0);
    if !errors.is_empty() {
        return src.to_owned();
    }
    let line_starts: Vec<usize> = std::iter::once(0).chain(src.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let line_of = |pos: usize| match line_starts.binary_search(&pos) {
        Ok(i) => i,
        Err(i) => i - 1,
    };
    let line_end = |line: usize| line_starts.get(line + 1).map_or(src.len(), |e| e - 1);
    // Where each line's code ends: its last token's end, so a comment
    // after the code doesn't count towards the width.
    let mut code_end = vec![0usize; line_starts.len()];
    for t in tokens.iter().filter(|t| !matches!(t.tok, Tok::Newline | Tok::Eof)) {
        let line = line_of(t.span.start as usize);
        code_end[line] = code_end[line].max((t.span.end as usize).min(line_end(line)));
    }
    let too_long: Vec<bool> = line_starts.iter().zip(&code_end)
        .map(|(&start, &end)| end > start && src[start..end].chars().count() > WIDTH).collect();
    let long = |line: usize| too_long[line];
    let hashes: Vec<usize> = src.match_indices('#').map(|(i, _)| i).collect();
    let blank = |a: usize, b: usize| src[a..b].bytes().all(|c| matches!(c, b' ' | b'\t'));
    // The gap after token `j`, if it may become a line end.
    let gap = |j: usize| {
        let (a, b) = (tokens[j].span.end as usize, tokens[j + 1].span.start as usize);
        blank(a, b).then_some((a, b))
    };
    let line_of_token = |j: usize| line_of(tokens[j].span.start as usize);
    // Each opening bracket's closing one.
    let mut partner: HashMap<usize, usize> = HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.tok {
            Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => open.push(i),
            Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => {
                if let Some(o) = open.pop() {
                    partner.insert(o, i);
                }
            }
            _ => {}
        }
    }
    // Places to break, as (line, rank, depth, first token, gaps): a line
    // takes the one of lowest rank, then depth, then first token.
    let mut places: Vec<Place> = Vec::new();
    // The open brackets: whether each wraps (its kind), its token, its
    // commas, and the method call it opens, by its chain's first `.`.
    let mut stack: Vec<Open> = Vec::new();
    // For each open bracket, whether the ones opened before it on its line
    // close straight after it, one after the other.
    let mut level: Vec<bool> = Vec::new();
    // The groups in `places`, by their bracket: its commas and its closer.
    // Where one breaks is worked out once it is known to.
    let mut groups: HashMap<usize, (Vec<usize>, usize)> = HashMap::new();
    // Method chains, by their first `.`: depth and every `.`. A closing
    // parenthesis ending a call of a chain names it, so a `.` right after
    // it (or after `?`s) continues the chain.
    let mut chains: Vec<(usize, usize, Vec<usize>)> = Vec::new();
    let mut chain_of: HashMap<usize, usize> = HashMap::new(); // a `.` → its chain's index
    let mut closes: HashMap<usize, usize> = HashMap::new(); // a `)` → its chain's index
    // Each line's bracket depth where it starts.
    let mut bases: HashMap<usize, usize> = HashMap::new();
    // Sum types: whether the line belongs to a `type` declaration, whether
    // its `=` was seen, and the `|`s at depth 0 on the line.
    let (mut in_sum, mut equals) = (false, false);
    let mut bars: Vec<usize> = Vec::new();
    let mut line = usize::MAX;
    let mut line_first = 0;
    let end_line = |line: usize, bars: &mut Vec<usize>, places: &mut Vec<Place>| {
        if line != usize::MAX && !bars.is_empty() && long(line) {
            places.push((line, 0, 0, bars[0], bars.iter().filter_map(|&j| gap(j - 1)).collect()));
        }
        bars.clear();
    };
    for (i, token) in tokens.iter().enumerate() {
        if matches!(token.tok, Tok::Newline | Tok::Eof) {
            continue;
        }
        let here = line_of_token(i);
        if here != line {
            end_line(line, &mut bars, &mut places);
            (line, line_first) = (here, i);
            bases.insert(here, stack.len());
            if stack.is_empty() {
                let export_type = matches!(&token.tok, Tok::Ident(w) if w == "export") && tokens.get(i + 1).is_some_and(|t| t.tok == Tok::Kw(Kw::Type));
                match token.tok {
                    Tok::Kw(Kw::Type) => (in_sum, equals) = (true, false),
                    Tok::Sym(Sym::Bar) => {}
                    _ if export_type => (in_sum, equals) = (true, false),
                    _ => in_sum = false,
                }
            }
        }
        match token.tok {
            Tok::Sym(Sym::Eq) if stack.is_empty() => equals = true,
            Tok::Sym(Sym::Bar) if stack.is_empty() && in_sum && equals && i != line_first => bars.push(i),
            Tok::Sym(Sym::Dot) if i > 0 && matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::Ident(_))) && tokens.get(i + 2).is_some_and(|t| t.tok == Tok::Sym(Sym::LParen)) => {
                let mut k = i - 1;
                while k > 0 && tokens[k].tok == Tok::Sym(Sym::Question) {
                    k -= 1;
                }
                match closes.get(&k).copied().filter(|&c| line_of_token(chains[c].0) == here) {
                    Some(c) => {
                        chains[c].2.push(i);
                        chain_of.insert(i, c);
                    }
                    None => {
                        chain_of.insert(i, chains.len());
                        chains.push((i, stack.len(), vec![i]));
                    }
                }
            }
            Tok::Sym(sym @ (Sym::LParen | Sym::LBracket | Sym::LBrace)) => {
                let attached = sym == Sym::LBracket && i > 0
                    && matches!(tokens[i - 1].tok, Tok::Ident(_)) && tokens[i - 1].span.end == token.span.start;
                // A method call's parenthesis: `.name(`.
                let call = if sym == Sym::LParen && i >= 2 { chain_of.get(&(i - 2)).copied() } else { None };
                level.push(match (stack.last(), level.last()) {
                    (Some(b), Some(&sits)) if line_of_token(b.1) == here =>
                        sits && partner.get(&i).is_some_and(|&c| partner.get(&b.1) == Some(&(c + 1))),
                    _ => true,
                });
                stack.push(((sym != Sym::LBrace && !attached).then_some(sym), i, Vec::new(), call));
            }
            Tok::Sym(Sym::Comma) => {
                if let Some((Some(_), _, commas, _)) = stack.last_mut() {
                    commas.push(i);
                }
            }
            Tok::Sym(closer @ (Sym::RParen | Sym::RBracket | Sym::RBrace)) => {
                let Some((open, first, commas, call)) = stack.pop() else { continue };
                let clean = level.pop() == Some(true);
                if let Some(c) = call {
                    closes.insert(i, c);
                }
                let Some(open) = open else { continue };
                let pair = matches!((open, closer), (Sym::LParen, Sym::RParen) | (Sym::LBracket, Sym::RBracket));
                let arrow = tokens.get(i + 1).is_some_and(|t| t.tok == Tok::Sym(Sym::FatArrow));
                if !pair || commas.is_empty() || arrow {
                    continue;
                }
                let (start, end) = (tokens[first].span.start as usize, token.span.end as usize);
                // Not over a line end or a comment.
                let hash = hashes.get(hashes.partition_point(|&h| h < start)).is_some_and(|&h| h < end);
                if line_of(start) != line_of(end - 1) || hash || !long(line_of(start)) {
                    continue;
                }
                // The brackets opened before it on its line must close
                // straight after it, so the line it ends on starts with all
                // of their closers and sits level with the line it opens.
                if !clean {
                    continue;
                }
                // An outer group replaces the groups inside it, the last ones.
                while places.last().is_some_and(|p| p.1 == 2 && p.3 > first) {
                    places.pop();
                }
                places.push((line_of(start), 2, stack.len(), first, Vec::new()));
                groups.insert(first, (commas, i));
            }
            _ => {}
        }
    }
    end_line(line, &mut bars, &mut places);
    for (head, depth, dots) in chains {
        let line = line_of_token(head);
        if dots.len() < 2 || !long(line) {
            continue;
        }
        let rank = if bases.get(&line) == Some(&depth) { 1 } else { 3 };
        places.push((line, rank, depth, head, dots[1..].iter().filter_map(|&d| gap(d - 1)).collect()));
    }
    // One place a line.
    places.sort_by_key(|p| (p.0, p.1, p.2, p.3));
    places.dedup_by_key(|p| p.0);
    let mut edits: Vec<(usize, usize)> = Vec::new();
    for (line, rank, _, first, at) in places {
        edits.extend(at);
        if let Some((commas, close)) = groups.get(&first).filter(|_| rank == 2) {
            let margin = src[line_starts[line]..].bytes().take_while(|&b| b == b' ').count() + 4;
            edits.extend(breaks(src, &tokens, first, commas, *close, margin).into_iter().filter_map(gap));
        }
    }
    edits.sort_unstable();
    edits.dedup();
    let mut out = String::with_capacity(src.len() + edits.len() * 8);
    let mut cursor = 0;
    for (a, b) in edits {
        if a < cursor {
            continue;
        }
        out.push_str(&src[cursor..a]);
        out.push('\n');
        cursor = b;
    }
    out.push_str(&src[cursor..]);
    out
}

/// Wrapping passes at most: a line nests brackets this deep before its
/// innermost groups are left as they are.
const MAX_PASSES: usize = 32;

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
    // Each pass breaks one place on each over-long line; a pass that
    // changes nothing is the result, so formatting it again is too.
    let mut candidate = indent(&out);
    for _ in 0..MAX_PASSES {
        let next = indent(&wrap(&candidate));
        if next == candidate {
            break;
        }
        candidate = next;
    }
    let (after, errors) = lex(&candidate, 0);
    let spellings = |source: &str, ts: &[Token]| {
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
    fn plain_elements_share_a_line() {
        // Plain ones fill lines; one with brackets or a name has its own.
        let source = format!("fn main() {{\n    report(b, start, end, \"{}\", help, name(t, ty), at, limit: 5)\n}}\n", "m".repeat(80));
        let expected = format!("fn main() {{\n    report(\n        b, start, end,\n        \"{}\", help,\n        name(t, ty),\n        at,\n        limit: 5\n    )\n}}\n", "m".repeat(80));
        assert_eq!(format(&source), expected);
        assert_eq!(format(&expected), expected);
        // Exactly 100 characters fit; one more doesn't.
        for (n, fits) in [(86, true), (87, false)] {
            let source = format!("fn main() {{\n    f(a, \"{}\", c, dddddddddd)\n}}\n", "m".repeat(n));
            let out = format(&source);
            assert_eq!(out.contains("a, \"m"), fits, "{out}");
            assert_eq!(format(&out), out);
        }
    }

    #[test]
    fn keeps_type_arguments_together() {
        // The parameters wrap, one a line; the type arguments don't.
        let source = format!("fn ask(routes: [Route[Db, Missing | Unauthorized]], {}: str, q: str = \"\") {{\n}}\n", "p".repeat(60));
        let expected = format!("fn ask(\n    routes: [Route[Db, Missing | Unauthorized]],\n    {}: str,\n    q: str = \"\"\n) {{\n}}\n", "p".repeat(60));
        assert_eq!(format(&source), expected);
        assert_eq!(format(&expected), expected);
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
    fn a_line_closing_a_block_inside_a_call_sits_level_with_its_opener() {
        let source = "fn main() {\nz = foo(get(4) catch e {\nprint(e)\n0\n}, 5)\nx = foo(a, [\n1,\n], b)\n}\n";
        let expected = "fn main() {\n    z = foo(get(4) catch e {\n        print(e)\n        0\n    }, 5)\n    x = foo(a, [\n        1,\n    ], b)\n}\n";
        assert_eq!(format(source), expected);
        assert_eq!(format(expected), expected);
    }

    #[test]
    fn leaves_lexically_invalid_source_untouched() {
        let source = "fn main() { x = 1 && 2 }";
        assert_eq!(format(source), source);
    }
}
