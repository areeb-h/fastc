#![cfg(not(feature = "research-controls"))]

#[test]
fn production_ignores_research_environment() {
    use std::process::Command;
    let invoke = |poison: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build", "nonexistent-production-policy-test.fc"]);
        for name in ["FASTC_OPT_PROFILE", "FASTC_SYMBOLIC", "FASTC_PREDICATE",
            "FASTC_SIMD", "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
            "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
            "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_TRANSFER", "FASTC_STRING_MATCH"] {
            cmd.env_remove(name);
            if poison { cmd.env(name, "invalid"); }
        }
        cmd.output().unwrap()
    };
    let normal = invoke(false);
    let poisoned = invoke(true);
    assert!(!normal.status.success());
    assert_eq!(normal.status.code(), poisoned.status.code());
    assert_eq!(normal.stdout, poisoned.stdout);
    assert_eq!(normal.stderr, poisoned.stderr);
}
