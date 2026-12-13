//! Default symbolic lowering must agree with explicit canonical execution.
use std::process::Command;

#[test]
fn symbolic_default_matches_canonical_pipeline() {
    let dir = std::env::temp_dir().join(format!("fastc-symbolic-default-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pipeline.fc");
    std::fs::write(&path, include_str!("../../../bench/pipeline_virtual.fc")).unwrap();
    for debug in [false, true] {
        let run = |mode: Option<&str>| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            cmd.arg("run");
            if debug { cmd.arg("--debug"); }
            cmd.arg(&path);
            for flag in ["FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_STRING_MATCH", "FASTC_PREDICATE", "FASTC_SIMD", "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK", "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE"] {
                cmd.env(flag, "0");
            }
            if let Some(mode) = mode { cmd.env("FASTC_SYMBOLIC", mode); }
            else { cmd.env_remove("FASTC_SYMBOLIC"); }
            let out = cmd.env("FASTC_STRICT", "1").env("FASTC_CACHE", dir.join("cache")).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty());
            out.stdout
        };
        let canonical = run(Some("0"));
        assert_eq!(run(None), canonical);
        assert_eq!(run(Some("1")), canonical);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
