#[test]
fn shorthand_has_identical_checked_ir_and_c() {
    let source = "type User(id: int, name: str)\nfn main() { id = 7\nname = \"owned\"\nu = User(id: id, name: name)\nprint(u.id, u.name) }";
    let compile = |source: &str| {
        let (ast, diagnostics) = fastc_syntax::parse(source);
        assert!(diagnostics.is_empty());
        let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("same.fc", source.to_owned())).unwrap();
        (format!("{program:?}"),fastc_emit_c::emit(&program,"same.fc"))
    };
    assert_eq!(compile(source), compile(&source.replace("id: id, name: name", "id:, name:")));
}
#[test]
fn shorthand_keeps_name_resolution_and_field_validation() {
    for source in [
        "type User(id: int)\nfn main() { print(User(id:)) }",
        "type User(id: int)\nfn main() { id = 1\nprint(User(id:, id:)) }",
        "type User(id: int)\nfn main() { wrong = 1\nprint(User(wrong:)) }",
        "type User(id: int)\nfn main() { id = \"bad\"\nprint(User(id:)) }",
    ] {
        let (ast, errors) = fastc_syntax::parse(source);
        assert!(errors.is_empty());
        assert!(fastc_check::check(&ast, &fastc_syntax::SourceFile::new("bad.fc", source.to_owned())).is_err());
    }
}
