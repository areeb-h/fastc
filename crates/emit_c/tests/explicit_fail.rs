#[test]
fn explicit_failure_preserves_generated_c() {
    let source = "type Broken(text: str)\nfn work(text: str) -> int fails Broken {\nreturn Broken(text: text)\n}\nfn main() { print(work(\"owned\") catch 0) }\n";
    let emit = |source: &str| {
        let (ast, errors) = fastc_syntax::parse(source);
        assert!(errors.is_empty());
        let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("same.fc", source.to_owned())).unwrap();
        fastc_emit_c::emit(&program, "same.fc")
    };
    assert_eq!(emit(source), emit(&source.replace("return Broken", "fail Broken")));
}
