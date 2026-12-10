fn compile(source: &str) -> String {
    let (ast, errors) = fastc_syntax::parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let program = fastc_check::check(&ast, &fastc_syntax::SourceFile::new("reserve.fc", source.to_owned())).unwrap();
    fastc_emit_c::emit(&program, "reserve.fc")
}

#[test]
fn reserves_record_field_for_integer_index_construction() {
    let c = compile("type Bag(items: [int], label: str)\nfn main() { mut b = Bag(items: [], label: \"b\")\nfor i in 0..100 { b.items.push(i) }\nprint(b.items.count(), b.label) }");
    assert!(c.contains("fc_arr_reserve_range("), "{c}");
}

#[test]
fn does_not_reserve_when_loop_has_other_effects() {
    let c = compile("type Bag(items: [int], label: str)\nfn main() { mut b = Bag(items: [], label: \"b\")\nfor i in 0..100 { b.items.push(i)\nprint(i) }\nprint(b.items.count(), b.label) }");
    assert!(!c.contains("fc_arr_reserve_range("), "{c}");
}

#[test]
fn does_not_reserve_indexed_array_places() {
    let c = compile("fn main() { mut xs = [[1]]\nfor i in 0..100 { xs[0].push(i) }\nprint(xs[0].count()) }");
    assert!(!c.contains("fc_arr_reserve_range("), "{c}");
}
