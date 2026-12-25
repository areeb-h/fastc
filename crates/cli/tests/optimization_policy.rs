#![cfg(feature = "research-controls")]

use std::process::Command;

#[test]
fn invalid_optimization_policy_fails_before_source_lookup() {
    let flags = [
        "FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD",
        "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
        "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
        "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH",
    ];
    for flag in flags {
        for (profile, value) in [("auto", ""), ("auto", "invalid"), ("canonical", "1")] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            for name in flags {
                cmd.env_remove(name);
            }
            let output = cmd.env("FASTC_OPT_PROFILE", profile)
                .env(flag, value)
                .env("FASTC_STRICT", "0")
                .args(["build", "nonexistent-policy-test-source.fc"])
                .output().unwrap();
            assert_eq!(output.status.code(), Some(2), "{flag} {profile} {value}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(flag), "{stderr}");
        }
    }
}

#[test]
fn invalid_policy_does_not_create_cache() {
    let cache = std::env::temp_dir().join(format!("fastc-policy-cache-{}", std::process::id()));
    assert!(!cache.exists(), "test cache path already exists");
    let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .env("FASTC_OPT_PROFILE", "invalid")
        .env("FASTC_CACHE", &cache)
        .args(["build", "nonexistent-policy-test-source.fc"])
        .output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("FASTC_OPT_PROFILE"));
    assert!(!cache.exists(), "invalid policy created a cache directory");
}
