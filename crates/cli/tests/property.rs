//! Property tests (ADR 0101): tests with parameters, called with
//! generated arguments, a failure reported with its input and the seed
//! that replays it.

#[path = "support/fixture.rs"]
mod fixture;

use fixture::Fixture;

const REVERSE: &str = "fn rev(xs: [int]) -> [int] {
    mut out: [int] = []
    mut i = xs.count() - 1
    while i >= 0 {
        out.push(xs[i])
        i -= 1
    }
    out
}

test \"reversing twice gives the array back\" (xs: [int]) {
    assert rev(rev(xs)) == xs
}
";

const ORDERED: &str = "test \"ordered\" (xs: [int]) {
    if xs.count() < 2 {
        return
    }
    assert xs[0] <= xs[1]
}

test \"plain\" {
    assert true
}
";

/// The `input:` and `after` lines of a failure, and the seed it names.
fn report(out: &str) -> (String, String, u64) {
    let input = out.lines().find(|l| l.starts_with("  input: ")).unwrap_or_else(|| panic!("no input line: {out}")).to_string();
    let after = out.lines().find(|l| l.starts_with("  after ")).unwrap_or_else(|| panic!("no after line: {out}")).to_string();
    let seed = after.rsplit(' ').next().and_then(|s| s.parse().ok()).unwrap_or_else(|| panic!("no seed: {after}"));
    (input, after, seed)
}

#[test]
fn a_property_that_holds_passes() {
    let f = Fixture::new("holds");
    f.write("rev.fc", REVERSE);
    let (code, out, err) = f.fastc(".", &["test", "rev.fc"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "{err}");
    let (code, out, err) = f.fastc(".", &["test", "rev.fc", "--inputs", "1000", "--seed", "8"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "{err}");
}

#[test]
fn a_failure_shows_its_input_and_the_seed_that_replays_it() {
    let f = Fixture::new("report");
    f.write("ordered.fc", ORDERED);
    let (code, out, _) = f.fastc(".", &["test", "ordered.fc", "--seed", "42"]);
    assert_eq!(code, 1, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "FAIL ordered.fc:1 ordered", "{out}");
    let (input, after, seed) = report(&out);
    assert_eq!((lines[1], lines[2]), (input.as_str(), after.as_str()), "{out}");
    assert_eq!(seed, 42);
    // The input shown is one the property fails on: its first two
    // elements out of order.
    let items: Vec<i64> = input.trim_start_matches("  input: xs = [").trim_end_matches(']').split(", ").map(|n| n.parse().unwrap()).collect();
    assert!(items.len() >= 2 && items[0] > items[1], "{input}");
    let tried: u64 = after.split(' ').nth(3).unwrap().parse().unwrap();
    assert!((1..=100).contains(&tried), "{after}");
    assert!(lines[3].starts_with("  panic at ") && lines[3].contains("ordered.fc:5"), "{out}");
    assert_eq!(*lines.last().unwrap(), "1 passed, 1 failed, in 1 file (…)", "{out}");
    // The same seed finds the same input.
    let (_, again, _) = f.fastc(".", &["test", "ordered.fc", "--seed", "42"]);
    assert_eq!(again, out);
    // Without `--seed` the run picks one, and it replays.
    let (_, first, _) = f.fastc(".", &["test", "ordered.fc"]);
    let (input, _, seed) = report(&first);
    let (_, replayed, _) = f.fastc(".", &["test", "ordered.fc", "--seed", &seed.to_string()]);
    assert_eq!(report(&replayed).0, input, "{first}\n{replayed}");
}

#[test]
fn json_carries_the_seed_and_the_input() {
    let f = Fixture::new("json");
    f.write("ordered.fc", ORDERED);
    let (code, out, _) = f.fastc(".", &["test", "ordered.fc", "--seed", "3", "--json"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("\"name\":\"ordered\",\"seed\":3,\"input\":\"xs = ["), "{out}");
    assert!(out.contains("\"name\":\"plain\",\"result\":\"pass\""), "{out}");
}

#[test]
fn arguments_are_shown_as_written() {
    let f = Fixture::new("shown");
    f.write("t.fc", "test \"short\" (label: str, n: int) {\n    assert label.byte_count() < 3\n}\n");
    let (code, out, _) = f.fastc(".", &["test", "t.fc", "--seed", "5"]);
    assert_eq!(code, 1, "{out}");
    let (input, _, _) = report(&out);
    assert!(input.starts_with("  input: label = \"") && input.contains("\", n = "), "{input}");
}

#[test]
fn symbols_list_a_propertys_parameters() {
    let f = Fixture::new("symbols");
    f.write("rev.fc", REVERSE);
    let (code, out, err) = f.fastc(".", &["symbols", "rev.fc", "--json"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("{\"name\":\"reversing twice gives the array back\",\"line\":11,\"panics\":null,\"cases\":null,\"params\":[{\"name\":\"xs\",\"type\":\"[int]\"}]}"), "{out}");
    assert!(out.contains("\"name\":\"rev\""), "{out}");
}

/// A module and a file of tests of its own, projected as a project and
/// one at a time: neither shows the property's functions or its import.
#[test]
fn symbols_of_a_project_list_properties() {
    let f = Fixture::new("symbols_project");
    f.write("lib.fc", "export fn twice(n: int) -> int = n.wrapping_mul(2)\n\ntest \"even\" (n: int) {\n    assert twice(n) % 2 == 0\n}\n");
    f.write("lib_test.fc", "import lib.{twice}\n\ntest \"small\" (n: byte) {\n    assert twice(n.to(int)) >= 0\n}\n");
    let (code, out, err) = f.fastc(".", &["symbols", ".", "--json"]);
    assert_eq!(code, 0, "{out}{err}");
    for (file, params) in [("lib.fc", "[{\"name\":\"n\",\"type\":\"int\"}]"), ("lib_test.fc", "[{\"name\":\"n\",\"type\":\"byte\"}]")] {
        assert!(out.contains(&format!("\"cases\":null,\"params\":{params}")), "{out}");
        let (code, one, err) = f.fastc(".", &["symbols", file, "--json"]);
        assert_eq!(code, 0, "{one}{err}");
        assert!(one.contains(&format!("\"params\":{params}")), "{one}");
        assert!(!one.contains("__property") && !one.contains("gen_int"), "{one}");
    }
    assert!(!out.contains("__property") && !out.contains("gen_int"), "{out}");
}

/// The parser's import of std.property binds a name of its own, so a
/// program's `property` is a variable, a parameter or a module.
#[test]
fn property_stays_a_name_programs_can_use() {
    let f = Fixture::new("names");
    f.write("lib/property.fc", "export fn price() -> int = 3\n");
    f.write("a_test.fc", "import lib.property\n\ntest \"module\" (n: int) {\n    assert property.price() == 3 and n == n\n}\n");
    f.write("b_test.fc", "test \"names\" (property: int) {\n    assert property == property\n}\n\ntest \"local\" (n: int) {\n    property = n\n    assert property == n\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "."]);
    assert_eq!(code, 0, "{out}{err}");
    // The generator isn't reached by its module's name.
    f.write("c_test.fc", "test \"internals\" (n: int) {\n    property.completed()\n    assert n == n\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "c_test.fc"]);
    assert_ne!(code, 0, "{out}{err}");
    assert!(err.contains("`property` is not defined") && !err.contains("__"), "{err}");
    f.write("d_test.fc", "test \"no method\" (n: int) {\n    assert n.nope()\n}\n");
    let (_, _, err) = f.fastc(".", &["test", "d_test.fc"]);
    assert!(err.contains("int has no method `nope`") && !err.contains("__"), "{err}");
}

/// Types that branch as they nest stay small enough to try every input.
#[test]
fn nested_types_dont_grow_without_bound() {
    let f = Fixture::new("nested");
    f.write("tree.fc", "type Tree(kids: [Tree], named: {str: [Tree]})\ntype Shape = Leaf | Many(all: [Shape]) | Keyed(by: {str: Shape})\n\ntest \"tree\" (t: Tree, s: Shape) {\n    assert \"{t}{s}\" != \"\"\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "tree.fc", "--seed", "3", "--inputs", "1000"]);
    assert_eq!(code, 0, "{out}{err}");
}

/// A record of four arrays of itself: bounded by what an input may hold
/// in all, which its depth doesn't bound.
#[test]
fn types_that_branch_many_times_end_in_time() {
    let f = Fixture::new("branching");
    f.write("wide.fc", "type N(a: [N], b: [N], v: decimal[38, 38], c: [N], d: [N])\n\ntest \"four\" (n: N) {\n    assert n == n\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "wide.fc"]);
    assert_eq!(code, 0, "{out}{err}");
    f.write("wider.fc", "type W(a: [W], b: [W], c: [W], d: [W], e: [W], f: [W], g: [W], h: [W], i: [W], j: [W], k: [W], l: [W], m: [W], n: [W], o: [W], p: [W])\n\ntest \"sixteen\" (w: W) {\n    assert w == w\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "wider.fc", "--inputs", "300"]);
    assert_eq!(code, 0, "{out}{err}");
}

#[test]
fn inputs_that_dont_apply_are_skipped_but_not_most() {
    let f = Fixture::new("skips");
    f.write("all.fc", "test \"skips\" (n: int) {\n    if n == n {\n        return\n    }\n    assert false\n}\n");
    let (code, out, _) = f.fastc(".", &["test", "all.fc", "--inputs", "1000"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("most inputs were skipped (1000 of 1000): generate fewer that don't apply"), "{out}");
    assert!(!out.contains("input:"), "{out}");
    let (_, out, _) = f.fastc(".", &["test", "all.fc"]);
    assert!(out.contains("most inputs were skipped (100 of 100)"), "{out}");
    f.write("half.fc", "test \"evens\" (n: int) {\n    if n % 2 == 0 {\n        return\n    }\n    assert n % 2 != 0\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "half.fc", "--seed", "1"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "{err}");
}

#[test]
fn edges_are_generated_and_sizes_grow() {
    let f = Fixture::new("edges");
    f.write("edges.fc", "type Shape = Circle(r: float) | Square(side: int) | Dot

test \"zero\" (n: int) {
    assert n != 0
}

test \"minus one\" (n: int) {
    assert n != -1
}

test \"largest\" (n: int) {
    assert n != 9223372036854775807
}

test \"smallest\" (n: int) {
    assert n != -9223372036854775807 - 1
}

test \"a byte's top\" (b: byte) {
    assert b != 255
}

test \"an i8's bottom\" (n: i8) {
    assert n != -128
}

test \"empty text\" (s: str) {
    assert s != \"\"
}

test \"four-byte characters\" (s: str) {
    assert not s.contains(\"😀\")
}

test \"empty array\" (xs: [bool]) {
    assert xs.count() > 0
}

test \"absent\" (x: int?) {
    if let v = x {
        assert v == v
    } else {
        assert false
    }
}

test \"zero float\" (x: float) {
    assert x != 0.0
}

test \"the last variant\" (s: Shape) {
    assert match s {
        Dot => false
        _ => true
    }
}

test \"false\" (b: bool) {
    assert b
}

test \"large\" (n: int) {
    assert n >= -1000 and n <= 1000
}
");
    let (code, out, _) = f.fastc(".", &["test", "edges.fc", "--inputs", "1000", "--seed", "1"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.ends_with("0 passed, 14 failed, in 1 file (…)"), "{out}");
    // Never NaN, which isn't equal to itself.
    f.write("nan.fc", "test \"equal to itself\" (x: float) {\n    assert x == x\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "nan.fc", "--inputs", "1000", "--seed", "1"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "{err}");
    // The first input is small: size 0 bounds an int to -1, 0 and 1, or
    // one of its ends.
    f.write("small.fc", "test \"small\" (n: int) {\n    assert n >= -1 and n <= 1 or n == 9223372036854775807 or n == -9223372036854775807 - 1\n}\n");
    for seed in 1..=10 {
        let (code, out, err) = f.fastc(".", &["test", "small.fc", "--inputs", "1", "--seed", &seed.to_string()]);
        assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "seed {seed}: {err}");
    }
}

#[test]
fn a_timeout_names_its_input() {
    let f = Fixture::new("timeout");
    f.write("t.fc", "import std.time\n\ntest \"waits on large numbers\" (n: int) {\n    if n > 100 {\n        time.sleep(time.seconds(5))\n    }\n}\n");
    let (code, out, _) = f.fastc(".", &["test", "t.fc", "--timeout", "1", "--seed", "1"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("  timed out after 1 s"), "{out}");
    let (input, _, _) = report(&out);
    let n: i64 = input.trim_start_matches("  input: n = ").parse().unwrap();
    assert!(n > 100, "{input}");
}

#[test]
fn parameters_values_cant_be_made_of_are_refused() {
    let f = Fixture::new("refused");
    let check = |src: &str| {
        f.write("t.fc", src);
        let (code, _, err) = f.fastc(".", &["check", "t.fc"]);
        assert_eq!(code, 1, "{src}");
        err
    };
    let cases = [
        ("test \"f\" (f: fn(int) -> int) {\n    assert f(1) == 1\n}\n", "error: a function can't be generated, so a property can't take one"),
        ("import std.secret.{Secret}\n\ntest \"s\" (s: Secret[str]) {\n    _ = s\n}\n", "error: `Secret` is opaque: its module makes its values, so a property can't generate them"),
        ("type Token(text: str) sealed\n\ntest \"t\" (ts: [Token]) {\n    assert ts.count() >= 0\n}\n", "error: `Token` is sealed: its module makes its values, so a property can't generate them"),
        ("import std.sqlite\n\ntest \"d\" (db: sqlite.Db) {\n    _ = db\n}\n", "error: `Db` holds a handle to something outside the program, so a property can't generate one"),
        ("test \"c\" (x: int) for y in [1] {\n    assert x == y\n}\n", "error: a test takes parameters or cases, not both"),
        ("test \"p\" (x: int) panics \"no\" {\n    assert x == 0\n}\n", "error: a test with parameters can't expect a panic yet"),
        ("test \"e\" () {\n    assert true\n}\n", "error: a test's parameters can't be empty"),
        ("test \"m\" (x: mut int) {\n    assert x == x\n}\n", "error: a test's parameter can't be `mut`"),
        ("import std.property\n\nfn main() {\n    print(property.generate[int]())\n}\n", "error: `std.property` is for property tests, which import it themselves"),
        ("test \"d\" (x: int = 3) {\n    assert x == x\n}\n", "error: a test's parameter can't have a default value"),
    ];
    for (src, want) in cases {
        let err = check(src);
        assert!(err.starts_with(want), "{src}\n{err}");
    }
}

/// The generator gives the published reference outputs: SplitMix64 from
/// seed 1234567, and xoshiro256** from the state {1, 2, 3, 4}.
#[test]
fn the_generator_gives_the_reference_outputs() {
    let f = Fixture::new("reference");
    let shim = concat!(env!("CARGO_MANIFEST_DIR"), "/../../std/property.c");
    f.write("t.c", &format!("#include <inttypes.h>\n#include \"{shim}\"\nint main(void) {{
    uint64_t x = 1234567;
    for (int i = 0; i < 5; i++) printf(\"%\" PRIu64 \"\\n\", fastc_property_splitmix64(&x));
    uint64_t s[4] = {{ 1, 2, 3, 4 }};
    for (int i = 0; i < 4; i++) fastc_property_state[i] = s[i];
    for (int i = 0; i < 4; i++) printf(\"%\" PRIu64 \"\\n\", fastc_property_next());
    return 0;
}}\n"));
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let built = std::process::Command::new(&cc).args(["-std=c11", "-Wall", "-Werror", "t.c", "-o", "t"]).current_dir(&f.0).status().unwrap();
    assert!(built.success());
    let out = std::process::Command::new(f.0.join("t")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "6457827717110365317\n3203168211198807973\n9817491932198370423\n4593380528125082431\n16408922859458223821\n11520\n0\n1509978240\n1215971899390074240\n");
}
