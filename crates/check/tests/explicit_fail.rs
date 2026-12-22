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
#[test]
fn a_value_raised_by_position_is_refused_in_those_terms() {
    // A record on the last line of a function that can fail, or returned
    // from one, is raised as its error (legacy implicit error returns).
    let head = "type Bad(code: int)\ntype Point(x: int)\n";
    for (body, message, help) in [
        ("fn main() fails Bad {\nprint(1)\nPoint(x: 1)\n}", "`main` returns nothing, so a Point on its last line is raised as its error, and `main` can't fail with Point", "`_ = …`"),
        ("fn work() fails Bad {\nreturn Point(x: 1)\n}\nfn main() {}", "`work` returns nothing, so the Point it returns is raised as its error", "write `return` alone"),
        ("fn work() -> int fails Bad {\nPoint(x: 1)\n}\nfn main() {}", "a Point returned from `work`, which returns int and can fail, is raised as its error", "return int instead, or add it: `-> int fails Bad | Point`"),
    ] {
        let err = checked(&format!("{head}{body}")).unwrap_err();
        assert!(err.contains(message) && err.contains(help), "{body}: {err}");
    }
    // Declared, or inferred, it is raised as before; `_ =` keeps it a statement.
    assert!(checked(&format!("{head}fn work() fails Bad {{\nBad(code: 1)\n}}\nfn main() {{ work() catch _ => print(0) }}")).is_ok());
    assert!(checked(&format!("{head}fn work() fails {{\nPoint(x: 1)\n}}\nfn main() {{ work() catch _ => print(0) }}")).is_ok());
    assert!(checked(&format!("{head}fn main() fails Bad {{\n_ = Point(x: 1)\n}}")).is_ok());
}
