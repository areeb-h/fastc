//! ADR 0059's RI0 counters: a build with `-DFC_RESOURCE_METRICS` writes
//! one `fastc_resources` line at exit. These programs are small enough
//! that what the counters must say is known before running them.
use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!("fastc-resources-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Builds `src` with the counters (or without) and runs it: (stdout, stderr).
fn run(dir: &Path, name: &str, src: &str, metered: bool) -> (String, String) {
    run_with(dir, name, src, metered, &[])
}

/// `run`, with these environment variables set for the build, under the
/// default profile.
fn run_with(dir: &Path, name: &str, src: &str, metered: bool, vars: &[(&str, &str)]) -> (String, String) {
    let file = dir.join(format!("{name}.fc"));
    std::fs::write(&file, src).unwrap();
    // Tests run in parallel and may be running the script: each writes its
    // own copy and renames it into place, which replaces it atomically.
    let cc = dir.join("metered-cc");
    let fresh = dir.join(format!("metered-cc.{name}"));
    std::fs::write(&fresh, "#!/bin/sh\nexec cc -DFC_RESOURCE_METRICS \"$@\"\n").unwrap();
    Command::new("chmod").arg("+x").arg(&fresh).status().unwrap();
    std::fs::rename(&fresh, &cc).unwrap();
    let bin = dir.join(format!("{name}-{metered}"));
    let mut build = Command::new(env!("CARGO_BIN_EXE_fastc"));
    build.env_remove("FASTC_STRICT").env("FASTC_CACHE", dir.join(format!("cache-{metered}")));
    if metered {
        build.env("CC", &cc);
    }
    if !vars.is_empty() {
        build.env_remove("FASTC_OPT_PROFILE").envs(vars.iter().copied());
    }
    let built = build.arg("build").arg(&file).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let out = Command::new(&bin).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

/// The counter named `key` in the program's report.
fn counter(stderr: &str, key: &str) -> u64 {
    let line = stderr.lines().rev().find_map(|l| l.strip_prefix("fastc_resources "))
        .unwrap_or_else(|| panic!("no fastc_resources line in {stderr:?}"));
    let at = line.find(&format!("\"{key}\":")).unwrap_or_else(|| panic!("no {key} in {line}")) + key.len() + 3;
    line[at..].split([',', '}']).next().unwrap().parse().unwrap()
}

const KEYS: [&str; 10] = ["allocations", "resizes", "frees", "bytes_allocated", "peak_live_bytes",
                          "retains", "releases", "null_releases", "array_clones", "map_clones"];

/// A program that only prints reports every counter as zero, and a
/// build without the define reports nothing.
#[test]
fn a_program_without_values_on_the_heap_counts_nothing() {
    let d = dir();
    let src = "fn main() {\n    print(1 + 2)\n}\n";
    let (out, err) = run(&d, "nothing", src, true);
    assert_eq!(out, "3\n");
    for key in KEYS {
        assert_eq!(counter(&err, key), 0, "{key} in {err}");
    }
    let (_, plain) = run(&d, "nothing", src, false);
    assert!(!plain.contains("fastc_resources"), "{plain}");
}

/// Copy-on-write: pushing to an array another name still holds copies it
/// once, and changing a shared map copies it once. Every block allocated
/// is freed by the end.
#[test]
fn copies_on_write_are_counted_once() {
    let d = dir();
    let (out, err) = run(&d, "shared", r#"
fn main() {
    mut xs = [1, 2, 3].repeat(10)
    ys = xs
    xs.push(4)
    mut m = {"a": 1}
    n = m
    m["b"] = 2
    print(xs.count(), ys.count(), m.count(), n.count())
}
"#, true);
    assert_eq!(out, "31 30 2 1\n");
    assert_eq!(counter(&err, "array_clones"), 1, "{err}");
    assert_eq!(counter(&err, "map_clones"), 1, "{err}");
    assert!(counter(&err, "allocations") > 0);
    assert_eq!(counter(&err, "allocations"), counter(&err, "frees"), "{err}");
}

/// ADR 0059's RI1 example. Unfused, each pass builds two temporary arrays:
/// the filter's, a header and then a data block at its first push, and the
/// map's, sized up front with its few elements inline: three allocations a
/// pass. Fused (ADR 0067, RI1), a pass allocates nothing, and only the
/// source array remains, its three records inline.
#[test]
fn record_pipelines_allocate_nothing_per_pass_when_fused() {
    let d = dir();
    let program = |passes: usize| format!(r#"
type Tx(amount: int, approved: bool)

fn main() {{
    txs = [Tx(amount: 5, approved: true), Tx(amount: 7, approved: false), Tx(amount: 9, approved: true)]
    mut total = 0
    for _pass in 0..{passes} {{
        total += txs.filter(t => t.approved).map(t => t.amount).sum()
    }}
    print(total)
}}
"#);
    let allocations = |fusion: &str| -> Vec<u64> {
        (1..=3).map(|p| {
            let (out, err) = run_with(&d, &format!("pipeline{p}-{fusion}"), &program(p), true, &[("FASTC_PIPELINE_FUSION", fusion)]);
            assert_eq!(out, format!("{}\n", 14 * p));
            counter(&err, "allocations")
        }).collect()
    };
    assert_eq!(allocations("0"), [4, 7, 10]);
    assert_eq!(allocations("1"), [1, 1, 1]);
}

/// ADR 0067 O4: remapping writes into the array's own storage. The source
/// literal is one block and `repeat`'s 800 KB a header and a data block;
/// unreused, each pass adds a header and a data block of its own.
#[test]
fn remapping_an_unshared_array_allocates_nothing_per_pass() {
    let d = dir();
    let src = "fn main() {\n    mut xs = [1.0].repeat(100000)\n    for _ in 0..50 {\n        xs = xs.map(x => x * 0.5 + 1.0)\n    }\n    print(xs.count())\n}\n";
    for (reuse, allocations) in [("1", 3), ("0", 103)] {
        let (out, err) = run_with(&d, &format!("remap-{reuse}"), src, true, &[("FASTC_OWNERSHIP_REUSE", reuse)]);
        assert_eq!(out, "100000\n");
        assert_eq!(counter(&err, "allocations"), allocations, "reuse={reuse}: {err}");
        assert_eq!(counter(&err, "array_clones"), 0, "{err}");
    }
}

/// Setting elements of an unshared array changes it in place: the same
/// three allocations (the literal, `repeat`'s header and its elements)
/// at a thousand elements and at a million.
#[test]
fn setting_elements_is_constant_in_the_length() {
    let d = dir();
    for n in [1000, 1000000] {
        let src = format!("fn main() {{\n    mut xs = [0].repeat({n})\n    for i in 0..{n} {{\n        xs[i] = i\n    }}\n    print(xs[{n} - 1])\n}}\n");
        let (out, err) = run(&d, &format!("set-{n}"), &src, true);
        assert_eq!(out, format!("{}\n", n - 1));
        assert_eq!(counter(&err, "allocations"), 3, "n={n}: {err}");
        assert_eq!(counter(&err, "array_clones"), 0, "{err}");
    }
}

/// ADR 0067 O2: a loop over a parameter reads it without taking a
/// reference, so a million calls retain nothing.
#[test]
fn loops_over_parameters_take_no_reference() {
    let d = dir();
    let (out, err) = run(&d, "param_sum", include_str!("../../../bench/resources/param_sum.fc"), true);
    assert_eq!(out, "36500000\n");
    assert_eq!(counter(&err, "retains"), 0, "{err}");
    assert_eq!(counter(&err, "releases"), 1, "{err}");
}

/// ADR 0067 O3: a returned local is moved, so a hundred thousand calls
/// retain nothing. Its release at the end of `make` sees NULL, which
/// releases no reference and counts apart.
#[test]
fn a_returned_local_is_moved_not_retained() {
    let d = dir();
    let (out, err) = run(&d, "return_local", include_str!("../../../bench/resources/return_local.fc"), true);
    assert_eq!(out, "100000\n");
    assert_eq!(counter(&err, "retains"), 0, "{err}");
    assert_eq!(counter(&err, "releases"), 100000, "{err}");
    assert_eq!(counter(&err, "null_releases"), 100000, "{err}");
}

/// ADR 0069: `write_le` and `read_le` on an unshared `[byte]` work in
/// place, so the same three allocations as `setting_elements_…` at any
/// length, and no clone.
#[test]
fn byte_order_reads_and_writes_allocate_nothing() {
    let d = dir();
    for n in [1000i64, 125000] {
        let src = format!("fn main() {{\n    mut data: [byte] = [0].repeat({n} * 8)\n    for i in 0..{n} {{\n        data.write_le(i * 8, i)\n    }}\n    mut total = 0\n    for i in 0..{n} {{\n        total += data.read_le(int, i * 8)\n    }}\n    print(total)\n}}\n");
        let (out, err) = run(&d, &format!("bytes-{n}"), &src, true);
        assert_eq!(out, format!("{}\n", n * (n - 1) / 2));
        assert_eq!(counter(&err, "allocations"), 3, "n={n}: {err}");
        assert_eq!(counter(&err, "array_clones"), 0, "{err}");
    }
}

/// ADR 0049 as amended by ADR 0070: a slice of an array is a view, not a
/// copy. A hundred slices take one header each (3 + 100 allocations) at
/// a thousand elements and at a hundred thousand, and the bytes differ
/// only by the larger base array's 99,000 extra elements.
#[test]
fn slices_share_their_array() {
    let d = dir();
    let mut bytes = vec![];
    for n in [1000i64, 100000] {
        let src = format!("fn main() {{\n    xs = [0].repeat({n})\n    mut total = 0\n    for i in 0..100 {{\n        total += xs[1 + i..{n}].count()\n    }}\n    print(total)\n}}\n");
        let (out, err) = run(&d, &format!("slices-{n}"), &src, true);
        assert_eq!(out, format!("{}\n", 100 * (n - 1) - 4950));
        assert_eq!(counter(&err, "allocations"), 103, "n={n}: {err}");
        assert_eq!(counter(&err, "array_clones"), 0, "{err}");
        bytes.push(counter(&err, "bytes_allocated"));
    }
    assert_eq!(bytes[1] - bytes[0], 99000 * 8, "{bytes:?}");
}
