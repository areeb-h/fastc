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
        for flag in ["FASTC_STRING_MATCH", "FASTC_OWNERSHIP_TRANSFER", "FASTC_PIPELINE_LAYOUT", "FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD", "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK", "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE"] {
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
