//! The formatter.
//!
//! Token-preserving by construction: it only changes whitespace at the start
//! and end of lines and collapses runs of blank lines. It never joins or
//! splits lines and has no options. It works on files
//! that don't parse. Property: `lex(format(s)) == lex(s)` (see tests).

use crate::lexer::{lex, Sym, Tok};

pub fn format(src: &str) -> String {
    let (toks, _) = lex(src, 0);

    // For every line: bracket depth at its start, and whether it begins
    // with a closer, a `.` continuation, or sits inside a raw string.
    let line_starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let n = line_starts.len();
    let mut depth_at = vec![0i32; n];
    let mut first_tok: Vec<Option<Tok>> = vec![None; n];
    let mut in_string = vec![false; n];

    let line_of = |pos: usize| match line_starts.binary_search(&pos) {
        Ok(i) => i,
        Err(i) => i - 1,
    };

    let mut depth = 0i32;
    let mut ti = 0;
    for line in 0..n {
        let start = line_starts[line];
        let end = line_starts.get(line + 1).copied().unwrap_or(src.len());
        depth_at[line] = depth;
        while ti < toks.len() && (toks[ti].span.start as usize) < end {
            let t = &toks[ti];
            let ts = t.span.start as usize;
            if ts >= start && first_tok[line].is_none() && t.tok != Tok::Newline && t.tok != Tok::Eof {
                first_tok[line] = Some(t.tok.clone());
            }
            if let Tok::Str(_) = t.tok {
                let last = line_of((t.span.end as usize).saturating_sub(1));
                let first = line_of(ts) + 1;
                for flag in in_string.iter_mut().take(last.min(n - 1) + 1).skip(first) {
                    *flag = true;
                }
            }
            match t.tok {
                Tok::Sym(Sym::LParen | Sym::LBracket | Sym::LBrace) => depth += 1,
                Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace) => depth = (depth - 1).max(0),
                _ => {}
            }
            ti += 1;
        }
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
        let mut level = depth_at[line];
        match &first_tok[line] {
            Some(Tok::Sym(Sym::RParen | Sym::RBracket | Sym::RBrace)) => level -= 1,
            Some(Tok::Sym(Sym::Dot)) => level += 1,
            _ => {}
        }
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
