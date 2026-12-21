//! Patterns being typed: every prefix of a `match` over variants, plain
//! and module-qualified, parses to a tree and diagnostics, and is
//! formatted or left alone, as the language server does on each edit.
use fastc_syntax::{fmt, parse};

const SOURCES: &[&str] = &[
    "type Shape = Circle(r: int) | Square(s: int)\n\nfn area(s: Shape) -> int {\n    match s {\n        Shape.Circle(r) => r\n        Square(side: x) | Shape.Square(x) => x\n        _ => 0\n    }\n}\n",
    "import shapes\n\nfn area(s: shapes.Shape) -> int = match s {\n    shapes.Circle(r: radius) if radius > 0 => radius\n    shapes.Square(x) => x\n    (a, b) => a\n    1..=3 | 'a'..'z' => 0\n}\n",
];

#[test]
fn every_prefix_of_a_match_parses_and_formats() {
    for source in SOURCES {
        for cut in (0..=source.len()).filter(|&i| source.is_char_boundary(i)) {
            for tail in ["", "\n    }\n}\n", " => 0\n    }\n}\n", "(\n}\n"] {
                let text = format!("{}{tail}", &source[..cut]);
                let _ = parse(&text);
                let _ = fmt::format(&text);
            }
        }
    }
}

#[test]
fn a_capitalized_name_and_a_dot_need_a_variant_name() {
    for source in [
        "type Shape = Circle(r: int)\n\nfn area(s: Shape) -> int {\n    match s {\n        Shape.\n    }\n}\n",
        "type Shape = Circle(r: int)\n\nfn area(s: Shape) -> int = match s {\n    Shape.(r) => r\n}\n",
    ] {
        let (_, errors) = parse(source);
        assert!(errors.iter().any(|e| e.message.starts_with("expected a variant name, found")), "{errors:?}");
    }
}
