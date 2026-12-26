//! ADR 0067 O3: moves at the last use. The behaviour is the same with the
//! switch on and off, in debug builds (sanitizers, leak tracker) and
//! release builds; debug builds catch a wrong fact at the first read of
//! the moved binding. This replaces the restricted return transfer O3
//! retired, whose program is kept below.
#![cfg(feature = "research-controls")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn fastc(args: &[&str], mode: Option<&str>, cache: &Path) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.current_dir(root()).args(args).env_remove("FASTC_OPT_PROFILE").env("FASTC_STRICT", "1").env("FASTC_CACHE", cache);
    match mode {
        Some(mode) => cmd.env("FASTC_OWNERSHIP_MOVE", mode),
        None => cmd.env_remove("FASTC_OWNERSHIP_MOVE"),
    };
    cmd.output().unwrap()
}

fn cache(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("fastc-move-{name}-{}", std::process::id()))
}

const RETURNS: &str = r#"
fn make() -> [int] {
    xs = [1, 2, 3]
    return xs
}
fn empty() -> [int] {
    xs: [int] = []
    return xs
}
fn edge() -> [int] {
    xs = [9223372036854775807]
    return xs
}
fn passthrough(xs: [int]) -> [int] { return xs }
fn branch(flag: bool) -> [int] {
    xs = [4, 5]
    if flag { return xs }
    return xs
}
fn main() {
    mut xs = make()
    alias = xs
    xs.push(4)
    print(xs, alias, passthrough(alias))
    print(empty(), edge(), branch(true), branch(false))
    mut total = 0
    for _i in 0..1000 {
        a = make()
        total += a.count()
    }
    print(total)
}
"#;

#[test]
fn programs_behave_the_same_with_and_without_moves() {
    let cache = cache("same");
    std::fs::create_dir_all(&cache).unwrap();
    let returns = cache.join("returns.fc");
    std::fs::write(&returns, RETURNS).unwrap();
    let golden = std::fs::read(root().join("tests/golden/moves.out")).unwrap();
    let programs = [
        ("tests/golden/moves.fc", Some(golden)),
        ("tests/ownership/moves.fc", None),
        (returns.to_str().unwrap(), Some(b"[1, 2, 3, 4] [1, 2, 3] [1, 2, 3]\n[] [9223372036854775807] [4, 5] [4, 5]\n3000\n".to_vec())),
    ];
    for (program, want) in programs {
        let mut outputs = Vec::new();
        for mode in [None, Some("1"), Some("0")] {
            for debug in [true, false] {
                let args: Vec<&str> = ["run"].into_iter().chain(debug.then_some("--debug")).chain([program]).collect();
                let out = fastc(&args, mode, &cache);
                assert!(out.status.success(), "{program} {mode:?} debug={debug}: {}", String::from_utf8_lossy(&out.stderr));
                assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
                outputs.push(out.stdout);
            }
        }
        assert!(outputs.windows(2).all(|w| w[0] == w[1]), "{program}");
        if let Some(want) = want {
            assert_eq!(outputs[0], want, "{program}");
        }
    }
    let _ = std::fs::remove_dir_all(cache);
}

#[test]
fn the_switch_moves_only_where_the_facts_prove() {
    let cache = cache("switch");
    let c = |mode| String::from_utf8(fastc(&["explain-c", "tests/ownership/moves.fc"], mode, &cache).stdout).unwrap();
    let (on, off) = (c(None), c(Some("1")));
    assert_eq!(on, off);
    let off = c(Some("0"));
    // make's return, bags' record field, names' key and value and its
    // return, main's `ys = a`, `zs = zs`, `kept = b`, `[acc, "b"]` in a
    // loop, `Bag(items: ys)` and the record `b2 = b1`, and tail's array
    // element.
    assert_eq!(on.matches("FC_MOVE(").count(), 13, "{on}");
    assert_eq!(on.matches("fc_map_set_owned_key(").count(), 1, "{on}");
    // `m[same] = same`: two occurrences.
    assert_eq!(on.matches("fc_map_set(").count(), 1, "{on}");
    assert!(!off.contains("FC_MOVE") && !off.contains("FC_LIVE") && !off.contains("_mv"), "{off}");
    assert_eq!(off.matches("fc_map_set(").count(), 2, "{off}");
    let canonical = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(root())
        .args(["explain-c", "tests/ownership/moves.fc"]).env("FASTC_OPT_PROFILE", "canonical")
        .env_remove("FASTC_OWNERSHIP_MOVE").output().unwrap();
    let canonical = String::from_utf8(canonical.stdout).unwrap();
    assert!(!canonical.contains("FC_MOVE") && canonical.matches("fc_map_set(").count() == 2, "{canonical}");
    let bad = fastc(&["explain-c", "tests/ownership/moves.fc"], Some("yes"), &cache);
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("FASTC_OWNERSHIP_MOVE"));
}

/// With the switch off, `explain resources` marks the retains O3 would
/// remove; with it on, it reports each move.
#[test]
fn explain_shows_both_settings() {
    let cache = cache("explain");
    let report = |mode| String::from_utf8(fastc(&["explain", "resources", "tests/ownership/explain.fc"], mode, &cache).stdout).unwrap();
    let on = report(None);
    assert!(on.contains("line 20   move           `xs`         hands over `xs` at its last use: no count changes"), "{on}");
    assert!(on.contains("removable: 0 snapshots by O2, 0 retains by O3"), "{on}");
    let off = report(Some("0"));
    assert!(off.contains("line 20   retain         `xs`         shares `xs` at its last use: a move would do (O3 is switched off) [removable: O3]"), "{off}");
    assert!(off.contains("line 22   release        `xs`         end of `xs`'s scope; last used at line 20"), "{off}");
    assert!(off.contains("removable: 0 snapshots by O2, 1 retains by O3"), "{off}");
    let rejected = String::from_utf8(fastc(&["explain", "resources", "tests/ownership/moves.fc"], None, &cache).stdout).unwrap();
    for want in [
        "retain         `vs`         shares `vs` at its last use, not moved: the loop at line 68 iterates `vs`",
        "retain         `tag`        shares `tag` at its last use, not moved: line 73 binds a value read from `tag`",
        "move           `acc`        hands over `acc` at its last use: no count changes",
        "retain         `files`      shares `files` at its last use, not moved: `files` may hold a function, a handle or a `Secret`",
    ] {
        assert!(rejected.contains(want), "`{want}` missing in\n{rejected}");
    }
}

/// O7: only `add` changes a copy of its parameter and hands it on, so only
/// its callers hand over a count; `twice` reads its parameter again after
/// the copy, and `same` and `size` change nothing.
#[test]
fn a_changed_parameter_is_the_functions_own() {
    let cache = cache("owned");
    let c = String::from_utf8(fastc(&["explain-c", "tests/ownership/owned.fc"], None, &cache).stdout).unwrap();
    assert_eq!(c.matches("FC_MOVE(").count(), 3, "{c}");
    assert_eq!(c.matches("add_fn(FC_MOVE(FC_VALUE_MOVED, b_0").count(), 1, "{c}");
    assert!(c.contains("Bag_t t_2 = FC_MOVE(FC_VALUE_MOVED, b_0"), "{c}");
    assert!(c.contains("Bag_t t_1 = Bag_ret(b_0)"), "{c}");
    let _ = std::fs::remove_dir_all(cache);
}

/// O8: `items` moves out of `b` in `add` and in the loop, where nothing
/// reads `b.items` before it has a new value; `peek` reads it again.
#[test]
fn a_field_moves_out_of_a_record_that_lives_on() {
    let cache = cache("fields");
    let c = String::from_utf8(fastc(&["explain-c", "tests/ownership/fields.fc"], None, &cache).stdout).unwrap();
    assert_eq!(c.matches("FC_MOVE(fc_arr_moved, b_0.items_, b_0_f0_mv").count(), 2, "{c}");
    assert_eq!(c.matches("items_2 = fc_arr_retain((b_0).items_)").count(), 1, "{c}");
    let off = String::from_utf8(fastc(&["explain-c", "tests/ownership/fields.fc"], Some("0"), &cache).stdout).unwrap();
    assert!(!off.contains("FC_MOVE") && !off.contains("_mv"), "{off}");
    let _ = std::fs::remove_dir_all(cache);
}

/// Sabotage: `all` moves at every take of an eligible local, proven or
/// not. A debug build stops at the first read of the moved binding,
/// before any use of the cleared pointer, whether the read is a plain
/// one, through a place, in a later pass of a loop, as a map key, in a
/// lambda, in an aggregate, on a failure path or in a loop's hoisted
/// guard; the sanitizers report nothing first.
#[test]
fn debug_builds_catch_a_wrong_fact_at_the_next_read() {
    let cache = cache("sabotage");
    let dir = cache.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    let bad = "type Bad(why: str)\n\nfn fails() -> int fails Bad {\n    s = \"a\".repeat(2)\n    t = s\n    print(t)\n    fail Bad(why: s)\n}\n\n";
    let cases = [
        ("again", "", "xs = [1, 2].repeat(2)\n    ys = xs\n    print(xs.count(), ys.count())", "xs"),
        ("place", "", "mut xs = [1, 2].repeat(2)\n    ys = xs\n    xs.push(3)\n    print(ys.count())", "xs"),
        ("looped", "", "s = \"a\".repeat(2)\n    mut out: [str] = []\n    for _i in 0..2 {\n        out.push(s)\n    }\n    print(out)", "s"),
        ("key", "", "mut m: {str: int} = {}\n    k = \"k\".repeat(2)\n    m[k] = 1\n    print(k, m.count())", "k"),
        ("capture", "", "s = \"a\".repeat(2)\n    t = s\n    print([1, 2].map(x => x + s.count()), t)", "s"),
        ("aggregate", "", "s = \"a\".repeat(2)\n    t = s\n    r = [t, s]\n    print(r)", "s"),
        ("failure", bad, "n = fails() catch _ => 0\n    print(n)", "s"),
        ("guard", "", "mut xs = [1].repeat(2)\n    ys = xs\n    for i in 0..3 {\n        xs.push(i)\n    }\n    print(ys.count())", "xs"),
    ];
    for (name, prelude, body, moved) in cases {
        let path = dir.join(format!("{name}.fc"));
        std::fs::write(&path, format!("{prelude}fn main() {{\n    {body}\n}}\n")).unwrap();
        let path = path.to_str().unwrap();
        let proven = fastc(&["run", "--debug", path], None, &cache);
        assert!(proven.status.success(), "{name}: {}", String::from_utf8_lossy(&proven.stderr));
        let out = fastc(&["run", "--debug", path], Some("all"), &cache);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{name}");
        assert!(stderr.contains(&format!("ownership fact violated (compiler bug): `{moved}` read after it was moved")), "{name}: {stderr}");
        assert!(!stderr.contains("AddressSanitizer"), "{name}: {stderr}");
    }
    let _ = std::fs::remove_dir_all(cache);
}
