//! Self-hosting reference dump for diagnostics rendering (ADR 0091, SH3a):
//! for each file named, the Rust `SourceFile` renders diagnostics placed
//! on every token and on edge spans, in the form `compiler/drivers/diag_dump.fc`
//! prints for the port written in Fastc. `scripts/self-host-diag.sh`
//! compares the two. Not a public command.
//!
//! Per file: `== PATH`, then for each diagnostic its rendering and its
//! JSON line, then `json [..]` for the first three together, then for each
//! distinct identifier (at most 200) `near NAME MATCH` (`-` for none) and
//! `dist NAME NEXT N` against the next one. Diagnostics: every token's
//! span, each fifth token also shifted by one (into a UTF-8 sequence when
//! there is one) and reversed, then the edge spans (empty file start,
//! the whole file, end of file, past it, and u32::MAX). Messages and
//! helps cycle through `MESSAGES` and `HELPS`, which both dumps share.

use fastc_syntax::diag::{edit_distance, near_match, Diagnostic, SourceFile, Span};
use fastc_syntax::lexer::{lex, Tok};

const MESSAGES: [&str; 4] = [
    "expected `)` to close the call",
    "a \"quoted\" \\ name\twith a tab\nand a new line",
    "control \0 and \u{1f} and é 🙂",
    "",
];
const HELPS: [&str; 3] = ["write `f(x)`", "", "keys in quotes: \"a\\b\""];

fn spans(src: &str) -> Vec<(u32, u32)> {
    let (toks, _) = lex(src, 0);
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        let (s, e) = (t.span.start, t.span.end);
        out.push((s, e));
        if i % 5 == 0 {
            out.push((s + 1, e + 1));
            out.push((e, s));
        }
    }
    let n = src.len() as u32;
    out.extend([(0, 0), (0, n), (n, n), (n + 3, n + 9), (u32::MAX, u32::MAX)]);
    out
}

fn main() {
    let mut out = String::new();
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("sources must be UTF-8");
        out.push_str(&format!("== {path}\n"));
        let sf = SourceFile::new(path.clone(), src.clone());
        let mut diags = Vec::new();
        for (i, (s, e)) in spans(&src).into_iter().enumerate() {
            let d = Diagnostic::new(Span { start: s, end: e }, MESSAGES[i % 4]).help(HELPS[i % 3]);
            out.push_str(&sf.render(&d));
            out.push_str(&sf.diagnostic_json(&d));
            out.push('\n');
            diags.push(d);
        }
        out.push_str(&format!("json {}\n", sf.to_json(&diags[..3.min(diags.len())])));
        let mut names: Vec<String> = Vec::new();
        for t in lex(&src, 0).0 {
            if let Tok::Ident(n) = t.tok {
                if !names.contains(&n) && names.len() < 200 {
                    names.push(n);
                }
            }
        }
        for (i, n) in names.iter().enumerate() {
            let m = near_match(n, names.iter().map(String::as_str)).unwrap_or("-");
            let next = &names[(i + 1) % names.len()];
            out.push_str(&format!("near {n} {m}\ndist {n} {next} {}\n", edit_distance(n, next)));
        }
    }
    print!("{out}");
}
