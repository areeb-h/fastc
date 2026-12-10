use fastc_syntax::{fmt, parse, ast::{ExprKind, FnBody, StmtKind}};
#[test]
fn shorthand_is_an_explicit_labeled_name_expression() {
    let source = "fn main() { value = User(id:, name:, active: true) }";
    let (ast, errors) = parse(source);
    assert!(errors.is_empty(), "{errors:?}");
    let FnBody::Block(body) = &ast.fns[0].body else { panic!() };
    let StmtKind::Set { value, .. } = &body.stmts[0].kind else { panic!() };
    let ExprKind::Call { args, .. } = &value.kind else { panic!() };
    for arg in &args[..2] {
        let (label, span) = arg.label.as_ref().unwrap();
        assert!(matches!(&arg.value.kind, ExprKind::Name(name) if name == label));
        assert_eq!(arg.value.span, *span);
    }
    let formatted = fmt::format(source);
    assert!(parse(&formatted).1.is_empty());
    assert_eq!(fmt::format(&formatted), formatted);
}
#[test]
fn shorthand_is_limited_to_labeled_call_arguments() {
    for source in ["fn main() { value = {name:} }", "fn main() { value = User(name: +) }", "fn work(name:) {}"] {
        assert!(!parse(source).1.is_empty(), "{source}");
    }
}
