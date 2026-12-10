fn compile(source: &str) -> (String, String) {
    let (ast, diagnostics) = fastc_syntax::parse(source);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("same.fc", source.to_owned())).unwrap();
    (format!("{program:?}"), fastc_emit_c::emit(&program, "same.fc"))
}

#[test]
fn direct_entries_match_explicit_snapshot() {
    for source in [
        "fn main() { m = {\"a\": 1, \"b\": 2}\nfor (k, v) in m do print(k, v) }",
        "fn main() { mut m = {\"a\": 1, \"b\": 2}\nfor (k, v) in m {\nprint(k, v)\nm[k] = v + 1\n}\nprint(m.count()) }",
        "fn main() { m: {str: int} = {}\nfor (_, v) in m do print(v) }",
    ] {
        assert_eq!(compile(source), compile(&source.replace(" in m ", " in m.pairs() ")));
    }
}

#[test]
fn invalid_entry_patterns_are_rejected() {
    for pattern in ["entry", "(a, b, c)"] {
        let source = format!("fn main() {{ m = {{\"a\": 1}}\nfor {pattern} in m do print(1) }}");
        let (ast, diagnostics) = fastc_syntax::parse(&source);
        assert!(diagnostics.is_empty());
        assert!(fastc_check::check(&ast, &fastc_syntax::SourceFile::new("bad.fc", source)).is_err());
    }
}
