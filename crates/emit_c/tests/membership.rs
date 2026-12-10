fn compile(source: &str) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("same.fc", source.to_owned())).unwrap();
    fastc_emit_c::emit(&program, "same.fc")
}

#[test]
fn map_and_text_membership_lower_to_existing_operations() {
    let source = "fn main() { m = {\"a\": 1}\nprint(\"a\" in m, \"b\" not in m, \"a\" in \"abc\") }";
    let explicit = "fn main() { m = {\"a\": 1}\nprint(m.contains(\"a\"), not m.contains(\"b\"), \"abc\".contains(\"a\")) }";
    assert_eq!(compile(source), compile(explicit));
}

#[test]
fn membership_precedence_matches_comparisons() {
    let source = "fn main() { m = {\"a\": 1}\nprint(not \"a\" in m or \"b\" not in m and true) }";
    let explicit = "fn main() { m = {\"a\": 1}\nprint(not m.contains(\"a\") or not m.contains(\"b\") and true) }";
    assert_eq!(compile(source), compile(explicit));
}

#[test]
fn membership_rejects_wrong_key_types_and_chains() {
    let source = "fn main() { m = {\"a\": 1}\nprint(1 in m) }";
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty());
    assert!(fastc_check::check(&ast, &fastc_syntax::SourceFile::new("bad.fc", source.to_owned())).is_err());
    let (_, errors) = fastc_syntax::parse("fn main() { print(1 in 2 in 3) }");
    assert!(!errors.is_empty());
}
