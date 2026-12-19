//! Points the checker proved unreachable go through `FC_UNREACHABLE`
//! (a panic in debug builds, a trap in release builds), and a source
//! location's `FC_LOC` is replaced only where the emitter wrote it: never
//! inside a program's own names or text.

fn compile(name: &str, source: &str) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new(name, source.to_owned())).unwrap();
    fastc_emit_c::emit(&program, name)
}

#[test]
fn unreachable_points_stop_the_program() {
    let c = compile("explicit_fail.fc", include_str!("../../../tests/golden/explicit_fail.fc"));
    assert!(c.contains(r#"default: FC_UNREACHABLE(__FILE__, 15, "an error tag outside its set");"#), "{c}");
    let source = "fn sign(k: int) -> str {\n\
            match k > 0 {\n\
                true => return \"pos\"\n\
                false => return \"neg\"\n\
            }\n\
        }\n\
        fn main() {\n\
            print(sign(3))\n\
        }\n";
    let c = compile("sign.fc", source);
    assert!(c.contains(r#"FC_UNREACHABLE(__FILE__, 4, "the end of a function that returns a value");"#), "{c}");
    assert!(!c.contains("__builtin_unreachable"), "{c}");
}

#[test]
fn a_programs_names_and_text_keep_fc_loc() {
    let source = "type P(FC_LOC: int, register: int)\n\
        fn main() {\n\
            FC_LOC = 3\n\
            p = P(FC_LOC: 4, register: 5)\n\
            print(\"FC_LOC is {FC_LOC} {p.FC_LOC}\")\n\
        }\n";
    let c = compile("names.fc", source);
    assert!(c.contains("int64_t FC_LOC_0 = INT64_C(3);"), "{c}");
    assert!(c.contains(".FC_LOC_ = "), "{c}");
    // The text's `L` is escaped, so the token never appears in it.
    assert!(c.contains(r#""FC_\114OC is ""#), "{c}");
    assert!(!c.contains("__FILE__, 3_") && !c.contains("__FILE__, 4_") && !c.contains("\"__FILE__"), "{c}");
}
