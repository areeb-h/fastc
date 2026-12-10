use fastc_check::{check, hir::{HProgram,HStmtKind}};
use fastc_syntax::{parse, SourceFile};
fn checked(source: &str) -> Result<HProgram, String> {
    let (ast, errors) = parse(source);
    if !errors.is_empty() { return Err(format!("{errors:?}")); }
    check(&ast, &SourceFile::new("explicit.fc", source.to_owned())).map_err(|errors| format!("{errors:?}"))
}
#[test]
fn explicit_failure_uses_the_existing_typed_hir() {
    let legacy = "type Broken(text: str)\nfn work(text: str) -> int fails Broken {\nreturn Broken(text: text)\n}\nfn main() { print(work(\"owned\") catch 0) }\n";
    let explicit = legacy.replace("return Broken", "fail Broken");
    let old = checked(legacy).unwrap();
    let new = checked(&explicit).unwrap();
    assert_eq!(format!("{old:?}"), format!("{new:?}"));
    assert!(matches!(new.fns[0].body.stmts[0].kind, HStmtKind::Raise(_)));
}
#[test]
fn fail_terminates_branches_and_grows_inferred_error_sets() {
    let source = "type A(text: str)\ntype B = Missing | Denied\nfn work(ok: bool) -> int fails {\nif ok then fail A(\"a\") else fail Missing\n}\nfn main() { print(work(true) catch 0) }";
    let program = checked(source).unwrap();
    assert_eq!(program.fns[0].errs.as_ref().unwrap().len(), 2);
}
#[test]
fn caught_error_unions_can_be_failed_explicitly() {
    let source = "type A(text: str)\ntype B(text: str)\nfn work(ok: bool) -> int fails A | B {\nif ok then fail A(\"a\") else fail B(\"b\")\n}\nfn relay(ok: bool) -> int fails {\nreturn work(ok) catch error => fail error\n}\nfn main() { print(relay(true) catch 0) }";
    let program = checked(source).unwrap();
    assert_eq!(program.fns[1].errs.as_ref().unwrap().len(), 2);
}
#[test]
fn invalid_failure_payloads_and_contracts_are_rejected() {
    for (source, message) in [
        ("fn main() { fail 42 }", "needs a record"),
        ("fn main() { fail none }", "can't tell what `none` is missing"),
        ("type E(text: str)\nfn main() { fail E(\"x\") }", "doesn't fail"),
        ("type E(text: str)\ntype F(text: str)\nfn work() fails E { fail F(\"x\") }\nfn main() {}", "can't fail with"),
        ("type E(text: str)\ntype F(text: str)\nfn origin(ok: bool) -> int fails E | F { if ok then fail E(\"x\") else fail F(\"y\") }\nfn relay() -> int fails E { return origin(true) catch error => fail error }\nfn main() {}", "can't fail with"),
        ("type E(text: str)\nfn work() -> [int] fails E { return [\"bad\"].map(x => x.to_int() catch fail E(x)) }\nfn main() {}", "can't leave a lambda"),
    ] { assert!(checked(source).unwrap_err().contains(message), "{source}"); }
}
