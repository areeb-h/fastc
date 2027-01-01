//! Self-hosting reference dump (ADR 0071, SH1): reads UTF-8 source on stdin
//! and prints the Rust lexer's tokens and diagnostics in the canonical text
//! form `compiler/drivers/lex_dump.fc` prints for the lexer written in Fastc.
//! `scripts/self-host-lexer.sh` compares the two. Not a public command.
//!
//! One line per token: `start end Kind payload`. A float's payload is its
//! source text without `_` (both lexers convert that same text). A string
//! is followed by one indented line per piece, `L text` or `H offset text`.
//! A `sql` block is `Sql NAME` (`-` for none), then one indented line per
//! piece: `T offset text`, `P offset a.b`, `H offset text` or `S offset
//! text` (`@{…}`).
//! Each diagnostic is `D start end message`, then `  help text` if any.
//! With `--bench N` it only lexes, N times, and prints the token count.
//! Text escapes `\`, newline, tab, carriage return and NUL as `\\ \n \t \r \0`.

use fastc_syntax::lexer::{lex, SqlPiece, StrPiece, Tok};
use std::io::Read;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            c => out.push(c),
        }
    }
    out
}

fn main() {
    let mut src = String::new();
    std::io::stdin().read_to_string(&mut src).expect("source must be UTF-8");
    // `--bench N`: lex N times and print the token count, for timing the
    // lexer alone (scripts/self-host-lexer.sh --timing).
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, n] = args.as_slice() {
        if flag == "--bench" {
            let n: usize = n.parse().expect("--bench takes a count");
            let total: usize = (0..n).map(|_| lex(std::hint::black_box(&src), 0).0.len()).sum();
            println!("{total}");
            return;
        }
    }
    let (toks, diags) = lex(&src, 0);
    let mut out = String::new();
    for t in &toks {
        let (s, e) = (t.span.start, t.span.end);
        let line = match &t.tok {
            Tok::Int(v) => format!("Int {v}"),
            Tok::Byte(v) => format!("Byte {v}"),
            Tok::Float(..) => format!("Float {}", src[s as usize..e as usize].replace('_', "")),
            Tok::Str(pieces) => {
                let mut l = String::from("Str");
                for p in pieces {
                    match p {
                        StrPiece::Lit(text) => l.push_str(&format!("\n  L {}", esc(text))),
                        StrPiece::Hole { src, offset } => l.push_str(&format!("\n  H {offset} {}", esc(src))),
                    }
                }
                l
            }
            Tok::Sql(name, pieces) => {
                let mut l = format!("Sql {}", name.as_deref().unwrap_or("-"));
                for p in pieces {
                    match p {
                        SqlPiece::Text { text, offset } => l.push_str(&format!("\n  T {offset} {}", esc(text))),
                        SqlPiece::Path { names, offset } => l.push_str(&format!("\n  P {offset} {}", names.join("."))),
                        SqlPiece::Hole { src, offset } => l.push_str(&format!("\n  H {offset} {}", esc(src))),
                        SqlPiece::Splice { src, offset } => l.push_str(&format!("\n  S {offset} {}", esc(src))),
                    }
                }
                l
            }
            Tok::Ident(name) => format!("Ident {name}"),
            Tok::Kw(k) => format!("Kw {}", format!("{k:?}").to_lowercase()),
            Tok::Sym(sym) => format!("Sym {sym:?}"),
            Tok::Newline => "Newline".to_string(),
            Tok::Eof => "Eof".to_string(),
        };
        out.push_str(&format!("{s} {e} {line}\n"));
    }
    for d in &diags {
        out.push_str(&format!("D {} {} {}\n", d.span.start, d.span.end, esc(&d.message)));
        if let Some(h) = &d.help {
            out.push_str(&format!("  help {}\n", esc(h)));
        }
    }
    print!("{out}");
}
