//! fastc syntax: diagnostics, lexer, parser and formatter.

pub mod ast;
pub mod defaults;
pub mod diag;
pub mod fmt;
pub mod lexer;
pub mod module_decl;
pub mod module_graph;
pub mod module_loader;
pub mod module_path;
pub mod module_symbols;
pub mod packages;
pub mod parser;
pub mod std_library;
pub mod testing;
pub mod ui;
#[cfg(test)]
mod ui_surface;

pub use diag::{Diagnostic, SourceFile, Span};
pub use parser::parse;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::{lex, SqlPiece, StrPiece, Tok};

    /// Tokens without positions: interpolation holes and a `sql` block's
    /// pieces record where they start, which moves when indentation
    /// changes or a long line is wrapped above them.
    fn toks(src: &str) -> Vec<Tok> {
        lex(src, 0)
            .0
            .into_iter()
            .map(|t| match t.tok {
                Tok::Str(pieces) => Tok::Str(
                    pieces
                        .into_iter()
                        .map(|p| match p {
                            StrPiece::Hole { src, .. } => StrPiece::Hole { src, offset: 0 },
                            lit => lit,
                        })
                        .collect(),
                ),
                Tok::Sql(name, pieces) => Tok::Sql(name, pieces.into_iter().map(|p| match p {
                    SqlPiece::Text { text, .. } => SqlPiece::Text { text, offset: 0 },
                    SqlPiece::Path { names, .. } => SqlPiece::Path { names, offset: 0 },
                    SqlPiece::Hole { src, .. } => SqlPiece::Hole { src, offset: 0 },
                    SqlPiece::Splice { src, .. } => SqlPiece::Splice { src, offset: 0 },
                }).collect()),
                other => other,
            })
            .collect()
    }

    #[test]
    fn newlines_inside_parens_are_ignored() {
        assert_eq!(toks("f(1,\n2)\n").iter().filter(|t| **t == Tok::Newline).count(), 1);
    }

    #[test]
    fn dot_continuation_joins_lines() {
        assert_eq!(toks("xs\n  .count()\n").iter().filter(|t| **t == Tok::Newline).count(), 1);
    }

    #[test]
    fn other_language_operators_are_refused_with_fix() {
        let (_, diags) = lex("a && b", 0);
        assert_eq!(diags[0].help.as_deref(), Some("use `and`"));
    }

    #[test]
    fn interpolation_holes_and_specs() {
        let (prog, diags) = parse("fn main() {\n    print(\"{x:>6} {{ok}}\")\n}\n");
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(prog.fns.len(), 1);
    }

    #[test]
    fn concise_control_flow_parses() {
        for src in [
            "fn main() {\nif true then print(1)\nprint(2)\n}\n",
            "fn main() {\nif true then print(1)\nelse print(2)\n}\n",
            "fn main() {\nif true then print(1)\nelse {\nprint(2)\nprint(3)\n}\n}\n",
            "fn main() {\nif true {\nprint(1)\nprint(2)\n}\nelse print(3)\n}\n",
            "fn main() {\nfor x in [1, 2] do\nprint(x)\nwhile false do break\n}\n",
            "fn main() {\nx: int? = 1\nif let y = x then print(y)\nelse print(0)\n}\n",
            "fn main() {\nif true then if false then print(1) else print(2)\nprint(3)\n}\n",
            "fn f(x: bool) -> int {\nif x then 1 else 2\n}\n",
        ] {
            let (_, diags) = parse(src);
            assert!(diags.is_empty(), "{src}: {diags:?}");
            let formatted = fmt::format(src);
            assert_eq!(toks(src), toks(&formatted));
            assert_eq!(fmt::format(&formatted), formatted);
        }
    }

    #[test]
    fn chained_comparison_is_an_error() {
        let (_, diags) = parse("fn main() {\n    x = 1 < 2 < 3\n}\n");
        assert!(diags.iter().any(|d| d.message.contains("chained")), "{diags:?}");
    }

    #[test]
    fn fmt_reindents_and_is_idempotent() {
        let src = "fn main() {\nx = 1\n   if x > 0 {\nprint(x)\n}\n\n\n\n}\n";
        let once = fmt::format(src);
        assert_eq!(once, "fn main() {\n    x = 1\n    if x > 0 {\n        print(x)\n    }\n\n}\n");
        assert_eq!(fmt::format(&once), once);
    }

    #[test]
    fn fmt_indents_once_per_line_and_continuations() {
        let src = "type T =\nA(x: int)\n| B\n\nfn f(b: bool) -> str = print(match b {\ntrue => \"y\"\nfalse => \"n\"\n})\n";
        let once = fmt::format(src);
        assert_eq!(once, "type T =\n    A(x: int)\n    | B\n\nfn f(b: bool) -> str = print(match b {\n    true => \"y\"\n    false => \"n\"\n})\n");
        assert_eq!(fmt::format(&once), once);
    }

    /// The property the formatter promises: tokens never change.
    #[test]
    fn fmt_preserves_tokens_on_every_golden_file() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden");
        let mut checked = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "fc") {
                let src = std::fs::read_to_string(&path).unwrap();
                let out = fmt::format(&src);
                assert_eq!(toks(&src), toks(&out), "fmt changed tokens of {}", path.display());
                assert_eq!(fmt::format(&out), out, "fmt is not idempotent on {}", path.display());
                checked += 1;
            }
        }
        assert!(checked > 0, "no golden files found");
    }
}
