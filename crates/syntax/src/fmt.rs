//! The formatter.
//!
//! Token-preserving by construction: it only changes whitespace at the start
//! and end of lines and collapses runs of blank lines. It never joins or
//! splits lines and has no options. It works on files
//! that don't parse. Property: `lex(format(s)) == lex(s)` (see tests).

use crate::lexer::{lex, Sym, Tok};

pub fn format(src: &str) -> String {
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
            if let Tok::Str(_) = t.tok {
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
        let continues = matches!(first, Tok::Sym(Sym::Dot | Sym::Bar)) || prev_last == Some(Tok::Sym(Sym::Eq));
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
