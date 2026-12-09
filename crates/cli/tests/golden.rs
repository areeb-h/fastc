//! Golden tests: every `tests/golden/NAME.fc` is compiled and run.
//!
//! Expectations are written by hand, never copied from the compiler:
//!   NAME.out     exact stdout
//!   NAME.code    expected exit status (default 0)
//!   NAME.stderr  lines that must appear on stderr (otherwise stderr must be empty)
//!   NAME.err     compile-error test: `fastc check` must fail and print each line
//!
//! Each program runs twice: a debug build (AddressSanitizer + UBSan + leak
//! tracker, generated C compiled with -Wall -Wextra -Werror) and a release
//! build at -O3. Both must match the same expectations.

#[path = "support/session.rs"]
mod session;
use session::test_cache;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn fastc(args: &[&str], strict: bool) -> Output {
    fastc_with_symbolic(args, strict, None)
}

fn fastc_with_symbolic(args: &[&str], strict: bool, symbolic: Option<&str>) -> Output {
    fastc_with_predicate(args, strict, symbolic, "0")
}

fn fastc_with_predicate(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str) -> Output {
    fastc_with_vector(args, strict, symbolic, predicate, "0")
}

fn fastc_with_vector(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str) -> Output {
    fastc_with_wide(args, strict, symbolic, predicate, simd, "0")
}

fn fastc_with_wide(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str) -> Output {
    fastc_with_max(args, strict, symbolic, predicate, simd, wide, "0")
}

fn fastc_with_max(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, max: &str) -> Output {
    fastc_with_mask(args, strict, symbolic, predicate, simd, wide, (max, "0"))
}

fn fastc_with_mask(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, modes: (&str, &str)) -> Output {
    fastc_with_unroll(args, strict, symbolic, predicate, simd, wide, (modes.0, modes.1, "0"))
}

fn fastc_with_unroll(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, modes: (&str, &str, &str)) -> Output {
    fastc_with_narrow(args, strict, symbolic, predicate, simd, wide, (modes.0, modes.1, modes.2, "0"))
}

fn fastc_with_narrow(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, modes: (&str, &str, &str, &str)) -> Output {
    fastc_with_layout(args, strict, symbolic, predicate, simd, wide, modes, "0")
}

#[allow(clippy::too_many_arguments)]
fn fastc_with_layout(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, modes: (&str, &str, &str, &str), layout: &str) -> Output {
    fastc_with_direct_tune(args, strict, symbolic, predicate, simd, wide, modes, (layout, "0"))
}

#[allow(clippy::too_many_arguments)]
fn fastc_with_direct_tune(args: &[&str], strict: bool, symbolic: Option<&str>, predicate: &str, simd: &str, wide: &str, modes: (&str, &str, &str, &str), layout_tune: (&str, &str)) -> Output {
    let (max, mask, unroll, narrow) = modes;
    let (layout, tune) = layout_tune;
    let root = root();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(&root)
        .env("FASTC_PREDICATE", predicate)
        .env("FASTC_SIMD", simd)
        .env("FASTC_SIMD_WIDE", wide)
        .env("FASTC_SIMD_MAX", max)
        .env("FASTC_SIMD_MASK", mask)
        .env("FASTC_SIMD_UNROLL", unroll)
        .env("FASTC_SIMD_NARROW", narrow)
        .env("FASTC_PIPELINE_LAYOUT", layout)
        .env("FASTC_SIMD_DIRECT_TUNE", tune)
        .env("FASTC_CACHE", test_cache())
        .args(args);
    cmd.env("FASTC_STRICT", if strict { "1" } else { "0" });
    cmd.env("FASTC_SYMBOLIC", symbolic.unwrap_or("0"));
    // A hung program fails the test instead of hanging the suite.
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("failed to run fastc");
    let (mut so, mut se) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut so, &mut b).expect("read fastc stdout");
        b
    });
    let err_t = std::thread::spawn(move || {
        let mut b = Vec::new();
        std::io::Read::read_to_end(&mut se, &mut b).expect("read fastc stderr");
        b
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st;
        }
        if std::time::Instant::now() > deadline {
            let killed = child.kill();
            let reaped = child.wait();
            panic!("fastc {} timed out after 60s; kill={killed:?}; wait={reaped:?}; cache={}", args.join(" "), test_cache().display());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    Output {
        status,
        stdout: out_t.join().unwrap(),
        stderr: err_t.join().unwrap(),
    }
}

fn read(p: &Path) -> Option<String> {
    std::fs::read_to_string(p).ok()
}

#[test]
fn golden() {
    let dir = root().join("tests/golden");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| {
            let p = e.unwrap().path();
            (p.extension()? == "fc").then(|| p.file_stem().unwrap().to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    assert!(
        names.len() >= 10,
        "expected golden tests in {}",
        dir.display()
    );

    let mut failures = Vec::new();
    // An expectation whose program was renamed or removed would otherwise
    // never run, and nothing would say so.
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
        if p.extension().is_some_and(|x| x != "fc") && !names.contains(&stem) {
            failures.push(format!("{}: no {stem}.fc, so it tests nothing", p.file_name().unwrap().to_string_lossy()));
        }
    }
    for name in &names {
        let rel = format!("tests/golden/{name}.fc");
        let file = |ext: &str| dir.join(format!("{name}.{ext}"));

        if let Some(expected) = read(&file("err")) {
            let out = fastc(&["check", &rel], false);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if expected.lines().all(|l| l.is_empty()) {
                failures.push(format!("{name}.err is empty, so any compile error would pass"));
            }
            if out.status.code() != Some(1) {
                failures.push(format!(
                    "{name}: expected compile failure (exit 1), got {:?}",
                    out.status.code()
                ));
            }
            for line in expected.lines().filter(|l| !l.is_empty()) {
                if !stderr.contains(line) {
                    failures.push(format!(
                        "{name}: stderr is missing `{line}`\n--- stderr ---\n{stderr}"
                    ));
                }
            }
            continue;
        }

        let want_out = read(&file("out")).unwrap_or_else(|| panic!("{name}: missing {name}.out"));
        let want_code: i32 = read(&file("code"))
            .map(|s| s.trim().parse().unwrap())
            .unwrap_or(0);
        let want_err = read(&file("stderr"));
        for (mode, args) in [
            ("debug", vec!["run", "--debug", &rel]),
            ("release", vec!["run", &rel]),
        ] {
            let out = fastc(&args, true);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stdout != want_out {
                failures.push(format!("{name} [{mode}]: stdout differs\n--- expected ---\n{want_out}--- actual ---\n{stdout}--- stderr ---\n{stderr}"));
            }
            if out.status.code() != Some(want_code) {
                failures.push(format!(
                    "{name} [{mode}]: exit {:?}, expected {want_code}\n--- stderr ---\n{stderr}",
                    out.status.code()
                ));
            }
            match &want_err {
                Some(lines) => {
                    for line in lines.lines().filter(|l| !l.is_empty()) {
                        if !stderr.contains(line) {
                            failures.push(format!("{name} [{mode}]: stderr is missing `{line}`\n--- stderr ---\n{stderr}"));
                        }
                    }
                }
                None if !stderr.is_empty() => {
                    failures.push(format!("{name} [{mode}]: unexpected stderr\n{stderr}"))
                }
                None => {}
            }
        }
    }
    if !failures.is_empty() {
        panic!(
            "{} golden failure(s) out of {} tests:\n\n{}",
            failures.len(),
            names.len(),
            failures.join("\n\n")
        );
    }
}

#[test]
fn check_json_reports_locations() {
    let out = fastc(&["check", "--json", "tests/golden/err_unused.fc"], false);
    let s = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        s.starts_with('[') && s.contains("\"line\":2") && s.contains("never used"),
        "{s}"
    );
    let ok = fastc(&["check", "--json", "tests/golden/hello.fc"], false);
    assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "[]");
}

#[test]
fn reduction_reference() {
    // Independent Rust oracle; exercise the lifetime interval, native abs,
    // guarded reduction together in generated programs.
    let mut state = 0x123456789abcdef0u64;
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for case in 0..32 {
        let n = case + 2;
        let mut values = Vec::new();
        source.push_str(&format!("    mut a{case}: [int] = []\n"));
        for _ in 0..n {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let value = (state % 1000) as i64;
            values.push(value);
            source.push_str(&format!("    a{case}.push({value})\n"));
        }
        source.push_str(&format!(
            "    mut total{case} = 0\n    for i in 0..{n} {{\n        for j in i + 1..{n} {{\n            total{case} += (a{case}[i] - a{case}[j]).abs()\n        }}\n    }}\n    print(total{case})\n"
        ));
        let mut sum = 0i128;
        for (i, &x) in values.iter().enumerate() {
            for &y in &values[i + 1..] {
                sum += (i128::from(x) - i128::from(y)).abs();
            }
        }
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("reduction-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let out = fastc(&args, true);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn narrow_storage_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, max) in [255i64, 256, 65535, 65536, 4294967295, 4294967296].into_iter().enumerate() {
        source.push_str(&format!("    mut a{case}: [int] = [0, {max}]\n    for i in 0..100 {{\n        a{case}.push(i % 17)\n    }}\n    print(a{case}[1] + 1, a{case}[101])\n"));
        expected.push_str(&format!("{} 14\n", max + 1));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("narrow-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let out = fastc(&args, true);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn construction_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, (lo, hi, inclusive)) in [(0i64, 100i64, false), (3, 19, true), (-20, 20, false), (5, 5, false), (5, 5, true), (9, 2, true)].into_iter().enumerate() {
        let range = if inclusive { "..=" } else { ".." };
        source.push_str(&format!("    mut a{case}: [int] = [42]\n    for i in {lo}{range}{hi} {{\n        a{case}.push(i % 17)\n    }}\n"));
        let end = hi + i64::from(inclusive);
        let values = std::iter::once(42).chain((lo..end).map(|i| i.rem_euclid(17)));
        for (i, value) in values.enumerate() {
            source.push_str(&format!("    print(a{case}[{i}])\n"));
            expected.push_str(&format!("{value}\n"));
        }
    }
    source.push_str("    mut flags: [bool] = [true]\n    saved = flags\n    for _ in 0..=3 {\n        flags.push(false)\n    }\n    print(saved[0], flags[0], flags[4])\n}\n");
    expected.push_str("true true false\n");
    let path = root().join("target").join(format!("construction-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let out = fastc(&args, true);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn partial_reduction_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    // The term bound is 996 * 100, so the arithmetic limit is
    // smaller than the implementation's 65536-element cap.
    let block = i64::from(i32::MAX) / 99600;
    for (case, n) in [block - 1, block, block + 1, 2 * block + 1, 65535, 65536, 65537, 131073].into_iter().enumerate() {
        let initial = if case % 2 == 0 { 3000000000i64 } else { -3000000000i64 };
        source.push_str(&format!("    mut a{case}: [int] = []\n    for i in 0..{n} {{\n        a{case}.push(i % 997)\n    }}\n    mut total{case} = {initial}\n    for i in 0..{n} {{\n        total{case} += a{case}[i] * 100\n    }}\n    print(total{case})\n"));
        let sum = initial + (0..n).map(|i| (i % 997) * 100).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("partial-reduction-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let out = fastc(&args, true);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn symbolic_pair_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, n) in [0i64, 1, 2, 100, 150].into_iter().enumerate() {
        source.push_str(&format!("    n{case} = {n}\n    mut a{case}: [int] = []\n    for i in 0..n{case} {{\n        a{case}.push(i % 17)\n    }}\n    mut total{case} = -123\n    for i in 0..n{case} {{\n        for j in i + 1..n{case} {{\n            total{case} += (a{case}[i] - a{case}[j]).abs()\n        }}\n    }}\n    print(total{case})\n"));
        let mut sum = -123i64;
        for i in 0..n {
            for j in i+1..n {
                sum += (i % 17 - j % 17).abs();
            }
        }
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("symbolic-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("if (!fc_pair_distance("));
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn periodic_dot_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, (n, p, q, initial)) in [
        (-2i64, 3i64, 5i64, -123i64), (0, 3, 5, 0), (1, 3, 5, 0),
        (14, 3, 5, -123), (15, 3, 5, 0), (16, 3, 5, 123),
        (100, 6, 9, -123), (100, 1, 9, 5), (17267, 97, 89, 0),
        (100, 257, 263, 0),
    ].into_iter().enumerate() {
        source.push_str(&format!("    n{case} = {n}\n    mut a{case}: [int] = []\n    mut b{case}: [int] = []\n    for i in 0..n{case} {{\n        a{case}.push(i % {p})\n        b{case}.push(i % {q})\n    }}\n    mut total{case} = {initial}\n    for j in 0..n{case} {{\n        total{case} += a{case}[j] * b{case}[j]\n    }}\n    print(total{case})\n"));
        let sum = initial + (0..n).map(|i| (i % p) * (i % q)).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("periodic-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let emitted = String::from_utf8_lossy(&c.stdout);
    assert_eq!(emitted.matches("if (!fc_periodic_dot(").count(), 10);
    // All 20 virtual-array slots are declared null in the function scope.
    let slots: Vec<_> = emitted.lines().filter_map(|line| {
        line.trim().strip_prefix("FcArr *")?.strip_suffix(" = NULL;")
    }).collect();
    assert_eq!(slots.len(), 20);
    // Every slot is released only after the last candidate, not at the
    // end of its guard. Both disabled and rejected paths own the arrays
    // until the original scope ends; accepted paths release NULL safely.
    let last_guard = emitted.rfind("if (!fc_periodic_dot(").unwrap();
    for slot in slots {
        let release = format!("fc_arr_release({slot});");
        assert_eq!(emitted.matches(&release).count(), 1);
        assert!(emitted.find(&release).unwrap() > last_guard);
    }
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn fused_filter_reduce_reference() {
    let source = "fn main() {\n    a = [1, 2, 3, 4, 5]\n    empty: [int] = []\n    print(a.filter(it > 2).reduce(0, (acc, x) => acc + x))\n    print(a.filter(it > 2 and it < 5).reduce(10, (acc, x) => acc + x))\n    print(a.filter(it > 100).reduce(7, (acc, x) => acc + x))\n    print(empty.filter(it > 0).reduce(9, (acc, x) => acc + x))\n    print(a.filter(it * 2 > 4).reduce(0, (acc, x) => acc + x))\n    print(a.filter(it > 2).reduce(0, (acc, x) => acc - x))\n    print(a.filter(it > 2).reduce(0, (acc, x) => acc + x) + a.filter(it <= 2).reduce(0, (acc, x) => acc + x))\n}\n";
    let path = root().join("target").join(format!("fusion-reference-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let emitted = String::from_utf8_lossy(&c.stdout);
    assert_eq!(emitted.matches("/* fused filter-reduce */").count(), 6);
    let slots: Vec<_> = emitted.lines().filter_map(|line| {
        line.trim().strip_prefix("FcArr *")?.strip_suffix(" = NULL;")
    }).collect();
    assert_eq!(slots.len(), 6);
    // The last two pipelines belong to one expression; both temporaries
    // survive until that expression is consumed and its frame ends.
    let last_guard = emitted.rfind("/* fused filter-reduce */").unwrap();
    for slot in &slots[4..] {
        let release = format!("fc_arr_release({slot});");
        assert_eq!(emitted.matches(&release).count(), 1);
        assert!(emitted.find(&release).unwrap() > last_guard);
    }
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), "12\n17\n7\n9\n12\n-12\n15\n");
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn fused_filter_reduce_overflow_equivalence() {
    // Both programs overflow on the second selected value, even though
    // a later negative value would make the mathematical sum fit.
    let source = "fn main() {\n    a = [9223372036854775807, 1, -1]\n    print(a.filter(it != 0).reduce(0, (acc, x) => acc + x))\n}\n";
    let path = root().join("target").join(format!("fusion-overflow-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let emitted = fastc(&["explain-c", rel], true);
    assert!(emitted.status.success(), "{}", String::from_utf8_lossy(&emitted.stderr));
    assert!(String::from_utf8_lossy(&emitted.stdout).contains("/* fused filter-reduce */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success(), "expected checked overflow");
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn fused_integer_pipeline_reference() {
    let source = "fn main() {\n    a = [-9, -1, 0, 1, 2, 3, 4, 5, 19]\n    empty: [int] = []\n    print(a.map(it % 7).reduce(0, (acc, x) => acc + x))\n    print(a.filter(it > 0).map(it % 7).filter(it < 4).map(it & 3).reduce(0, (acc, x) => acc + x))\n    print(empty.map(it % 7).filter(it > 0).reduce(7, (acc, x) => acc + x))\n    print(a.map(it * 2).reduce(0, (acc, x) => acc + x))\n    print(a.map(it % 7).map(it & 3).reduce(0, (acc, x) => acc + x))\n}\n";
    let xs = [-9i64, -1, 0, 1, 2, 3, 4, 5, 19];
    let a = xs.iter().map(|x| x.rem_euclid(7)).sum::<i64>();
    let b = xs.iter().copied().filter(|x| *x > 0).map(|x| x.rem_euclid(7))
        .filter(|x| *x < 4).map(|x| x & 3).sum::<i64>();
    let d = xs.iter().map(|x| x * 2).sum::<i64>();
    let e = xs.iter().map(|x| x.rem_euclid(7) & 3).sum::<i64>();
    let expected = format!("{a}\n{b}\n7\n{d}\n{e}\n");
    let path = root().join("target").join(format!("multi-pipeline-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let emitted = String::from_utf8_lossy(&c.stdout);
    assert_eq!(emitted.matches("/* fused integer pipeline */").count(), 4);
    let slots: Vec<_> = emitted.lines().filter_map(|line| {
        line.trim().strip_prefix("FcArr *")?.strip_suffix(" = NULL;")
    }).collect();
    assert_eq!(slots.len(), 9);
    for slot in slots {
        assert_eq!(emitted.matches(&format!("fc_arr_release({slot});")).count(), 1);
    }
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn range_proven_pipeline_reference() {
    let source = "fn main() {\n    a = [-5, 0, 1, 2, 49, 99, 100, 9223372036854775807]\n    print(a.filter(it >= 0 and it < 100).map(it * 2).map(it + 5).filter(it < 150).reduce(0, (acc, x) => acc + x))\n    print(a.filter(0 <= it and 100 > it).map(it * 2).reduce(0, (acc, x) => acc + x))\n    print(a.map(it % 10).map(it * 2).reduce(0, (acc, x) => acc + x))\n    print(a.filter(it == 9223372036854775807).map(it - 1).reduce(0, (acc, x) => acc + x))\n    print(a.filter(it < 0 or it > 100).map(it * 0).reduce(0, (acc, x) => acc + x))\n    small = [1, 2, 3]\n    print(small.map(it * 2).filter(it < 10).reduce(0, (acc, x) => acc + x))\n    print(small.filter(it >= 0 or it < 100).map(it * 2).reduce(0, (acc, x) => acc + x))\n    print(small.filter(it < 0 and it > 1).map(it * 2).reduce(0, (acc, x) => acc + x))\n    print(small.map((it + 1) - 1).reduce(0, (acc, x) => acc + x))\n    print(small.filter(it > 9223372036854775807).map(it * 2).reduce(0, (acc, x) => acc + x))\n}\n";
    let xs = [-5i64, 0, 1, 2, 49, 99, 100, i64::MAX];
    let a = xs.iter().copied().filter(|x| (0..100).contains(x))
        .map(|x| x * 2 + 5).filter(|x| *x < 150).sum::<i64>();
    let b = xs.iter().copied().filter(|x| (0..100).contains(x)).map(|x| x * 2).sum::<i64>();
    let c = xs.iter().map(|x| x.rem_euclid(10) * 2).sum::<i64>();
    let expected = format!("{a}\n{b}\n{c}\n{}\n0\n12\n12\n0\n6\n0\n", i64::MAX - 1);
    let path = root().join("target").join(format!("range-pipeline-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let emitted = fastc(&["explain-c", rel], true);
    assert!(emitted.status.success(), "{}", String::from_utf8_lossy(&emitted.stderr));
    let c = String::from_utf8_lossy(&emitted.stdout);
    assert_eq!(c.matches("/* fused integer pipeline */").count(), 5);
    let first = c.split("/* fused integer pipeline */").nth(1).unwrap();
    // The symbolic arm can contain nested predication directives.
    // Locate its own #else and #endif, not a nested branch delimiter.
    let mut depth = 0usize;
    let mut offset = 0usize;
    let mut alternate = None;
    let mut finish = None;
    for line in first.split_inclusive('\n') {
        let directive = line.trim();
        if directive.starts_with("#if") {
            depth += 1;
        } else if directive == "#endif" {
            if depth == 0 {
                finish = Some(offset);
                break;
            }
            depth -= 1;
        } else if directive == "#else" && depth == 0 {
            assert!(alternate.is_none());
            alternate = Some(offset);
        }
        offset += line.len();
    }
    let alternate = alternate.expect("outer symbolic fallback");
    let finish = finish.expect("outer symbolic endif");
    let fused = &first[..alternate];
    let fallback = &first[alternate..finish];
    assert!(fused.contains("((int64_t)((int32_t)"), "{fused}");
    assert!(!fused.contains("fc_mul("), "{fused}");
    assert!(fused.contains("fc_add("), "reduction must remain checked: {fused}");
    assert!(fallback.contains("fc_mul("), "{fallback}");
    assert!(fallback.contains("fc_add("), "{fallback}");
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn bounded_pipeline_widths() {
    let source = "fn main() {\n    a = [1, 2, 3]\n    empty: [int] = []\n    print(a.filter(it >= 0 and it <= 3).reduce(2147483638, (acc, x) => acc + x))\n    print(a.filter(it >= 0 and it <= 3).reduce(2147483639, (acc, x) => acc + x))\n    print(a.filter(it >= 0 and it <= 3).reduce(9223372036854775801, (acc, x) => acc + x))\n    print(empty.map(it * 0).reduce(9223372036854775807, (acc, x) => acc + x))\n    print(a.map(it * 0).reduce(2147483647, (acc, x) => acc + x))\n    print(a.filter(it >= 0 and it <= 3).reduce(9223372036854775798, (acc, x) => acc + x))\n}\n";
    let path = root().join("target").join(format!("bounded-widths-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let emitted = fastc(&["explain-c", rel], true);
    assert!(emitted.status.success(), "{}", String::from_utf8_lossy(&emitted.stderr));
    let c = String::from_utf8_lossy(&emitted.stdout);
    assert!(c.contains("/* bounded i32 reduction */"));
    assert!(c.contains("/* bounded i64 reduction */"));
    assert!(c.contains("/* ordered checked reduction */"));
    assert!(c.contains("<= UINT64_C(3)"));
    assert!(c.contains("<= UINT64_C(2)"));
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), "2147483644\n2147483645\n9223372036854775807\n9223372036854775807\n2147483647\n9223372036854775804\n");
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn bounded_pipeline_guard_failure_preserves_overflow() {
    let source = "fn main() {\n    a = [1, 2, 3]\n    print(a.filter(it >= 0 and it <= 3).reduce(9223372036854775802, (acc, x) => acc + x))\n}\n";
    let path = root().join("target").join(format!("bounded-overflow-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success(), "expected checked overflow");
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn folded_periodic_pipeline_reference() {
    let mut source = String::from("fn main() {\n");
    let mut expected = String::new();
    for (case, n, k) in [(0, 0i64, 7i64), (1, 1, 7), (2, 6, 7), (3, 7, 7), (4, 8, 7), (5, 20003, 17), (6, 10000, 200)] {
        source.push_str(&format!("    n{case} = {n}\n    mut a{case}: [int] = []\n    for i in 0..n{case} {{\n        a{case}.push(i % {k})\n    }}\n    print(a{case}.filter(it >= 0 and it < 100).map(it * 2).map(it + 5).filter(it < 150).reduce(0, (acc, x) => acc + x))\n"));
        let sum: i64 = (0..n).map(|i| i % k).filter(|x| *x < 100).map(|x| x * 2 + 5).filter(|x| *x < 150).sum();
        expected.push_str(&format!("{sum}\n"));
    }
    source.push_str("    mut escaped: [int] = []\n    for i in 0..9 {\n        escaped.push(i % 3)\n    }\n    print(escaped.map(it % 2).reduce(0, (acc, x) => acc + x))\n    print(escaped[0])\n");
    expected.push_str("3\n0\n");
    source.push_str("}\n");
    let path = root().join("target").join(format!("folded-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* folded periodic pipeline */").count(), 7);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn runtime_periodic_pipeline_reference() {
    let source = "fn calculate(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 7)\n    }\n    return a.filter(it >= 0 and it < 5).map(it * 2).reduce(3, (acc, x) => acc + x)\n}\nfn zero(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n    }\n    return a.map(it * 0).reduce(7, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..30 {\n        print(calculate(n))\n    }\n    print(calculate(-3))\n    print(zero(100))\n}\n";
    let mut expected = String::new();
    for n in 0..30 {
        let sum = 3 + (0..n).map(|i| i % 7).filter(|x| *x < 5).map(|x| x * 2).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    expected.push_str("3\n7\n");
    let path = root().join("target").join(format!("runtime-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* runtime periodic pipeline */").count(), 2);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn runtime_periodic_pipeline_overflow() {
    let source = "fn calculate(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 3)\n    }\n    return a.map(it % 3).reduce(9223372036854775806, (acc, x) => acc + x)\n}\nfn main() {\n    print(calculate(2))\n    print(calculate(3))\n}\n";
    let path = root().join("target").join(format!("runtime-periodic-overflow-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* runtime periodic pipeline */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success());
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn signed_runtime_periodic_reference() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 3).reduce(0, (acc, x) => acc + x)\n}\nfn balanced(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 2).reduce(7, (acc, x) => acc + x)\n}\nfn positive(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 5)\n    }\n    return a.map(it % 5).map(it - 1).reduce(0, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..30 {\n        print(calc(n))\n        print(balanced(n))\n        print(positive(n))\n    }\n    print(calc(-3))\n}\n";
    let mut expected = String::new();
    for n in 0..30 {
        for (offset, seed) in [(3, 0), (2, 7), (1, 0)] {
            let sum = seed + (0..n).map(|i| i % 5 - offset).sum::<i64>();
            expected.push_str(&format!("{sum}\n"));
        }
    }
    expected.push_str("0\n");
    let path = root().join("target").join(format!("signed-periodic-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* signed runtime periodic pipeline */").count(), 3);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn signed_runtime_periodic_cancellation_overflow() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i % 2)\n    }\n    return a.map(it % 2).map(1 - it * 2).reduce(9223372036854775807, (acc, x) => acc + x)\n}\nfn main() {\n    print(calc(0))\n    print(calc(2))\n}\n";
    let path = root().join("target").join(format!("signed-cancellation-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* signed runtime periodic pipeline */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success());
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn virtual_range_reference() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i)\n    }\n    return a.filter(it >= 0 and it < 100).map(it * 2).reduce(3, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..120 {\n        print(calc(n))\n    }\n    print(calc(-1))\n    mut squares: [int] = []\n    for i in 0..100 {\n        squares.push(i * i)\n    }\n    print(squares.filter(it < 1000).reduce(0, (acc, x) => acc + x))\n    mut escaped: [int] = []\n    for i in 0..10 {\n        escaped.push(i)\n    }\n    print(escaped.filter(it < 5).reduce(0, (acc, x) => acc + x))\n    print(escaped[0])\n}\n";
    let mut expected = String::new();
    for n in 0..120i64 {
        let sum = 3 + (0..n).filter(|x| *x < 100).map(|x| x * 2).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    let squares = (0..100i64).map(|x| x * x).filter(|x| *x < 1000).sum::<i64>();
    expected.push_str(&format!("3\n{squares}\n10\n0\n"));
    let path = root().join("target").join(format!("virtual-range-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* virtual range pipeline */").count(), 2);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn virtual_range_overflow_order() {
    for (case, producer, marker) in [
        ("reduce", "i", true),
        ("producer", "i + 9223372036854775807", false),
    ] {
        let source = format!("fn calc(n: int) -> int {{\n    mut a: [int] = []\n    for i in 0..n {{\n        a.push({producer})\n    }}\n    return a.filter(it >= 0).reduce(9223372036854775807, (acc, x) => acc + x)\n}}\nfn main() {{\n    print(calc(3))\n}}\n");
        let path = root().join("target").join(format!("virtual-{case}-{}.fc", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let rel = path.to_str().unwrap();
        let c = fastc(&["explain-c", rel], true);
        assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
        assert_eq!(String::from_utf8_lossy(&c.stdout).contains("/* virtual range pipeline */"), marker);
        assert_eq!(String::from_utf8_lossy(&c.stdout).contains("/* guarded virtual range pipeline */"), !marker);
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let original = fastc_with_symbolic(&args, true, Some("0"));
            let fused = fastc_with_symbolic(&args, true, Some("1"));
            assert!(!original.status.success());
            assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
            assert_eq!(original.status.code(), fused.status.code());
            assert_eq!(original.stdout, fused.stdout);
            assert_eq!(original.stderr, fused.stderr);
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn guarded_virtual_range_reference() {
    let source = "fn squares(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i * i)\n    }\n    return a.map(it % 100).map(it * 2).reduce(3, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..100 {\n        print(squares(n))\n    }\n    print(squares(-1))\n    mut a: [int] = []\n    for i in 0..100 {\n        a.push(i * i)\n    }\n    print(a.map(it * 2).reduce(0, (acc, x) => acc + x))\n}\n";
    let mut expected = String::new();
    for n in 0..100i64 {
        let sum = 3 + (0..n).map(|i| (i * i % 100) * 2).sum::<i64>();
        expected.push_str(&format!("{sum}\n"));
    }
    expected.push_str(&format!("3\n{}\n", (0..100i64).map(|i| 2 * i * i).sum::<i64>()));
    let path = root().join("target").join(format!("guarded-virtual-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let generated = String::from_utf8_lossy(&c.stdout);
    assert_eq!(generated.matches("/* guarded virtual range pipeline */").count(), 1);
    assert!(generated.contains("INT64_C(3037000500)"));
    assert!(generated.contains("/* virtual range pipeline */"));
    assert!(generated.contains("/* bounded virtual int32_t reduction */"));
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn polynomial_range_reference() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i * i)\n    }\n    return a.map(it * 3).map(it + 7).reduce(5, (acc, x) => acc + x)\n}\nfn linear(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i)\n    }\n    return a.map(it * 2).map(it + 1).reduce(0, (acc, x) => acc + x)\n}\nfn main() {\n    for n in 0..100 {\n        print(calc(n))\n        print(linear(n))\n    }\n    print(calc(-1))\n    print(linear(100000))\n}\n";
    let mut expected = String::new();
    for n in 0..100i64 {
        expected.push_str(&format!("{}\n{}\n", 5 + (0..n).map(|i| 3*i*i+7).sum::<i64>(), n*n));
    }
    expected.push_str("5\n10000000000\n");
    let path = root().join("target").join(format!("polynomial-range-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(String::from_utf8_lossy(&c.stdout).matches("/* closed-form polynomial reduction */").count(), 2);
    for flag in ["0", "1"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_symbolic(&args, true, Some(flag));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn polynomial_range_overflow() {
    let source = "fn calc(n: int) -> int {\n    mut a: [int] = []\n    for i in 0..n {\n        a.push(i)\n    }\n    return a.map(it * 2).reduce(9223372036854775805, (acc, x) => acc + x)\n}\nfn main() {\n    print(calc(2))\n    print(calc(3))\n}\n";
    let path = root().join("target").join(format!("polynomial-overflow-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* closed-form polynomial reduction */"));
    for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
        let original = fastc_with_symbolic(&args, true, Some("0"));
        let fused = fastc_with_symbolic(&args, true, Some("1"));
        assert!(!original.status.success());
        assert!(String::from_utf8_lossy(&original.stderr).contains("overflow"));
        assert_eq!(original.status.code(), fused.status.code());
        assert_eq!(original.stdout, fused.stdout);
        assert_eq!(original.stderr, fused.stderr);
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn predicated_pipeline_reference() {
    // Extreme rejected inputs would overflow a speculative map.
    // The live mask must remain false through every later filter.
    let mut source = String::from("fn calc(a: [int]) -> int {\n    return a.filter(it >= 0 and it < 100).map(it * 2 + 5).filter(it < 150).map(it * 3).reduce(7, (acc, x) => acc + x)\n}\nfn signed(a: [int]) -> int {\n    return a.filter(it >= 0 and it < 100).map(it - 50).filter(it < 0).map(it + 50).reduce(7, (acc, x) => acc + x)\n}\nfn main() {\n");
    let mut expected = String::new();
    let mut state = 0x123456789abcdef0u64;
    for n in 0..34 {
        let mut values = Vec::new();
        for i in 0..n {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            values.push(match i % 7 {
                0 => i64::MAX,
                1 => -i64::MAX,
                2 => 4294967297,
                3 => -4294967295,
                _ => (state % 400) as i64 - 200,
            });
        }
        let items = values.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
        source.push_str(&format!("    a{n}: [int] = [{items}]\n    print(calc(a{n}))\n    print(signed(a{n}))\n"));
        let signed = 7 + values.iter().copied().filter(|x| (0..50).contains(x)).sum::<i64>();
        let sum = 7 + values.into_iter().filter(|x| (0..100).contains(x))
            .map(|x| x*2+5).filter(|x| *x < 150).map(|x| x*3).sum::<i64>();
        expected.push_str(&format!("{sum}\n{signed}\n"));
    }
    source.push_str("}\n");
    let path = root().join("target").join(format!("predicated-{}.fc", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let rel = path.to_str().unwrap();
    let c = fastc(&["explain-c", rel], true);
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* predicated bounded pipeline */"));
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* explicit vector pipeline */"));
    for (symbolic, pred, simd, wide, max) in [("0","0","0","0","0"), ("1","0","0","0","0"), ("1","1","0","0","0"), ("1","0","1","0","0"), ("1","1","1","0","0"), ("1","0","1","1","0"), ("1","1","1","1","0"), ("0","0","1","1","0"), ("1","0","1","1","1"), ("1","1","1","1","1"), ("0","0","1","1","1"), ("1","0","1","0","1")] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_max(&args, true, Some(symbolic), pred, simd, wide, max);
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* proven total physical lane */"));
    for (wide, max) in [("0", "0"), ("1", "0"), ("1", "1")] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_mask(&args, true, Some("1"), "0", "1", wide, (max, "1"));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* independent vector accumulators */"));
    for (max, mask) in [("0", "0"), ("0", "1"), ("1", "0"), ("1", "1")] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_unroll(&args, true, Some("1"), "0", "1", "1", (max, mask, "1"));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    assert!(String::from_utf8_lossy(&c.stdout).contains("/* proven narrow vector pipeline */"));
    for (mask, unroll) in [("0","0"), ("1","1")] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let out = fastc_with_narrow(&args, true, Some("1"), "0", "1", "1", ("1", mask, unroll, "1"));
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(String::from_utf8_lossy(&out.stdout), expected);
        }
    }
    // Exercise actual public defaults, not the explicit research matrix.
    for profile in ["auto", "canonical"] {
        for args in [vec!["run", "--debug", rel], vec!["run", rel]] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
            for flag in ["FASTC_SYMBOLIC", "FASTC_PREDICATE", "FASTC_SIMD",
                "FASTC_SIMD_WIDE", "FASTC_SIMD_MAX", "FASTC_SIMD_MASK",
                "FASTC_SIMD_UNROLL", "FASTC_SIMD_NARROW", "FASTC_SIMD_DIRECT_TUNE",
                "FASTC_PIPELINE_LAYOUT", "FASTC_OWNERSHIP_TRANSFER", "FASTC_STRING_MATCH"] {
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
    let invalid = fastc_with_narrow(&["run", rel], true, Some("1"), "0", "1", "1", ("1", "1", "1", "invalid"));
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD_NARROW"));
    let invalid = fastc_with_unroll(&["run", rel], true, Some("1"), "0", "1", "1", ("1", "1", "invalid"));
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD_UNROLL"));
    let invalid = fastc_with_mask(&["run", rel], true, Some("1"), "0", "1", "1", ("1", "invalid"));
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD_MASK"));
    let invalid = fastc_with_predicate(&["run", rel], true, Some("1"), "invalid");
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_PREDICATE"));
    let invalid = fastc_with_vector(&["run", rel], true, Some("1"), "0", "invalid");
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD"));
    let invalid = fastc_with_wide(&["run", rel], true, Some("1"), "0", "1", "invalid");
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD_WIDE"));
    let invalid = fastc_with_max(&["run", rel], true, Some("1"), "0", "1", "1", "invalid");
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("FASTC_SIMD_MAX"));
    std::fs::remove_file(path).unwrap();
}

mod layout;

mod oracle;
