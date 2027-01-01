//! Record fields nothing reads are checked, not built, when decoded (ADR
//! 0079): which reader the C calls for each. What decoding gives is golden
//! `json_unread`'s to check.
use std::process::Command;

/// How many calls of `read_skip` the C of a program reading `kept` alone
/// of each `U` in `main`'s `decoded` has.
fn skips(name: &str, main: &str) -> usize {
    let path = std::env::temp_dir().join(format!("fastc-json-unread-{name}-{}.fc", std::process::id()));
    std::fs::write(&path, format!("import std.json.{{decode}}\n\ntype U(kept: int, note: str, paid: bool)\n\nfn main() {{\n{main}}}\n")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("explain-c").arg(&path).output().unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(" = ") && l.contains("_read_skip__t")).count()
}

#[test]
fn a_record_skips_the_fields_nothing_reads() {
    assert_eq!(skips("one", "    u: U = decode(\"\") catch return\n    print(u.kept)\n"), 2);
}

#[test]
fn records_in_an_array_skip_them_too() {
    assert_eq!(skips("array", "    us: [U] = decode(\"\") catch return\n    print(us.map(it.kept))\n"), 2);
}

#[test]
fn a_record_used_whole_skips_nothing() {
    assert_eq!(skips("whole", "    us: [U] = decode(\"\") catch return\n    print(us)\n"), 0);
}
