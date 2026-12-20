//! ADR 0118: range loops reading and writing at affine indices without
//! bounds checks (`FASTC_BOUNDS_AFFINE`) and integer sums checked once per
//! block (`FASTC_OVERFLOW_BLOCKS`), and `restrict` element pointers
//! behind an overlap test (`FASTC_NOALIAS`). Programs behave the same with the
//! switches on and off, in debug and release builds; the checks go only
//! where the loop's test proves them redundant; debug builds report a
//! wrong fact as a compiler bug before anything reads out of bounds.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SWITCHES: [&str; 3] = ["FASTC_BOUNDS_AFFINE", "FASTC_OVERFLOW_BLOCKS", "FASTC_NOALIAS"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], vars: &[(&str, &str)], cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache);
    for name in SWITCHES {
        cmd.env_remove(name);
    }
    cmd.envs(vars.iter().copied());
    cmd.output().unwrap()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-loops-{name}-{}", std::process::id()))
}

/// Writes `main`'s body (and any functions before it) to a file.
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

#[test]
fn programs_behave_the_same_with_and_without_the_switches() {
    let cache = cache("same");
    for program in ["tests/golden/affine_bounds.fc", "tests/golden/sum_blocks.fc", "tests/golden/store_bounds.fc", "tests/golden/hoisting.fc", "tests/golden/column_rotation.fc", "tests/golden/noalias_loops.fc"] {
        let mut outputs = Vec::new();
        for mode in [None, Some("1"), Some("0")] {
            let vars: Vec<(&str, &str)> = mode.map(|m| SWITCHES.map(|s| (s, m)).to_vec()).unwrap_or_default();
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

/// Where the elision applies, and the loops it must leave checked.
#[test]
fn checks_go_only_where_the_loop_test_proves_them() {
    let cache = cache("where");
    let dir = cache.join("src");
    let proven = |name: &str, body: &str, arr: &str| -> bool {
        let source = format!("fn f(xs: [int], ys: [int], idx: [int], w: int) -> int {{\n    mut s = 0\n{body}\n    return s\n}}\n\nfn main() {{\n    print(f([1, 2, 3, 4], [1, 2, 3], [0, 1, 2], 1))\n}}\n");
        let path = program(&dir, name, &source);
        let c = c_of(&path, &[], &cache);
        c.contains(&format!("FC_PROVEN({arr}_"))
    };
    // Applies: affine reads, a let-bound index, an invariant offset, a
    // decreasing index, a stride, a stride held in a variable, and a column
    // walk with a `mut` offset the loop never assigns. The index arithmetic
    // of a guarded loop is then unchecked too.
    assert!(proven("offset", "    for i in 0..xs.count() - 1 {\n        s += xs[i + 1]\n    }", "xs"));
    assert!(proven("bound", "    for i in 1..xs.count() {\n        j = i - 1\n        s += xs[j]\n    }", "xs"));
    assert!(proven("invariant", "    for i in 0..2 {\n        s += xs[i + w]\n    }", "xs"));
    assert!(proven("reverse", "    n = xs.count()\n    for i in 0..n {\n        s += xs[n - 1 - i]\n    }", "xs"));
    assert!(proven("stride", "    for i in 0..2 {\n        s += xs[2 * i + 1]\n    }", "xs"));
    assert!(proven("scaled", "    for i in 0..2 {\n        s += xs[i * w]\n    }", "xs"));
    assert!(proven("column", "    mut j = 0\n    if w > 5 {\n        j = 1\n    }\n    for k in 0..2 {\n        s += xs[k * w + j]\n    }", "xs"));
    let c = c_of(dir.join("column.fc").to_str().unwrap(), &[], &cache);
    assert!(c.contains("FC_PROVEN_OP(mul, k_") && c.contains("FC_PROVEN_OP(add, FC_PROVEN_OP(mul"), "{c}");
    // A loop over another array's count is guarded by both lengths.
    let path = program(&dir, "other", "fn f(xs: [int], ys: [int]) -> int {\n    mut s = 0\n    for i in 0..ys.count() {\n        s += xs[i + 1]\n    }\n    return s\n}\n\nfn main() {\n    print(f([1, 2, 3, 4], [1, 2, 3]))\n}\n");
    let c = c_of(&path, &[], &cache);
    assert!(c.contains("FC_PROVEN(xs_") && c.contains("< (int64_t)xs_0->len"), "{c}");
    // Never: the array resized or reassigned in the loop, an index read
    // from data or changed in the loop, the square of the loop variable, a
    // product with a value read from data or assigned in the loop, a call
    // in the loop.
    assert!(!proven("pushed", "    mut zs = xs\n    for i in 0..3 {\n        zs.push(zs[i + 1])\n    }\n    s = zs.count()", "zs"));
    assert!(!proven("popped", "    mut zs = xs\n    for i in 0..3 {\n        s += zs[i + 1]\n        zs.pop()\n    }", "zs"));
    assert!(!proven("reassigned", "    mut zs = xs\n    for i in 0..3 {\n        s += zs[i + 1]\n        zs = [i, i, i, i]\n    }", "zs"));
    assert!(!proven("data", "    for i in 0..idx.count() {\n        s += xs[idx[i]]\n    }", "xs"));
    assert!(!proven("data_offset", "    for i in 0..idx.count() {\n        s += xs[idx[i] + 1]\n    }", "xs"));
    assert!(!proven("changing", "    mut k = 0\n    for i in 0..2 {\n        s += xs[k + i]\n        k += 1\n    }", "xs"));
    assert!(!proven("square", "    for i in 0..2 {\n        s += xs[i * i]\n    }", "xs"));
    assert!(!proven("scaled_by_data", "    for i in 0..2 {\n        s += xs[i * idx[0]]\n    }", "xs"));
    assert!(!proven("assigned", "    mut m = 0\n    for i in 0..2 {\n        s += xs[i * m]\n        m = 1\n    }", "xs"));
    assert!(!proven("assigned_offset", "    mut j = 0\n    for k in 0..2 {\n        s += xs[k * w + j]\n        j += 1\n    }", "xs"));
    let path = program(&dir, "call", "fn g(x: int) -> int = x + 1\n\nfn main() {\n    xs = [1, 2, 3]\n    mut s = 0\n    for i in 0..2 {\n        s += xs[i + 1] + g(i)\n    }\n    print(s)\n}\n");
    assert!(!c_of(&path, &[], &cache).contains("FC_PROVEN(xs_"));
    let _ = std::fs::remove_dir_all(cache);
}

/// Loop copies stay in their function here (ADR 0124's outlining moves
/// them, with their pointers, into helpers; loop_shapes.rs checks that).
const INLINE: &[(&str, &str)] = &[("FASTC_LOOP_OUTLINE", "0")];

/// Where `restrict` pointers and GCC's `ivdep` apply, and where not.
#[test]
fn restrict_goes_only_where_the_loop_test_proves_it() {
    let cache = cache("noalias");
    let dir = cache.join("src");
    // (restrict, ivdep, ivdep only behind a test that the written
    // array's indices are apart) for a loop in `f`.
    let shape = |name: &str, body: &str| -> (bool, bool, bool) {
        let source = format!("fn g(x: int) -> int = x + 1\n\nfn f(out: mut [int], xs: [int], ys: [int], n: mut int) {{\n{body}\n}}\n\nfn main() {{\n    mut out = [0, 0, 0, 0]\n    mut n = 0\n    f(out, [1, 2, 3, 4], [5, 6, 7, 8], n)\n    print(out)\n    print(n)\n}}\n");
        let path = program(&dir, name, &source);
        let c = c_of(&path, INLINE, &cache);
        let f = &c[c.find("\nvoid f_fn(").expect("f's body")..];
        let f = &f[..f.find("\n}\n").unwrap()];
        let apart = f.find("FC_IVDEP").is_some_and(|at| f[..at].rfind("if (({ bool").is_some_and(|t| !f[t..at].contains("for (")));
        (f.contains("*restrict ") && f.contains("fc_disjoint("), f.contains("FC_IVDEP"), apart)
    };
    assert_eq!(shape("two_reads", "    for i in 0..out.count() {\n        out[i] = xs[i] + ys[i]\n    }"), (true, true, false));
    assert_eq!(shape("offset", "    for i in 0..3 {\n        out[i + 1] = xs[i] * 2\n    }"), (true, true, false));
    // GCC isn't told iterations are independent when they aren't (or
    // might not be): one element written every iteration, a `mut`
    // parameter changed.
    // A written array at several indices: `ivdep` only where a test
    // shows their ranges apart (the rows of a matrix), with the plain loop
    // otherwise (a loop reading back what it wrote).
    assert_eq!(shape("two_rows", "    for i in 0..2 {\n        out[i] = xs[i]\n        out[i + 2] = out[i] + ys[i]\n    }"), (true, true, true));
    assert_eq!(shape("reads_back", "    for i in 0..3 {\n        out[i + 1] = out[i] + xs[i]\n    }"), (true, true, true));
    assert_eq!(shape("one_element", "    for i in 0..xs.count() {\n        out[0] += xs[i]\n    }"), (true, false, false));
    assert_eq!(shape("mut_param", "    for i in 0..out.count() {\n        out[i] = xs[i]\n        n += 1\n    }"), (true, false, false));
    // No pointers: nothing written, the written array used another way,
    // resized, or a call in the loop.
    assert_eq!(shape("reads_only", "    mut s = 0\n    for i in 0..xs.count() {\n        s += xs[i] * ys[i]\n    }\n    out[0] = s"), (false, false, false));
    assert_eq!(shape("summed", "    for i in 0..out.count() {\n        out[i] = xs[i] + out.sum()\n    }"), (false, false, false));
    assert_eq!(shape("pushed", "    for i in 0..2 {\n        out[i] = xs[i]\n        out.push(1)\n    }"), (false, false, false));
    assert_eq!(shape("call", "    for i in 0..out.count() {\n        out[i] = g(xs[i])\n    }"), (false, false, false));
    // A loop inside one with pointers uses them: a second restrict
    // pointer to the same elements, live beside the first, would be
    // undefined in C. Only the inner loop of the copy with every check
    // gets its own.
    let path = program(&dir, "nested", "fn work(xs: mut [int], n: int) -> int {\n    mut c = 0\n    for i in 0..n {\n        t = xs[i]\n        for j in 0..n {\n            xs[(j * j) % n] = xs[(j * j) % n] + 1\n            c += 1\n        }\n        xs[i] = xs[i] + t\n    }\n    return c\n}\n\nfn main() {\n    mut xs = [1, 2, 3, 4]\n    print(work(xs, 4))\n    print(xs)\n}\n");
    let c = c_of(&path, INLINE, &cache);
    let f = &c[c.find("\nint64_t work_fn(").expect("work's body")..];
    let f = &f[..f.find("\n}\n").unwrap()];
    // Depths of the blocks holding a live restrict pointer to `xs`.
    let (mut live, mut seen): (Vec<usize>, usize) = (Vec::new(), 0);
    for line in f.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let depth = line.len() - line.trim_start().len();
        live.retain(|&d| depth >= d && !(depth + 4 == d && line.trim_start().starts_with('}')));
        if line.contains("*restrict ") && line.contains("xs_0") {
            assert!(live.is_empty(), "two restrict pointers to `xs`:\n{f}");
            live.push(depth);
            seen += 1;
        }
    }
    assert!(seen >= 1, "no restrict pointers:\n{f}");
    // Writes through a field of an array of records, or a `mut` record,
    // aren't followed: no `ivdep`, though the loop's other arrays get
    // their pointers.
    let path = program(&dir, "fields", "type P(x: float, y: float)\n\nfn f(rows: mut [P], a: [float], w: mut [float]) {\n    for i in 0..a.count() {\n        w[i] = a[i] * 2.0\n        rows[i].x += 1.0\n        rows[i + 1].x += 2.0\n    }\n}\n\nfn main() {\n    mut rows = [P(1.0, 2.0), P(3.0, 4.0), P(5.0, 6.0)]\n    mut w = [0.0, 0.0]\n    f(rows, [1.0, 2.0], w)\n    print(rows[2].x)\n}\n");
    let c = c_of(&path, INLINE, &cache);
    assert!(c.contains("*restrict ") && !c.lines().any(|l| l.trim() == "FC_IVDEP"), "{c}");
    // GCC takes `ivdep` only directly before a loop: an inclusive range's
    // `if` that skips an empty range comes before the pragma, not after.
    let c = c_of("tests/golden/loop_inclusive_ivdep.fc", &[], &cache);
    let lines: Vec<&str> = c.lines().map(str::trim).collect();
    let hints: Vec<usize> = (0..lines.len()).filter(|&i| lines[i] == "FC_IVDEP").collect();
    assert!(hints.len() >= 3, "{c}");
    assert!(hints.iter().all(|&i| lines.get(i + 1).is_some_and(|l| l.starts_with("for ("))), "{c}");
    let _ = std::fs::remove_dir_all(cache);
}

/// Off, and the canonical profile, give the C without either; a value
/// other than 0, 1 or `all` is refused.
#[test]
fn the_switches_and_the_canonical_profile() {
    let cache = cache("switch");
    for program in ["tests/golden/affine_bounds.fc", "tests/golden/sum_blocks.fc", "tests/golden/noalias_loops.fc"] {
        let on = c_of(program, &[], &cache);
        assert_eq!(on, c_of(program, &SWITCHES.map(|s| (s, "1")), &cache));
        let off = c_of(program, &SWITCHES.map(|s| (s, "0")), &cache);
        assert_ne!(on, off);
        assert!(!off.contains("({ bool") && !off.contains(">> 53 == 0") && !off.contains("*restrict "), "{off}");
        let canonical = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root())
            .args(["explain-c", program]).env("FASTC_OPT_PROFILE", "canonical").env_remove(SWITCHES[0]).env_remove(SWITCHES[1]).env_remove(SWITCHES[2])
            .output().unwrap();
        assert!(!String::from_utf8_lossy(&canonical.stdout).contains("FC_PROVEN(xs_0, fc_add"), "{program}");
        assert!(!String::from_utf8_lossy(&canonical.stdout).contains(">> 53 == 0"), "{program}");
        assert!(!String::from_utf8_lossy(&canonical.stdout).contains("*restrict "), "{program}");
    }
    let on = c_of("tests/golden/affine_bounds.fc", &[], &cache);
    assert!(on.contains("({ bool"), "{on}");
    let on = c_of("tests/golden/sum_blocks.fc", &[], &cache);
    assert_eq!(on.matches(">> 53 == 0").count(), 4, "{on}");
    for name in SWITCHES {
        let bad = fastc(&["explain-c", "tests/golden/sum_blocks.fc"], &[(name, "yes")], &cache);
        assert_eq!(bad.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&bad.stderr).contains(name));
        // The sabotage value is refused under the canonical profile, as `1` is.
        let bad = fastc(&["explain-c", "tests/golden/sum_blocks.fc"], &[(name, "all"), ("FASTC_OPT_PROFILE", "canonical")], &cache);
        assert_eq!(bad.status.code(), Some(2), "{name}=all");
        assert!(String::from_utf8_lossy(&bad.stderr).contains("canonical"));
    }
    let _ = std::fs::remove_dir_all(cache);
}

/// Sabotage: `all` trusts affine indices without the loop's test and
/// keeps every block's sums without the check. A debug build reports the
/// wrong fact as a compiler bug, before reading out of bounds (no
/// sanitizer report) and at the addition that overflowed.
#[test]
fn debug_builds_catch_a_wrong_elision() {
    let cache = cache("sabotage");
    let dir = cache.join("src");
    let past_end = program(&dir, "past_end", "fn main() {\n    xs = [1, 2, 3]\n    mut s = 0\n    for i in 0..xs.count() {\n        s += xs[i + 1]\n    }\n    print(s)\n}\n");
    let store = program(&dir, "store", "fn main() {\n    mut xs = [1, 2, 3]\n    for i in 0..xs.count() {\n        xs[i + 1] = i\n    }\n    print(xs)\n}\n");
    for (path, line) in [(&past_end, 5), (&store, 4)] {
        let proven = fastc(&["run", "--debug", path], &[], &cache);
        let stderr = String::from_utf8_lossy(&proven.stderr);
        assert_eq!(proven.status.code(), Some(101), "{stderr}");
        assert!(stderr.contains(&format!(":{line}: index 3 out of bounds (count 3)")), "{stderr}");
        let wrong = fastc(&["run", "--debug", path], &[("FASTC_BOUNDS_AFFINE", "all")], &cache);
        let stderr = String::from_utf8_lossy(&wrong.stderr);
        assert_eq!(wrong.status.code(), Some(101), "{stderr}");
        assert!(stderr.contains(&format!(":{line}: bounds fact violated (compiler bug): index 3 was proven in bounds (count 3)")), "{stderr}");
        assert!(!stderr.contains("Sanitizer"), "{stderr}");
    }
    // Index arithmetic: the guard finds `w * i` overflows on the last
    // iteration, so the checked copy panics there; `all` skips the guard
    // and the debug build reports the wrong fact at the same line.
    let arith = program(&dir, "arith", "fn f(xs: [int], w: int) -> int {\n    mut s = 0\n    for i in 0..xs.count() {\n        s += xs[w * i - w * i + i]\n    }\n    return s\n}\n\nfn main() {\n    print(f([1, 2, 3], 4611686018427387904))\n}\n");
    let proven = fastc(&["run", "--debug", &arith], &[], &cache);
    let stderr = String::from_utf8_lossy(&proven.stderr);
    assert_eq!(proven.status.code(), Some(101), "{stderr}");
    assert!(stderr.contains(":4: integer overflow: 4611686018427387904 * 2"), "{stderr}");
    let release = fastc(&["run", &arith], &[], &cache);
    assert_eq!(String::from_utf8_lossy(&release.stderr), stderr);
    let wrong = fastc(&["run", "--debug", &arith], &[("FASTC_BOUNDS_AFFINE", "all")], &cache);
    let stderr = String::from_utf8_lossy(&wrong.stderr);
    assert_eq!(wrong.status.code(), Some(101), "{stderr}");
    assert!(stderr.contains(":4: overflow fact violated (compiler bug): arithmetic proven not to overflow overflowed"), "{stderr}");
    let overflow = program(&dir, "overflow", "fn total(xs: [int]) -> int {\n    mut s = 0\n    for i in 0..xs.count() {\n        s += xs[i]\n    }\n    return s\n}\n\nfn main() {\n    print(total([4611686018427387904, 4611686018427387904, 1]))\n}\n");
    let proven = fastc(&["run", "--debug", &overflow], &[], &cache);
    let stderr = String::from_utf8_lossy(&proven.stderr);
    assert!(stderr.contains(":4: integer overflow: 4611686018427387904 + 4611686018427387904"), "{stderr}");
    let wrong = fastc(&["run", "--debug", &overflow], &[("FASTC_OVERFLOW_BLOCKS", "all")], &cache);
    let stderr = String::from_utf8_lossy(&wrong.stderr);
    assert_eq!(wrong.status.code(), Some(101), "{stderr}");
    assert!(stderr.contains(":4: overflow fact violated (compiler bug): a sum checked once per block overflowed"), "{stderr}");
    // Overlap: `all` skips both the overlap test and the copy-on-write
    // before the loop, so `xs` and its alias `ys` share elements (the
    // only way to make them overlap); the debug build stops at the loop.
    let alias = program(&dir, "alias", "fn main() {\n    mut xs = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]\n    ys = xs\n    for i in 0..xs.count() - 1 {\n        xs[i + 1] = ys[i] * 2.0\n    }\n    print(ys)\n}\n");
    let proven = fastc(&["run", "--debug", &alias], &[], &cache);
    assert_eq!(String::from_utf8_lossy(&proven.stdout), "[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]\n");
    let wrong = fastc(&["run", "--debug", &alias], &[("FASTC_NOALIAS", "all")], &cache);
    let stderr = String::from_utf8_lossy(&wrong.stderr);
    assert_eq!(wrong.status.code(), Some(101), "{stderr}");
    assert!(stderr.contains(":4: noalias fact violated (compiler bug): arrays proven not to overlap overlap"), "{stderr}");
    // Two indices of one written array whose ranges meet: the proven
    // build runs the loop without `ivdep`; `all` gives it the pragma
    // without the test, which the debug build reports.
    let meet = program(&dir, "meet", "fn main() {\n    mut xs = [1, 0, 0, 0]\n    for i in 0..3 {\n        xs[i + 1] = xs[i] * 2\n    }\n    print(xs)\n}\n");
    let proven = fastc(&["run", "--debug", &meet], &[], &cache);
    assert_eq!(String::from_utf8_lossy(&proven.stdout), "[1, 2, 4, 8]\n");
    let wrong = fastc(&["run", "--debug", &meet], &[("FASTC_NOALIAS", "all")], &cache);
    let stderr = String::from_utf8_lossy(&wrong.stderr);
    assert_eq!(wrong.status.code(), Some(101), "{stderr}");
    assert!(stderr.contains(":3: noalias fact violated (compiler bug)"), "{stderr}");
    let _ = std::fs::remove_dir_all(cache);
}
