//! Automatic and explicit combined optimization profile checks.
use super::{fastc_with_direct_tune, test_cache, Command};

pub(super) fn verify(rel: &str, expected: &str) {
    // Exercise actual public defaults, not the explicit research matrix.
    for profile in ["auto", "canonical"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            for flag in ["FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD",
                "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
                "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
                "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_OWNERSHIP_BORROW", "FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS", "FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS", "FASTC_RANGE_FACTS", "FASTC_RANGE_LOOPS", "FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER", "FASTC_STRING_MATCH"] {
                cmd.env_remove(flag);
            }
            let out = cmd.env("FASTC_OPT_PROFILE", profile)
                .env("FASTC_STRICT", "1").env("FASTC_CACHE", test_cache())
                .args(args).output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    // Exercise child features with disabled parents, and the combined candidate.
    for (symbolic, simd, wide, max) in [
        ("0", "1", "1", "1"),
        ("1", "0", "1", "1"),
        ("1", "1", "0", "1"),
        ("1", "1", "1", "0"),
        ("1", "1", "1", "1"),
    ] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_direct_tune(&args, true, Some(symbolic), "1", simd, wide,
                (max, "1", "1", "0"), ("1", "1"));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
}
