use fastc_syntax::{ast::{FnBody, StmtKind}, fmt, parse};

#[test]
fn fails_contract_forms_and_explicit_statements() {
    for signature in ["fn work() fails E", "fn work() fails", "fn work() -> int fails E | F", "fn work() -> int fails"] {
        let source = format!("{signature} {{ fail E() }}\nfn main() {{}}\n");
        let (ast, errors) = parse(&source);
        assert!(errors.is_empty(), "{source}: {errors:?}");
        assert!(ast.fns[0].fails.is_some());
        let FnBody::Block(body) = &ast.fns[0].body else { panic!("block"); };
        assert!(matches!(body.stmts[0].kind, StmtKind::Fail(_)));
        let formatted = fmt::format(&source);
        assert!(parse(&formatted).1.is_empty());
        assert_eq!(fmt::format(&formatted), formatted);
    }
}

#[test]
fn concise_branches_and_catch_accept_fail_handlers() {
    for source in [
        "fn main() { if true then fail E() else return }",
        "fn main() { value = missing() catch fail E() }",
        "fn main() { value = missing() catch error => fail error }",
        "fn main() { for x in [1] do fail E(x) }",
    ] { assert!(parse(source).1.is_empty(), "{source}"); }
}

#[test]
fn fail_requires_a_value_and_is_not_an_expression_or_identifier() {
    for source in ["fn main() { fail }", "fn main() { fail\nprint(1) }", "fn main() = fail E()", "fn fail() {}", "fn main() { fail = 1 }"] {
        assert!(!parse(source).1.is_empty(), "{source}");
    }
    assert!(parse("fn failure() {}\nfn main() { failure() }").1.is_empty());
}
