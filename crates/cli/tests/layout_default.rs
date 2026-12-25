use std::process::Command;

#[test]
fn pipeline_layout_default_matches_explicit_modes() {
    let dir = std::env::temp_dir().join(format!("fastc-layout-default-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pipeline.fc");
    std::fs::write(&path, include_str!("../../../bench/pipeline_virtual.fc")).unwrap();
    let invoke = |command: &str, mode: Option<&str>, debug: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.arg(command);
        if debug { cmd.arg("--debug"); }
        cmd.arg(&path);
        for flag in ["FASTC_SYMBOLIC", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH", "FASTC_PREDICATE", "FASTC_SIMD", "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK", "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE"] {
            cmd.env(flag, "0");
        }
        if let Some(mode) = mode { cmd.env("FASTC_PIPELINE_LAYOUT", mode); }
        else { cmd.env_remove("FASTC_PIPELINE_LAYOUT"); }
        let out = cmd.env("FASTC_STRICT", "1").env("FASTC_CACHE", dir.join("cache")).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty());
        out.stdout
    };
    assert_eq!(invoke("explain-c", None, false), invoke("explain-c", Some("1"), false));
    for debug in [false, true] {
        let canonical = invoke("run", Some("0"), debug);
        assert_eq!(canonical, b"11951893296\n");
        assert_eq!(invoke("run", None, debug), canonical);
        assert_eq!(invoke("run", Some("1"), debug), canonical);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
