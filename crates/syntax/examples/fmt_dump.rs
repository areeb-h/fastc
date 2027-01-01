//! Self-hosting reference dump for the formatter (ADR 0091, SH3b): for
//! each file named, the Rust formatter's output on the file and on four
//! variants of it, in the form `compiler/drivers/fmt_dump.fc` prints for the port
//! written in Fastc. `scripts/self-host-fmt.sh` compares the two. Not a
//! public command.
//!
//! Per file: `== PATH`, then for each variant `-- NAME` and the formatted
//! text, then `--`. The variants, which both dumps build the same way:
//! `as-is` (the file), `again` (the file formatted twice), `flat` (every
//! line's leading spaces and tabs removed), `tight` (`, `, ` = ` and `: `
//! written without their spaces) and `loose` (every line's indentation
//! doubled, two spaces after it, CRLF line endings).

use fastc_syntax::fmt::format;

fn indentation(line: &str) -> usize {
    line.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count()
}

fn flat(src: &str) -> String {
    src.split('\n').map(|l| &l[indentation(l)..]).collect::<Vec<_>>().join("\n")
}

fn tight(src: &str) -> String {
    src.replace(", ", ",").replace(" = ", "=").replace(": ", ":")
}

fn loose(src: &str) -> String {
    src.split('\n')
        .map(|l| {
            let k = indentation(l);
            format!("{}{}{}  ", &l[..k], &l[..k], &l[k..])
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

fn main() {
    let mut out = String::new();
    for path in std::env::args().skip(1) {
        let src = std::fs::read_to_string(&path).expect("readable UTF-8 source");
        out.push_str(&format!("== {path}\n"));
        let once = format(&src);
        let variants = [
            ("as-is", once.clone()),
            ("again", format(&once)),
            ("flat", format(&flat(&src))),
            ("tight", format(&tight(&src))),
            ("loose", format(&loose(&src))),
        ];
        for (name, text) in variants {
            out.push_str(&format!("-- {name}\n{text}\n"));
        }
        out.push_str("--\n");
    }
    print!("{out}");
}
