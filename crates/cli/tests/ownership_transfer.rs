//! Exercise real caller ownership, aliasing and COW in both lowering modes.
use std::process::Command;

#[test]
fn transferred_returns_preserve_caller_ownership() {
    let dir = std::env::temp_dir().join(format!("fastc-transfer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("transfer.fc");
    std::fs::write(&source, r#"
fn make() -> [int] {
    xs = [1, 2, 3]
    return xs
}
fn empty() -> [int] {
    xs: [int] = []
    return xs
}
fn edge() -> [int] {
    xs = [9223372036854775807]
    return xs
}
fn passthrough(xs: [int]) -> [int] { return xs }
fn branch(flag: bool) -> [int] {
    xs = [4, 5]
    if flag { return xs }
    return xs
}
fn main() {
    mut xs = make()
    alias = xs
    xs.push(4)
    print(xs, alias, passthrough(alias))
    print(empty(), edge(), branch(true), branch(false))
    mut total = 0
    for _i in 0..1000 {
        a = make()
        total += a.count()
    }
    print(total)
}
"#).unwrap();
    let expected = b"[1, 2, 3, 4] [1, 2, 3] [1, 2, 3]\n[] [9223372036854775807] [4, 5] [4, 5]\n3000\n";
    for mode in ["0", "1", "default"] {
        for debug in [false, true] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            cmd.arg("run");
            if debug { cmd.arg("--debug"); }
            cmd.arg(&source);
            if mode == "default" { cmd.env_remove("FASTC_OWNERSHIP_TRANSFER"); }
            else { cmd.env("FASTC_OWNERSHIP_TRANSFER", mode); }
            let output = cmd.env("FASTC_STRING_MATCH", "0")
                .env("FASTC_PIPELINE_LAYOUT", "0")
                .env("FASTC_SYMBOLIC", "0")
                .env("FASTC_STRICT", "1")
                .env("FASTC_CACHE", dir.join("cache"))
                .output().unwrap();
            assert!(output.status.success(), "mode={mode} debug={debug}: {}", String::from_utf8_lossy(&output.stderr));
            assert_eq!(output.stdout, expected, "mode={mode} debug={debug}");
            assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
        }
    }
    let emit = |mode: Option<&str>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.arg("explain-c").arg(&source)
            .env("FASTC_STRING_MATCH", "0").env("FASTC_PIPELINE_LAYOUT", "0");
        if let Some(mode) = mode { cmd.env("FASTC_OWNERSHIP_TRANSFER", mode); }
        else { cmd.env_remove("FASTC_OWNERSHIP_TRANSFER"); }
        let out = cmd.output().unwrap();
        assert!(out.status.success());
        out.stdout
    };
    assert_eq!(emit(None), emit(Some("1")));
    assert_ne!(emit(None), emit(Some("0")));
    let bad = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("explain-c").arg(&source)
        .env("FASTC_OWNERSHIP_TRANSFER", "invalid").output().unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("FASTC_OWNERSHIP_TRANSFER"));
    std::fs::remove_dir_all(dir).unwrap();
}
