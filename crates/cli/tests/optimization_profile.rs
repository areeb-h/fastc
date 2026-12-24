use std::process::Command;

#[test]
fn canonical_profile_matches_explicit_disabled_flags() {
    let dir = std::env::temp_dir().join(format!("fastc-profile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("test.fc");
    std::fs::write(&path, include_str!("../../../bench/pipeline_virtual.fc")).unwrap();
    let invoke = |command: &str, canonical: bool, conflict: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.arg(command).arg(&path).env("FASTC_CACHE", dir.join("cache"));
        cmd.env("FASTC_OPT_PROFILE", if canonical { "canonical" } else { "auto" });
        for flag in ["FASTC_STRING_MATCH", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_PIPELINE_LAYOUT", "FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD", "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK", "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE"] {
            if canonical { cmd.env_remove(flag); } else { cmd.env(flag, "0"); }
        }
        if conflict { cmd.env("FASTC_STRING_MATCH", "1"); }
        cmd.output().unwrap()
    };
    for command in ["explain-c", "run"] {
        let a = invoke(command, true, false);
        let b = invoke(command, false, false);
        assert!(a.status.success(), "{:?}", a.stderr);
        assert!(b.status.success(), "{:?}", b.stderr);
        assert_eq!(a.stdout, b.stdout);
    }
    assert_eq!(invoke("explain-c", true, true).status.code(), Some(2));
    let invalid = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("explain-c").arg(&path)
        .env("FASTC_OPT_PROFILE", "canonical")
        .env("FASTC_SIMD", "1").output().unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn combined_defaults_match_canonical() {
    let dir = std::env::temp_dir().join(format!("fastc-combined-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("combined.fc");
    std::fs::write(&path, r#"fn make() -> [int] {
    xs: [int] = [0, 1, 50, 99, 9223372036854775807, -9223372036854775807]
    return xs
}
fn classify(s: str) -> int = match s {
    "alpha" => 1
    "beta" => 2
    _ => 0
}
fn calc(a: [int]) -> int {
    return a.filter(it >= 0 and it < 100).map(it * 2 + 5).filter(it < 150).map(it * 3).reduce(7, (acc, x) => acc + x)
}
fn main() {
    a = make()
    print(calc(a))
    print(classify("alpha"))
    print(classify("beta"))
    print(classify("other"))
    print(a.count())
}
"#).unwrap();
    for debug in [false, true] {
        for profile in ["canonical", "auto"] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            cmd.arg("run");
            if debug { cmd.arg("--debug"); }
            cmd.arg(&path);
            for flag in ["STRING_MATCH", "OWNERSHIP_MOVE", "OWNERSHIP_BORROW", "PIPELINE_LAYOUT", "SYMBOLIC", "PREDICATE", "SIMD", "SIMD_WIDE", "SIMD_MAX", "SIMD_MASK", "SIMD_UNROLL", "SIMD_NARROW", "SIMD_DIRECT_TUNE"] {
                cmd.env_remove(format!("FASTC_{flag}"));
            }
            let out = cmd.env("FASTC_OPT_PROFILE", profile)
                .env("FASTC_STRICT", "1").env("FASTC_CACHE", dir.join("cache"))
                .output().unwrap();
            assert!(out.status.success(), "{profile} debug={debug}: {}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty());
            assert_eq!(out.stdout, b"358\n1\n2\n0\n6\n");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
