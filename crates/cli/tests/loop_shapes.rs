//! ADR 0124: loop nests checked once (`FASTC_LOOP_NEST`), masked indices
//! (`FASTC_BOUNDS_MASK`), element counters (`FASTC_ELEMENT_COUNTERS`),
//! loop copies outlined with `restrict` parameters (`FASTC_LOOP_OUTLINE`,
//! `FASTC_FORM_POINTERS`), if-chain defaults (`FASTC_IF_CHAIN_ELSE`) and
//! overflow operands recovered off the hot path (`FASTC_CHECK_RECOVER`).
//! Programs behave the same with every switch on and off, in debug and
//! release builds; each switch changes the C it is meant to; debug builds
//! report a fact the sabotage value `all` makes wrong as a compiler bug.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const FACTS: [&str; 3] = ["FASTC_LOOP_NEST", "FASTC_BOUNDS_MASK", "FASTC_ELEMENT_COUNTERS"];
const FLAGS: [&str; 4] = ["FASTC_LOOP_OUTLINE", "FASTC_FORM_POINTERS", "FASTC_IF_CHAIN_ELSE", "FASTC_CHECK_RECOVER"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], vars: &[(&str, &str)], cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache);
    for name in FACTS.iter().chain(&FLAGS) {
        cmd.env_remove(name);
    }
    cmd.envs(vars.iter().copied());
    cmd.output().unwrap()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-shapes-{name}-{}", std::process::id()))
}

fn program(dir: &Path, name: &str, source: &str) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{name}.fc"));
    std::fs::write(&path, source).unwrap();
    path.to_str().unwrap().to_owned()
}

fn c_of(path: &str, vars: &[(&str, &str)], cache: &Path) -> String {
    let out = fastc(&["explain-c", path], vars, cache);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// The C of function `name`.
fn function<'c>(c: &'c str, name: &str) -> &'c str {
    let head = format!(" {name}_fn(");
    let at = c.match_indices(&head).map(|(at, _)| at)
        .find(|&at| c[at..].lines().next().is_some_and(|l| l.ends_with(" {")))
        .unwrap_or_else(|| panic!("{name}:\n{c}"));
    let f = &c[at..];
    &f[..f.find("\n}\n").unwrap()]
}

#[test]
fn programs_behave_the_same_with_and_without_the_switches() {
    let cache = cache("same");
    let programs = ["tests/golden/histogram_loops.fc", "tests/golden/nest_loops.fc", "tests/golden/noalias_loops.fc",
        "tests/golden/column_rotation.fc", "tests/golden/affine_bounds.fc", "tests/golden/sum_blocks.fc"];
    for program in programs {
        let mut outputs = Vec::new();
        for mode in [None, Some("1"), Some("0")] {
            let vars: Vec<(&str, &str)> = mode.map(|m| FACTS.iter().chain(&FLAGS).map(|s| (*s, m)).collect()).unwrap_or_default();
            for debug in [true, false] {
                let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([program]).collect();
                let out = fastc(&args, &vars, &cache);
                let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
                assert!(!stderr.contains("compiler bug") && !stderr.contains("Sanitizer"), "{program} {mode:?}: {stderr}");
                outputs.push((out.status.code(), out.stdout, stderr));
            }
        }
        assert!(outputs.windows(2).all(|w| w[0] == w[1]), "{program}: {outputs:?}");
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// Each switch, on by default, changes the C it is meant to; off, the C
/// is as before; an unknown value is refused.
#[test]
fn each_switch_changes_its_own_c() {
    let cache = cache("switch");
    let hist = "tests/golden/histogram_loops.fc";
    let nest = "tests/golden/nest_loops.fc";
    let on = c_of(hist, &[], &cache);
    // Masked indices: `buckets[xs[i] & 7]` without a bounds check.
    assert!(on.contains("FC_PROVEN((*buckets_1)"), "{on}");
    let off = c_of(hist, &[("FASTC_BOUNDS_MASK", "0")], &cache);
    assert!(!off.contains("FC_PROVEN((*buckets_1)"), "{off}");
    // Element counters: one pass, then additions without checks.
    assert!(on.contains("fc_counts_room((*buckets_1), 3,") && on.contains("FC_PROVEN_OP(add, t"), "{on}");
    let off = c_of(hist, &[("FASTC_ELEMENT_COUNTERS", "0")], &cache);
    assert!(!off.contains("fc_counts_room") && !off.contains("FC_PROVEN_OP(add"), "{off}");
    // The if-chain's default branch.
    assert!(on.contains("} else { FC_CHAIN_DEFAULT(v_8); }"), "{on}");
    assert!(!c_of(hist, &[("FASTC_IF_CHAIN_ELSE", "0")], &cache).contains("FC_CHAIN_DEFAULT"));
    // A nest: the test sits before the outer loop, whose copy is a helper.
    let on = c_of(nest, &[], &cache);
    let rows = function(&on, "back_rows");
    let before = &rows[..rows.find("for (int64_t k_3").unwrap()];
    assert!(before.contains("fc_loop_") && on.contains("FC_OUTLINED void fc_loop_"), "{rows}");
    let off = c_of(nest, &[("FASTC_LOOP_NEST", "0")], &cache);
    let rows = function(&off, "back_rows");
    assert!(!rows[..rows.find("for (int64_t k_3").unwrap()].contains("fc_loop_"), "{rows}");
    // Outlining and pointers per index form: the rotation's copy is a
    // helper whose two rows of `z` are separate `restrict` pointers.
    let helper = |c: &str| -> Option<String> {
        let at = function(c, "rotate").find("fc_loop_")?;
        let name: String = function(c, "rotate")[at..].chars().take_while(|ch| ch.is_alphanumeric() || *ch == '_').collect();
        let def = &c[c.find(&format!("FC_OUTLINED void {name}("))?..];
        Some(def[..def.find('{').unwrap()].to_owned())
    };
    let decl = helper(&on).expect("an outlined rotation");
    assert_eq!(decl.matches("double *restrict").count(), 3, "{decl}");
    let off = c_of(nest, &[("FASTC_FORM_POINTERS", "0")], &cache);
    assert!(helper(&off).is_none_or(|d| d.matches("*restrict").count() < 3), "{off}");
    let off = c_of(nest, &[("FASTC_LOOP_OUTLINE", "0")], &cache);
    assert!(!off.contains("FC_OUTLINED void"), "{off}");
    // Every switch off: the C of the earlier slices.
    let all_off: Vec<(&str, &str)> = FACTS.iter().chain(&FLAGS).map(|s| (*s, "0")).collect();
    let off = c_of(hist, &all_off, &cache);
    assert!(!off.contains("fc_counts_room") && !off.contains("FC_OUTLINED void") && !off.contains("FC_CHAIN_DEFAULT"), "{off}");
    for name in FACTS.iter().chain(&FLAGS) {
        let bad = fastc(&["explain-c", hist], &[(name, "yes")], &cache);
        assert_eq!(bad.status.code(), Some(2), "{name}");
        assert!(String::from_utf8_lossy(&bad.stderr).contains(name));
    }
    for name in FACTS {
        let bad = fastc(&["explain-c", hist], &[(name, "all"), ("FASTC_OPT_PROFILE", "canonical")], &cache);
        assert_eq!(bad.status.code(), Some(2), "{name}=all");
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// Where masked indices and element counters apply, and where not.
#[test]
fn masks_and_counters_go_only_where_proven() {
    let cache = cache("where");
    let dir = cache.join("src");
    let shape = |name: &str, body: &str| -> (bool, bool) {
        let source = format!("fn g(x: int) -> int = x + 1\n\nfn f(xs: mut [int], idx: [int], m: int) {{\n{body}\n}}\n\nfn main() {{\n    mut xs = [0, 0, 0, 0, 0, 0, 0, 0]\n    f(xs, [1, 2, 3], 7)\n    print(xs)\n}}\n");
        let c = c_of(&program(&dir, name, &source), &[], &cache);
        // The loop's copy may be outlined: look at all of the C.
        (c.contains("FC_PROVEN((*xs_0)"), c.contains("fc_counts_room("))
    };
    assert_eq!(shape("both", "    for i in 0..idx.count() {\n        xs[idx[i] & m] += 1\n    }"), (true, true));
    assert_eq!(shape("variable", "    mut c = 0\n    for i in 0..idx.count() {\n        c = (c * 4 + idx[i]) & 7\n        xs[c] += 2\n    }"), (true, true));
    // Not masked: the mask changes in the loop, the variable changes
    // another way, a call in the loop.
    assert!(!shape("mask_changes", "    mut k = 7\n    for i in 0..idx.count() {\n        xs[idx[i] & k] += 1\n        k += 1\n    }").0);
    assert!(!shape("other_change", "    mut c = 0\n    for i in 0..idx.count() {\n        c = (c + idx[i]) & 7\n        c += 1\n        xs[c] += 1\n    }").0);
    assert_eq!(shape("call", "    for i in 0..idx.count() {\n        xs[g(idx[i]) & 7] += 1\n    }"), (false, false));
    // Not counters: an addition that isn't a positive literal, a store,
    // the array resized.
    assert!(!shape("added_data", "    for i in 0..idx.count() {\n        xs[idx[i] & 7] += idx[i]\n    }").1);
    assert!(!shape("negative", "    for i in 0..idx.count() {\n        xs[idx[i] & 7] += -1\n    }").1);
    assert!(!shape("stored", "    for i in 0..idx.count() {\n        xs[idx[i] & 7] += 1\n        xs[0] = 5\n    }").1);
    assert_eq!(shape("pushed", "    for i in 0..idx.count() {\n        xs[idx[i] & 7] += 1\n        xs.push(1)\n    }"), (false, false));
    let _ = std::fs::remove_dir_all(cache);
}

/// Sabotage: `all` drops each fact's test. The debug build reports the
/// wrong fact as a compiler bug, where the build with the test stops with
/// the program's own error.
#[test]
fn debug_builds_catch_a_wrong_elision() {
    let cache = cache("sabotage");
    let dir = cache.join("src");
    let mask = program(&dir, "mask", "fn main() {\n    xs = [1, 2, 3, 4]\n    mut s = 0\n    for i in 0..3 {\n        s += xs[(i * 5) & 7]\n    }\n    print(s)\n}\n");
    let counter = program(&dir, "counter", "fn main() {\n    mut xs = [9223372036854775806, 0]\n    for i in 0..4 {\n        xs[i & 1] += 1\n    }\n    print(xs)\n}\n");
    let nest = "tests/golden/nest_loops.fc";
    let cases = [
        (&mask[..], "FASTC_BOUNDS_MASK", ":5: index 5 out of bounds (count 4)", ":5: bounds fact violated (compiler bug): index 5 was proven in bounds (count 4)"),
        (&counter[..], "FASTC_ELEMENT_COUNTERS", ":4: integer overflow: 9223372036854775807 + 1", ":4: overflow fact violated (compiler bug): arithmetic proven not to overflow overflowed"),
        (nest, "FASTC_LOOP_NEST", ":32: index 19 out of bounds (count 19)", ":32: bounds fact violated (compiler bug): index 19 was proven in bounds (count 19)"),
    ];
    for (path, name, proven_err, wrong_err) in cases {
        for debug in [true, false] {
            let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([path]).collect();
            let proven = fastc(&args, &[], &cache);
            let stderr = String::from_utf8_lossy(&proven.stderr);
            assert_eq!(proven.status.code(), Some(101), "{name}: {stderr}");
            assert!(stderr.contains(proven_err), "{name}: {stderr}");
        }
        let wrong = fastc(&["run", "--debug", path], &[(name, "all")], &cache);
        let stderr = String::from_utf8_lossy(&wrong.stderr);
        assert_eq!(wrong.status.code(), Some(101), "{name}: {stderr}");
        assert!(stderr.contains(wrong_err) && !stderr.contains("Sanitizer"), "{name}: {stderr}");
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// The C compilers present: GCC (`cc`) and Clang where installed.
fn compilers() -> Vec<&'static str> {
    ["cc", "clang"].into_iter()
        .filter(|cc| Command::new(cc).arg("--version").output().is_ok_and(|o| o.status.success()))
        .collect()
}

/// An element counter's scan reads the elements before its own copy's
/// `restrict` pointers exist, and, in a copy nested in one that reaches the
/// array through such a pointer, through that pointer: in release builds
/// with either compiler, the counter that overflows is reported.
#[test]
fn counter_scans_read_through_the_copys_pointers() {
    let cache = cache("scan");
    let dir = cache.join("src");
    let nested = program(&dir, "nested", "fn f(xs: mut [int], ys: [int], n: int) {\n    for i in 0..n {\n        xs[i] = ys[i]\n        for j in 0..n {\n            xs[(j * 3 + i) & 7] += 1\n        }\n    }\n}\n\nfn main() {\n    mut xs = [0, 0, 0, 0, 0, 0, 0, 0]\n    ys = [9223372036854775806, 1, 2, 3, 4, 5, 6, 7]\n    f(xs, ys, 8)\n    print(xs)\n}\n");
    let after = program(&dir, "after", "fn f(xs: mut [int], ys: [int], n: int) {\n    for i in 0..n {\n        for j in 0..n {\n            xs[(j * 3 + i) & 7] += 1\n        }\n        xs[i] = ys[i]\n    }\n}\n\nfn main() {\n    mut xs = [0, 0, 0, 0, 0, 0, 0, 0]\n    ys = [9223372036854775806, 1, 2, 3, 4, 5, 6, 7]\n    f(xs, ys, 8)\n    print(xs)\n}\n");
    for cc in compilers() {
        for (path, line) in [(&nested, ":5:"), (&after, ":4:")] {
            let out = fastc(&["run", path], &[("CC", cc)], &cache);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "{cc} {path}: {stderr}");
            assert!(stderr.contains(&format!("{line} integer overflow: 9223372036854775807 + 1")), "{cc} {path}: {stderr}");
        }
    }
    let c = c_of(&nested, &[], &cache);
    assert!(c.contains("fc_counts_room_at(t"), "the nested scan reads through the enclosing pointer:\n{c}");
    // In a copy with its own pointers, the scan comes before them.
    let c = c_of("tests/golden/histogram_loops.fc", &[], &cache);
    for f in c.split("\nFC_OUTLINED ").skip(1) {
        assert!(!f[..f.find("\n}\n").unwrap_or(f.len())].contains("fc_counts_room("), "an outlined copy scans through the array:\n{f}");
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// A nest whose index is scaled by a binding made in the outer loop: the
/// nest's test takes the binding's value.
#[test]
fn nest_tests_take_bindings_by_value() {
    let cache = cache("binding");
    let dir = cache.join("src");
    let path = program(&dir, "scaled", "fn f(xs: [int], n: int) -> int {\n    mut s = 0\n    for k in 0..n {\n        w = 3\n        for j in 0..n {\n            s += xs[w * j + k]\n        }\n    }\n    return s\n}\n\nfn main() {\n    xs = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]\n    print(f(xs, 3))\n}\n");
    for cc in compilers() {
        for debug in [false, true] {
            let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([&path[..]]).collect();
            let out = fastc(&args, &[("CC", cc)], &cache);
            assert_eq!(String::from_utf8_lossy(&out.stdout), "45\n", "{cc}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// An array the outer loop's body declares doesn't exist where a nest's
/// guard runs, so the nest's facts can't rest on it: the program builds
/// (0.2.12 generated C naming it before its declaration) and its indices
/// keep their checks, so a row shorter than the range is still refused.
#[test]
fn nest_facts_skip_arrays_the_outer_body_declares() {
    let cache = cache("inner-decl");
    let dir = cache.join("src");
    let src = |len: &str| format!("fn main() {{\n    n = 4\n    mut total = 0\n    for i in 0..n {{\n        mut row = [0].repeat({len})\n        for c in 0..n {{\n            row[c] = i\n        }}\n        total += row.sum()\n    }}\n    print(total)\n}}\n");
    let fits = program(&dir, "fits", &src("n"));
    let short = program(&dir, "short", &src("n - 1"));
    // No nest: the inner loop keeps its own guard and its copy without checks.
    let c = c_of(&fits, &[], &cache);
    let main = function(&c, "main");
    assert!(main.contains("int64_t *restrict") && main.contains("FC_PROVEN(FC_LIVE(row"), "{main}");
    assert_eq!(main.matches("fc_idx(FC_LIVE(row").count(), 1, "checked only in the fallback: {main}");
    for cc in compilers() {
        for debug in [false, true] {
            let run = |path: &str| {
                let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([path]).collect();
                fastc(&args, &[("CC", cc)], &cache)
            };
            let out = run(&fits);
            assert_eq!(String::from_utf8_lossy(&out.stdout), "24\n", "{cc}: {}", String::from_utf8_lossy(&out.stderr));
            let out = run(&short);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.code(), Some(101), "{cc}: {stderr}");
            assert!(stderr.contains("short.fc:7: index 3 out of bounds (count 3)"), "{cc}: {stderr}");
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}
