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
            "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH"] {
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

#[test]
fn production_generated_code_is_independent_of_research_profile() {
    use std::process::Command;
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../bench/k1_dot.fc");
    let invoke = |canonical: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.arg("explain-c").arg(&source);
        for name in ["FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD",
            "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
            "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
            "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH"] {
            cmd.env(name, if canonical { "0" } else { "1" });
        }
        cmd.env("FASTC_OPT_PROFILE", if canonical { "canonical" } else { "auto" });
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(!output.stdout.is_empty());
        output.stdout
    };
    assert_eq!(invoke(false), invoke(true));
}

#[test]
fn production_native_execution_ignores_research_profile() {
    use std::process::Command;
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../bench/k1_dot.fc");
    let invoke = |canonical: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.arg("run").arg(&source)
            .env("FASTC_OPT_PROFILE", if canonical { "canonical" } else { "auto" })
            .env("FASTC_STRICT", "1");
        for name in ["FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD",
            "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
            "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
            "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH"] {
            cmd.env(name, if canonical { "0" } else { "1" });
        }
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(!output.stdout.is_empty());
        output.stdout
    };
    assert_eq!(invoke(false), invoke(true));
}
