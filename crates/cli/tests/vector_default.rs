use std::process::Command;

#[test]
fn vector_default_preserves_rejected_extreme_values() {
    let dir = std::env::temp_dir().join(format!("fastc-vector-default-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.fc");
    std::fs::write(&path, r#"fn calc(a: [int]) -> int {
    return a.filter(it >= 0 and it < 100).map(it * 2 + 5).filter(it < 150).map(it * 3).reduce(7, (acc, x) => acc + x)
}
fn main() {
    a: [int] = [9223372036854775807, -9223372036854775807, 0, 1, 50, 99]
    print(calc(a))
}
"#).unwrap();
    let generated = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("explain-c").arg(&path).env("FASTC_OPT_PROFILE", "auto")
        .output().unwrap();
    assert!(generated.status.success(), "{:?}", generated.stderr);
    assert!(String::from_utf8_lossy(&generated.stdout).contains("/* explicit vector pipeline */"));
    for debug in [false, true] {
        for mode in [None, Some("0"), Some("1")] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            cmd.arg("run");
            if debug { cmd.arg("--debug"); }
            cmd.arg(&path).env("FASTC_OPT_PROFILE", "auto")
                .env("FASTC_SYMBOLIC", "1").env("FASTC_CACHE", dir.join("cache"))
                .env("FASTC_STRICT", "1");
            for flag in ["FASTC_SIMD_MAX", "FASTC_SIMD_MASK", "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE"] {
                cmd.env(flag, "0");
            }
            cmd.env("FASTC_PREDICATE", "0");
            for flag in ["FASTC_SIMD", "FASTC_SIMD_WIDE"] {
                if let Some(mode) = mode { cmd.env(flag, mode); }
                else { cmd.env_remove(flag); }
            }
            let out = cmd.output().unwrap();
            assert!(out.status.success(), "{:?}", out.stderr);
            assert!(out.stderr.is_empty());
            assert_eq!(out.stdout, b"358\n");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
