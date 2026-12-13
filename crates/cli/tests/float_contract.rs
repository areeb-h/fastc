//! Each float operation rounds on its own (numerical-semantics.md): no
//! compiler, optimization level or target may fuse a multiply and an add
//! into one instruction.

use std::process::Command;

/// `x * x - y` is 0 when the product is rounded first and 2^-60 when
/// fused, written three ways: a scalar expression, an array `map` the C
/// compiler vectorizes, and a strict running total.
const PROGRAM: &str = r#"# x is 1 + 2^-30, so x * x is 1 + 2^-29 + 2^-60. Rounded before the
# subtraction it's 1 + 2^-29 and the difference is 0; fused into one
# multiply-add it's 2^-60.
fn main() {
    x = "1.000000000931322574615478515625".to_float() catch 0.0
    y = "1.00000000186264514923095703125".to_float() catch 0.0
    print(x * x - y)
    mut xs: [float] = []
    for _ in 0..256 {
        xs.push(x)
    }
    print(xs.map(v => v * v - y).filter(it != 0.0).count())
    mut total = 0.0
    for v in xs {
        total = total + (v * v - y)
    }
    print(total)
}
"#;

const EXPECTED: &str = "0.0\n0\n0.0\n";

/// The targets this machine can run. `x86-64-v3` and `v4` have FMA, so
/// they show a fused result if the compiler is allowed to contract.
fn targets() -> Vec<&'static str> {
    let cpu = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let has = |flags: &[&str]| flags.iter().all(|f| cpu.split_whitespace().any(|w| w == *f));
    let mut out = vec!["portable"];
    if cfg!(target_arch = "x86_64") && has(&["fma", "avx2", "bmi2", "movbe"]) {
        out.push("x86-64-v3");
        if has(&["avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl"]) {
            out.push("x86-64-v4");
        }
    }
    out
}

/// The C compilers installed: `cc`, and `clang` when there is one.
fn compilers() -> Vec<&'static str> {
    let mut out = vec!["cc"];
    if Command::new("clang").arg("--version").output().is_ok_and(|o| o.status.success()) {
        out.push("clang");
    }
    out
}

#[test]
fn multiply_then_subtract_rounds_twice_everywhere() {
    let dir = std::env::temp_dir().join(format!("fastc-float-contract-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("contract.fc");
    std::fs::write(&src, PROGRAM).unwrap();
    let mut ran = 0;
    for cc in compilers() {
        for target in targets() {
            for mode in [&["run"][..], &["run", "--debug"]] {
                let out = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
                    .env("CC", cc).env("FASTC_TARGET_CPU", target).args(mode).arg(&src).output().unwrap();
                let case = format!("{cc} {target} {mode:?}");
                assert!(out.status.success(), "{case}: {}", String::from_utf8_lossy(&out.stderr));
                assert_eq!(String::from_utf8_lossy(&out.stdout), EXPECTED, "{case}");
                ran += 1;
            }
        }
    }
    assert!(ran >= 2);
    let _ = std::fs::remove_dir_all(&dir);
}
