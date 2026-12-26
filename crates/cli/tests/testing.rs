//! `fastc test` (ADR 0052): what it finds, how each test is judged, and
//! that it never passes by running nothing.

#[path = "support/fixture.rs"]
mod fixture;

use fixture::Fixture;
use std::fs;

const PRICES: &str = r#"type BadPrice(text: str)

fn parse_price(s: str) -> int fails BadPrice {
    if s.contains(".") {
        fail BadPrice(text: s)
    }
    return 120
}

test "reads whole euros" {
    assert parse_price("12")? == 1200
}

test "rejects dots" {
    v = parse_price("1.5")?
    print(v)
}

test "reading past the end panics" panics "out of bounds" {
    xs = [1, 2, 3]
    print(xs[xs.count()])
}

test "should have panicked" panics "boom" {
    assert true
}
"#;

#[test]
fn failures_are_reported_in_file_and_line_order() {
    let f = Fixture::new("order");
    f.write("prices.fc", PRICES);
    f.write("add.fc", "fn add(a: int, b: int) -> int = a + b\n\ntest \"adds\" {\n    assert add(1, 2) == 3\n}\n");
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL prices.fc:10 reads whole euros
  panic at prices.fc:11: assert parse_price(\"12\")? == 1200
    left:  120
    right: 1200
FAIL prices.fc:14 rejects dots
  failed with an error
  error: BadPrice(text: \"1.5\")
    at prices.fc:5
    at prices.fc:15
FAIL prices.fc:24 should have panicked
  finished, but should have panicked with \"boom\"
2 passed, 3 failed, in 2 files (…)");
    let (code, out, _) = f.fastc(".", &["test", "add.fc"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "--filter", "panics", "--release"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "--json", "add.fc"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"schema_version\":1,\"status\":\"ok\",\"passed\":1,\"failed\":0,\"tests\":[{\"file\":\"add.fc\",\"line\":3,\"name\":\"adds\",\"result\":\"pass\",\"time_ms\":"), "{out}");
    assert!(out.ends_with(",\"output\":\"\"}]}"), "{out}");
}

#[test]
fn a_crash_or_a_hang_fails_only_its_test() {
    let f = Fixture::new("isolation");
    f.write("t.fc", r#"extern "stdlib.h" {
    fn abort()
}

test "crashes" {
    abort()
}

test "never ends" {
    mut i = 0
    while i >= 0 {
        i = (i + 1) % 10
    }
}

test "still runs" {
    assert 1 + 1 == 2
}
"#);
    let (code, out, err) = f.fastc(".", &["test", "--timeout", "1"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL t.fc:5 crashes
  crashed (signal 6)
FAIL t.fc:9 never ends
  timed out after 1 s
1 passed, 2 failed, in 1 file (…)");
}

/// A leak fails its test in the default debug mode, through LeakSanitizer
/// (ADR 0052): `strlen` as the handle's drop doesn't free what `strdup`
/// allocated. Release mode has no sanitizer, so the same test passes.
#[test]
fn a_leak_fails_its_test_in_debug_mode() {
    let f = Fixture::new("leak");
    f.write("t.fc", r#"extern "string.h" {
    type Copy = ptr char drop strlen
    fn strdup(s: cstr) -> Copy?
}

test "leaks" {
    _c = strdup("kept") catch panic("no memory")
}

test "still runs" {
    assert 1 + 1 == 2
}
"#);
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert!(out.starts_with("FAIL t.fc:6 leaks\n  leaked memory\n"), "{out}");
    assert!(out.contains("LeakSanitizer: detected memory leaks"), "{out}");
    assert!(out.ends_with("1 passed, 1 failed, in 1 file (…)"), "{out}");
    let (code, out, err) = f.fastc(".", &["test", "--release"]);
    assert_eq!((code, out.as_str()), (0, "2 passed, 0 failed, in 1 file (…)"), "{err}");
}

#[test]
fn nothing_ran_is_a_failure() {
    let f = Fixture::new("nothing");
    f.write("app.fc", "fn main() {\n    print(1)\n}\n");
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("error: no tests in this folder\nhelp: write one beside the code"), "{err}");
    f.write("t.fc", "test \"one\" {\n    assert true\n}\n");
    let (code, _, err) = f.fastc(".", &["test", "--filter", "two"]);
    assert_eq!((code, err.as_str()), (1, "error: no test in this folder has a name containing \"two\"\n"));
    let (code, _, err) = f.fastc(".", &["test", "--timeout", "0"]);
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = f.fastc(".", &["test", "missing.fc"]);
    assert_eq!(code, 2, "{err}");
}

#[test]
fn every_file_is_found_once() {
    let f = Fixture::new("found");
    f.write("lib/util.fc", "export fn double(x: int) -> int = helper(x) * 2\n\nfn helper(x: int) -> int = x\n\ntest \"private functions can be tested\" {\n    assert helper(4) == 4\n}\n");
    f.write("main.fc", "import lib.util\n\nfn main() {\n    print(util.double(3))\n}\n\ntest \"double\" {\n    assert util.double(2) == 4\n}\n");
    // Hidden folders and other projects aren't searched.
    f.write(".hidden/t.fc", "test \"hidden\" {\n    assert false\n}\n");
    f.write("other/fastc.toml", "[package]\nname = \"other\"\nversion = \"0.1.0\"\n");
    f.write("other/t.fc", "test \"other project\" {\n    assert false\n}\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(f.0.join("main.fc"), f.0.join("again.fc")).unwrap();
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!((code, out.as_str()), (0, "2 passed, 0 failed, in 2 files (…)"), "{err}");
    let (code, out, _) = f.fastc(".", &["run", "main.fc"]);
    assert_eq!((code, out.as_str()), (0, "6"));
    #[cfg(unix)]
    {
        let outside = Fixture::new("outside");
        outside.write("t.fc", "test \"outside\" {\n    assert true\n}\n");
        std::os::unix::fs::symlink(outside.0.join("t.fc"), f.0.join("lib/linked.fc")).unwrap();
        let (code, _, err) = f.fastc(".", &["test"]);
        assert_eq!(code, 2);
        assert!(err.contains("links to a file outside"), "{err}");
    }
}

#[test]
fn programs_leave_tests_out() {
    let f = Fixture::new("programs");
    let program = "fn main() {\n    print(\"hi\")\n}\n";
    f.write("app.fc", program);
    let (_, without, _) = f.fastc(".", &["explain-c", "app.fc"]);
    f.write("app.fc", &format!("{program}\ntest \"greets\" {{\n    assert 1 == 1\n}}\n"));
    let (_, with, _) = f.fastc(".", &["explain-c", "app.fc"]);
    assert!(without.contains("hi"), "{without}");
    assert_eq!(without, with);
    // `check` checks them; `run` doesn't need them to be right.
    f.write("app.fc", &format!("{program}\ntest \"broken\" {{\n    assert missing() == 1\n}}\n"));
    let (code, _, err) = f.fastc(".", &["check", "app.fc"]);
    assert_eq!(code, 1);
    assert!(err.contains("`missing` is not a known function"), "{err}");
    let (code, out, _) = f.fastc(".", &["run", "app.fc"]);
    assert_eq!((code, out.as_str()), (0, "hi"));
}

/// Every time, `(0.6 ms)` or `(1.20 s)`, as `(t)`.
fn times(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(" (") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        match tail.find(')') {
            Some(j) if (tail[..j].ends_with(" ms") || tail[..j].ends_with(" s"))
                && tail[..j].split(' ').next().is_some_and(|n| n.parse::<f64>().is_ok()) => {
                out.push_str(" (t)");
                rest = &tail[j + 1..];
            }
            _ => {
                out.push_str(" (");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

#[test]
fn verbose_lists_every_test_with_its_time_and_the_slowest() {
    let f = Fixture::new("verbose");
    f.write("prices.fc", PRICES);
    f.write("add.fc", "fn add(a: int, b: int) -> int = a + b\n\ntest \"adds\" {\n    assert add(1, 2) == 3\n}\n");
    for flag in ["--verbose", "-v"] {
        let (code, out, err) = f.fastc(".", &["test", flag]);
        assert_eq!(code, 1, "{err}");
        let out = times(&out);
        let (body, slowest) = out.rsplit_once("\nslowest: ").expect("a slowest line");
        assert_eq!(body, "\
ok    add.fc:3 adds (t)
FAIL  prices.fc:10 reads whole euros (t)
  panic at prices.fc:11: assert parse_price(\"12\")? == 1200
    left:  120
    right: 1200
FAIL  prices.fc:14 rejects dots (t)
  failed with an error
  error: BadPrice(text: \"1.5\")
    at prices.fc:5
    at prices.fc:15
ok    prices.fc:19 reading past the end panics (t)
FAIL  prices.fc:24 should have panicked (t)
  finished, but should have panicked with \"boom\"");
        let (named, summary) = slowest.split_once('\n').unwrap();
        assert_eq!(summary, "2 passed, 3 failed, in 2 files (…)");
        let named: Vec<&str> = named.split(", ").collect();
        assert_eq!(named.len(), 3, "{named:?}");
        for n in named {
            assert!(n.ends_with(" (t)") && ["add.fc:3 adds", "prices.fc:10 reads whole euros", "prices.fc:14 rejects dots",
                "prices.fc:19 reading past the end panics", "prices.fc:24 should have panicked"].contains(&&n[..n.len() - 4]), "{n}");
        }
    }
    // One test has no slowest line; --json ignores --verbose.
    let (code, out, _) = f.fastc(".", &["test", "-v", "add.fc"]);
    assert_eq!((code, times(&out).as_str()), (0, "ok    add.fc:3 adds (t)\n1 passed, 0 failed, in 1 file (…)"));
    let (_, out, _) = f.fastc(".", &["test", "--json", "--verbose", "add.fc"]);
    assert!(out.starts_with("{\"schema_version\":1,"), "{out}");
}

#[test]
fn a_module_name_selects_its_file() {
    let f = Fixture::new("module");
    f.write("geo/shapes.fc", "fn area(w: int, h: int) -> int = w * h\n\ntest \"area\" {\n    assert area(2, 3) == 6\n}\n");
    f.write("other.fc", "test \"other\" {\n    assert false\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "geo.shapes"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"), "{err}");
    let (code, out, _) = f.fastc(".", &["test", "-v", "geo.shapes"]);
    assert_eq!((code, times(&out).as_str()), (0, "ok    geo/shapes.fc:3 area (t)\n1 passed, 0 failed, in 1 file (…)"));
    let (code, out, err) = f.fastc(".", &["test", "geo.shape"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert_eq!(err, "error: `geo.shape` is not a file, a folder or a module (no geo/shape.fc)\n");
    let (code, _, err) = f.fastc(".", &["test", "geo/missing.fc"]);
    assert_eq!(code, 2);
    assert!(err.starts_with("error: can't read geo/missing.fc:"), "{err}");
}

/// A file named is tested with the project modules it imports, directly or
/// not (ADR 0052 §3), so `fastc test main.fc` can't pass by skipping a
/// module's failing test. std modules and files it doesn't import stay out.
#[test]
fn a_file_is_tested_with_the_modules_it_imports() {
    let f = Fixture::new("imports");
    f.write("fastc.toml", "[package]\nname = \"p\"\nversion = \"0.1.0\"\n");
    f.write("src/main.fc", "import std.time\nimport src.util.{twice}\n\nfn main() {\n    print(twice(21))\n}\n");
    f.write("src/util.fc", "import src.deep.{one}\n\nexport fn twice(x: int) -> int = x * 2 * one()\n\ntest \"twice\" {\n    assert twice(2) == 4\n}\n");
    f.write("src/deep.fc", "export fn one() -> int = 1\n\ntest \"one\" {\n    assert one() == 2\n}\n");
    f.write("src/other.fc", "test \"other\" {\n    assert false\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "src/main.fc"]);
    assert_eq!(code, 1, "{out}\n{err}");
    assert!(out.starts_with("FAIL src/deep.fc:3 one\n"), "{out}");
    assert!(out.ends_with("\n1 passed, 1 failed, in 2 files (…)"), "{out}");
    assert!(!out.contains("other"), "{out}");
    let (code, out, _) = f.fastc("src", &["test", "-v", "--filter", "twice", "main.fc"]);
    assert_eq!((code, times(&out).as_str()), (0, "ok    util.fc:5 twice (t)\n1 passed, 0 failed, in 1 file (…)"));
}

/// ADR 0052 §1's example, read from the document, with the function body
/// it leaves out filled in, passes as written.
#[test]
fn the_adr_example_passes_as_written() {
    let adr = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/adr/0052-tests.md")).unwrap();
    let example = adr.split("```fastc\n").nth(1).unwrap().split("```").next().unwrap();
    let body = "fn parse_price(s: str) -> int fails BadPrice {\n    if s.contains(\"..\") or s.split(\".\").count() > 2 {\n        fail BadPrice(text: s)\n    }\n    (whole, part) = s.split_once(\".\") catch (s, \"00\")\n    return (whole.to_int() catch fail BadPrice(text: s)) * 100 + (part.to_int() catch fail BadPrice(text: s))\n}";
    assert!(example.contains("fn parse_price(s: str) -> int fails BadPrice { … }"), "{example}");
    let f = Fixture::new("adr");
    f.write("prices.fc", &format!("type BadPrice(text: str)\n\n{}", example.replace("fn parse_price(s: str) -> int fails BadPrice { … }", body)));
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!((code, out.as_str()), (0, "4 passed, 0 failed, in 1 file (…)"), "{err}");
}

/// `assert … fails` (ADR 0093 T2): a failure passes, and the report says
/// what happened instead: the value returned, `nothing`, the type of a
/// value that can't be shown, or the error that didn't match.
#[test]
fn assert_fails_reports_what_happened_instead() {
    let f = Fixture::new("fails");
    f.write("queue.fc", r#"type Busy(waiting: int)
type Gone(why: str)
type Token(text: str) without (Log)

fn reserve(n: int) -> int fails Busy | Gone {
    if n > 5 {
        fail Busy(waiting: n)
    }
    if n < 0 {
        fail Gone(why: "negative")
    }
    return n
}

fn close(n: int) fails Busy {
    if n > 0 {
        fail Busy(waiting: n)
    }
}

fn issue(n: int) -> Token fails Busy {
    if n > 5 {
        fail Busy(waiting: n)
    }
    return Token(text: "s3cret")
}

test "fails as expected" {
    assert reserve(9) fails Busy(9)
    assert close(1) fails
    assert issue(6) fails Busy(_)
}

test "returned a value" {
    assert reserve(2) fails, "two is free"
}

test "returned nothing" {
    assert close(0) fails Busy(_)
}

test "returned a secret" {
    assert issue(1) fails
}

test "another error" {
    assert reserve(8) fails Busy(9) | Gone(_)
}
"#);
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL queue.fc:34 returned a value
  panic at queue.fc:35: two is free
    assert reserve(2) fails
    returned: 2
FAIL queue.fc:38 returned nothing
  panic at queue.fc:39: assert close(0) fails Busy(_)
    returned: nothing
FAIL queue.fc:42 returned a secret
  panic at queue.fc:43: assert issue(1) fails
    returned: a value of type Token, which can't be shown
FAIL queue.fc:46 another error
  panic at queue.fc:47: assert reserve(8) fails Busy(9) | Gone(_)
    failed with: Busy(waiting: 8)
1 passed, 4 failed, in 1 file (…)");
    assert!(!out.contains("s3cret"));
    // An error in the message is reported once, though the report holds
    // the message twice.
    f.write("bad.fc", "type Busy(waiting: int)\n\nfn reserve(n: int) -> int fails Busy {\n    if n > 5 {\n        fail Busy(waiting: n)\n    }\n    return n\n}\n\ntest \"bad\" {\n    assert reserve(9) fails Busy(_), \"{nope}\"\n}\n");
    let (code, _, err) = f.fastc(".", &["check", "bad.fc"]);
    assert_eq!(code, 1);
    assert_eq!(err.matches("`nope` is not defined").count(), 1, "{err}");
}

/// Test cases (ADR 0093 T3): each element runs as a test of its own, named
/// by its position and located at its row.
#[test]
fn each_case_is_a_test_of_its_own() {
    let f = Fixture::new("cases");
    f.write("math.fc", r#"fn add(a: int, b: int) -> int = a + b

fn pick(xs: [int], i: int) -> int = xs[i]

test "adds" for (a, b, want) in [
    (1, 2, 3),
    (2, 2, 5),
    (-1, 1, 0),
] {
    assert add(a, b) == want
}

test "picks" for i in [0, 3, 1] {
    assert pick([10, 20], i) > 0
}

test "out of range" for i in [2, 9] panics "out of bounds" {
    print(pick([1], i))
}
"#);
    let (code, out, err) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(out, "\
FAIL math.fc:7 adds [2]
  panic at math.fc:10: assert add(a, b) == want
    left:  4
    right: 5
  case: (2, 2, 5)
FAIL math.fc:13 picks [2]
  panic at math.fc:3: index 3 out of bounds (count 2)
  case: 3
6 passed, 2 failed, in 1 file (…)");
    let (code, out, _) = f.fastc(".", &["test", "--filter", "adds [3]"]);
    assert_eq!((code, out.as_str()), (0, "1 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "--filter", "out of range"]);
    assert_eq!((code, out.as_str()), (0, "2 passed, 0 failed, in 1 file (…)"));
    let (code, out, _) = f.fastc(".", &["test", "-v", "--filter", "out of range"]);
    // `slowest` orders by measured time, so two cases this quick may come
    // in either order.
    let (one, two) = ("math.fc:17 out of range [1] (t)", "math.fc:17 out of range [2] (t)");
    let shown = times(&out);
    assert_eq!(code, 0, "{out}");
    assert!([format!("slowest: {one}, {two}"), format!("slowest: {two}, {one}")].iter()
        .any(|slowest| shown == format!("ok    {one}\nok    {two}\n{slowest}\n2 passed, 0 failed, in 1 file (…)")), "{shown}");
    let (_, out, _) = f.fastc(".", &["test", "--json", "--filter", "adds"]);
    assert!(out.contains("{\"file\":\"math.fc\",\"line\":8,\"name\":\"adds [3]\",\"case\":3,\"result\":\"pass\""), "{out}");
    let (_, out, _) = f.fastc(".", &["symbols", "math.fc", "--json"]);
    assert!(out.contains("{\"name\":\"adds\",\"line\":5,\"panics\":null,\"cases\":3,\"params\":null}"), "{out}");
    assert!(out.contains("{\"name\":\"out of range\",\"line\":17,\"panics\":\"out of bounds\",\"cases\":2,\"params\":null}"), "{out}");
    // A test without cases has no "case" key.
    f.write("plain.fc", "test \"plain\" {\n    assert true\n}\n");
    let (_, out, _) = f.fastc(".", &["test", "--json", "plain.fc"]);
    assert!(out.contains("\"name\":\"plain\",\"result\":\"pass\""), "{out}");
    // `_` and nested tuples bind as in a `for`.
    f.write("forms.fc", "test \"wild\" for _ in [1, 2] {\n    assert true\n}\n\ntest \"nested\" for (a, (b, c)) in [(1, (2, \"x\"))] {\n    assert a + b == 3 and c == \"x\"\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "forms.fc"]);
    assert_eq!((code, out.as_str()), (0, "3 passed, 0 failed, in 1 file (…)"), "{err}");
}

#[test]
fn cases_are_an_array_literal_of_one_type() {
    let f = Fixture::new("badcases");
    let check = |src: &str| {
        f.write("t.fc", src);
        let (code, _, err) = f.fastc(".", &["check", "t.fc"]);
        assert_eq!(code, 1, "{src}");
        err
    };
    let err = check("test \"none\" for x in [] {\n    assert x == 1\n}\n");
    assert!(err.starts_with("error: a test needs at least one case"), "{err}");
    let err = check("fn rows() -> [int] = [1]\n\ntest \"called\" for x in rows() {\n    assert x == 1\n}\n");
    assert!(err.starts_with("error: a test's cases are an array literal written here"), "{err}");
    let err = check("test \"mixed\" for x in [1, \"two\"] {\n    assert x != 0\n}\n");
    assert!(err.contains("expected int, found str"), "{err}");
    let err = check("test \"shape\" for (a, b) in [(1, 2), (3, 4)] {\n    assert a == 1\n}\n");
    assert!(err.contains("`b` is never used"), "{err}");
}

#[test]
fn an_empty_array_in_a_case_takes_its_type_from_the_other_rows() {
    let f = Fixture::new("caserows");
    f.write("rows.fc", "test \"counts\" for (xs, n) in [([1], 1), ([], 0), ([4, 5], 2)] {\n    assert xs.count() == n\n}\n\ntest \"empty first\" for (xs, n) in [([], 0), ([7], 1)] {\n    assert xs.count() == n\n}\n");
    let (code, out, err) = f.fastc(".", &["test", "rows.fc"]);
    assert_eq!((code, out.as_str()), (0, "5 passed, 0 failed, in 1 file (…)"), "{err}");
    let check = |src: &str| {
        f.write("t.fc", src);
        let (code, _, err) = f.fastc(".", &["check", "t.fc"]);
        assert_eq!(code, 1, "{src}");
        err
    };
    // No row says what the array holds: one error for each `[]`.
    let err = check("test \"unknown\" for (xs, n) in [([], 0), ([], 1)] {\n    assert xs.count() == n\n}\n");
    assert_eq!(err.matches("error: can't tell the element type of `[]`").count(), 2, "{err}");
    assert!(err.contains("t.fc:1:33"), "{err}");
    assert!(err.contains("t.fc:1:42"), "{err}");
    // The first row that says it wins, and a later row that disagrees is
    // refused where it does.
    let err = check("test \"clash\" for (xs, n) in [([], 0), ([1], 1), ([\"a\"], 2)] {\n    assert xs.count() == n\n}\n");
    assert_eq!(err.matches("error: ").count(), 1, "{err}");
    assert!(err.contains("expected int, found str"), "{err}");
    assert!(err.contains("t.fc:1:51"), "{err}");
}

/// FastBio-style nested opaque records. A failure assertion must not require
/// the successful array to be printable or reveal its hidden contents.
#[test]
fn assert_fails_with_nested_opaque_records() {
    let f = Fixture::new("nested-opaque-fails");
    f.write("dna.fc", r#"export type Dna(bases: str) opaque without(Show, Log)
export type Record(name: str, sequence: Dna)
export type InvalidBase(at: int)

export fn records(valid: bool) -> [Record] fails InvalidBase {
    if not valid {
        fail InvalidBase(at: 0)
    }
    [Record(name: "chr1", sequence: Dna(bases: "hidden-sequence-marker"))]
}
"#);
    f.write("check.fc", r#"import dna.{records, InvalidBase}

test "invalid sequence" {
    assert records(false) fails InvalidBase(0)
}

test "unexpected success" {
    assert records(true) fails
}
"#);
    let (code, out, err) = f.fastc(".", &["test", "check.fc"]);
    assert_eq!(code, 1, "stdout: {out}\nstderr: {err}");
    assert!(out.contains("1 passed, 1 failed"), "{out}\n{err}");
    assert!(out.contains("returned: a value of type"), "{out}");
    assert!(out.contains("can't be shown"), "{out}");
    assert!(!out.contains("hidden-sequence-marker"), "{out}");
}

/// `assert … fails` with errors of another module's opaque types: the type
/// alone matches one (`Bad(_)` is refused, naming `Bad`); and when the call
/// fails with another error of a set, the report shows that error, or names
/// its type when it can't be shown or isn't `Log`, each member on its own.
#[test]
fn assert_fails_with_opaque_errors_and_error_sets() {
    let f = Fixture::new("opaque");
    f.write("errs.fc", r#"export type Bad(code: int) sealed opaque
export type Plain(code: int)
type Unlogged(text: str) without (Log)

export fn check(n: int) -> int fails Bad | Plain | Unlogged {
    if n < 0 {
        fail Bad(code: n)
    }
    if n == 0 {
        fail Plain(code: 0)
    }
    if n > 100 {
        fail Unlogged(text: "s3cret")
    }
    n
}
"#);
    f.write("errs_test.fc", r#"import errs.{Bad, Plain, check}

test "passes" {
    assert check(-1) fails Bad
    assert check(0) fails Plain(0)
    assert check(101) fails
}

test "opaque" {
    assert check(0) fails Bad
}

test "shown" {
    assert check(-1) fails Plain(_)
}

test "unlogged" {
    assert check(101) fails Bad | Plain(_)
}
"#);
    let (code, out, err) = f.fastc(".", &["test", "."]);
    assert_eq!(code, 1, "{err}");
    // A program of several modules names its files by their full paths.
    let out = out.replace(&format!("{}/", f.0.display()), "");
    assert_eq!(out, "\
FAIL errs_test.fc:9 opaque
  panic at errs_test.fc:10: assert check(0) fails Bad
    failed with: Plain(code: 0)
FAIL errs_test.fc:13 shown
  panic at errs_test.fc:14: assert check(-1) fails Plain(_)
    failed with: a value of type Bad, which can't be shown
FAIL errs_test.fc:17 unlogged
  panic at errs_test.fc:18: assert check(101) fails Bad | Plain(_)
    failed with: a value of type Unlogged, which can't be shown
1 passed, 3 failed, in 1 file (…)");
    assert!(!out.contains("s3cret") && !err.contains("s3cret"), "{out}{err}");
    f.write("pattern_test.fc", "import errs.{Bad, check}\n\ntest \"fields\" {\n    assert check(-1) fails Bad(_)\n}\n");
    let (code, _, err) = f.fastc(".", &["check", "pattern_test.fc"]);
    assert_eq!(code, 1);
    assert!(err.contains("error: Bad is opaque, so its fields are matched only in its own module"), "{err}");
    assert!(err.contains("help: match the type alone: `Bad`"), "{err}");
}

/// An error leaving a test or `main` is written out in the report only
/// when its type is Show and Log; otherwise the report names its type,
/// as `assert … fails` does. Other members of the same set are written
/// out as before.
#[test]
fn an_error_leaving_a_test_or_main_is_named_when_it_cant_be_shown() {
    let f = Fixture::new("unshown");
    f.write("errs.fc", r#"export type Bad(code: int) sealed opaque
export type Plain(code: int)
export type Unlogged(text: str) without (Log)
export type Unshown(text: str) without (Show)
export type Viewer(id: int)
export type Profile(id: int, email: str) json(visible: [email: owner])

fn owner(v: Viewer, p: Profile) -> bool = v.id == p.id

export fn check(n: int) -> int fails Bad | Plain | Unlogged | Unshown | Profile {
    if n == 1 { fail Bad(code: n) }
    if n == 2 { fail Plain(code: 2) }
    if n == 3 { fail Unlogged(text: "hidden-text") }
    if n == 4 { fail Unshown(text: "hidden-text") }
    if n == 5 { fail Profile(id: 5, email: "hidden-text") }
    n
}
"#);
    f.write("errs_test.fc", r#"import errs.{check}

test "opaque" {
    check(1)?
}

test "plain" {
    check(2)?
}

test "unlogged" {
    check(3)?
}

test "unshown" {
    check(4)?
}

test "visible" {
    check(5)?
}
"#);
    f.write("lone_test.fc", r#"type Unlogged(text: str) without (Log)

fn open(name: str) -> int fails Unlogged {
    if name == "" {
        fail Unlogged(text: "hidden-text")
    }
    name.count()
}

test "lone" {
    open("")?
}
"#);
    let named = |t: &str| format!("error: a value of type {t}, which can't be shown");
    for mode in [&["test", "."][..], &["test", ".", "--release"]] {
        let (code, out, err) = f.fastc(".", mode);
        assert_eq!(code, 1, "{mode:?}: {out}{err}");
        assert!(out.contains("0 passed, 6 failed, in 2 files"), "{mode:?}: {out}");
        for t in ["Bad", "Unlogged", "Unshown", "Profile"] {
            assert!(out.contains(&named(t)), "{mode:?}: {out}");
        }
        assert_eq!(out.matches(&named("Unlogged")).count(), 2, "{mode:?}: {out}");
        assert!(out.contains("error: Plain(code: 2)"), "{mode:?}: {out}");
        assert!(!out.contains("hidden-text") && !err.contains("hidden-text"), "{mode:?}: {out}{err}");
    }
    // `main`, built with the module it imports.
    for (n, report) in [(1, named("Bad")), (2, "error: Plain(code: 2)".to_string()), (3, named("Unlogged")),
        (4, named("Unshown")), (5, named("Profile"))] {
        f.write("main.fc", &format!("import errs.{{check, Bad, Plain, Unlogged, Unshown, Profile}}\n\n\
            fn main() fails Bad | Plain | Unlogged | Unshown | Profile {{\n    print(check({n})?)\n}}\n"));
        for mode in [&["run", "main.fc"][..], &["run", "--debug", "main.fc"]] {
            let (code, out, err) = f.fastc(".", mode);
            assert_eq!(code, 1, "{mode:?} {n}: {out}{err}");
            assert_eq!(err.lines().next(), Some(report.as_str()), "{mode:?} {n}: {err}");
            assert!(!err.contains("hidden-text"), "{mode:?} {n}: {err}");
        }
    }
}

/// An `assert` in a test may read a part of a record that isn't written
/// in logs; a value that isn't written in logs itself is still refused.
#[test]
fn assert_reads_parts_of_records_left_out_of_logs() {
    let dir = std::env::temp_dir().join(format!("fastc-assert-parts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let head = "import std.auth.{new_key}\nimport std.secret.{Secret}\n\ntype V(id: int)\n\ntype A(id: int, balance: int) json(visible: [balance: mine])\n\ntype K(key: Secret[[byte]])\n\nfn mine(v: V, a: A) -> bool = v.id == a.id\n\n";
    let run = |body: &str| {
        std::fs::write(dir.join("t.fc"), format!("{head}{body}")).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).args(["test", "t.fc"]).output().unwrap();
        (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
    };
    let (ok, text) = run("test \"parts\" {\n    a = A(1, 5)\n    assert a.balance == 5\n    assert a.balance == 6\n}\n");
    assert!(!ok && text.contains("left:  5") && text.contains("right: 6"), "{text}");
    let (ok, text) = run("test \"key\" {\n    k = K(new_key())\n    panic(\"{k.key}\")\n}\n");
    assert!(!ok && text.contains("isn't written in logs"), "{text}");
    // A side that holds a call is bound to a name first; the rule is the same.
    let (ok, text) = run("fn load() -> A = A(1, 5)\n\nfn check() {\n    assert load().balance == 5\n}\n\ntest \"call\" {\n    check()\n}\n");
    assert!(!ok && text.contains("`load().balance` is read out of A"), "{text}");
    let (ok, text) = run("type Pw(value: str) without(Log)\n\nfn pw() -> Pw = Pw(\"hunter2\")\n\ntest \"call\" {\n    assert pw().value == \"zz\"\n}\n");
    assert!(!ok && text.contains("Pw is declared `without(Log)`") && !text.contains("left:"), "{text}");
    let (ok, text) = run("fn load() -> A = A(1, 5)\n\ntest \"call\" {\n    assert load().balance == 5\n}\n");
    assert!(ok, "{text}");
    // `.reveal()` is the named step itself.
    let (ok, text) = run("import std.secret.{reveal}\n\ntype Keyed(s: Secret[str])\n\nfn k() -> Keyed = Keyed(Secret(\"k\"))\n\nfn check() {\n    s = Secret(\"k\")\n    assert s.reveal() == \"k\"\n    assert reveal(s) == \"k\"\n    assert k().s.reveal() == \"k\"\n}\n\ntest \"revealed\" {\n    check()\n    assert k().s.reveal() == \"k\"\n}\n");
    assert!(ok, "{text}");
    // Also with a variable of the name the side had once.
    let (ok, text) = run("type Pw(value: str) without(Log)\n\nfn pw() -> Pw = Pw(\"hunter2\")\n\ntest \"named\" {\n    mut _assert_left = \"\"\n    _assert_left = \"a\"\n    assert pw().value == \"zz\"\n    assert _assert_left == \"a\"\n}\n");
    assert!(!ok && text.contains("Pw is declared `without(Log)`") && !text.contains("left:"), "{text}");
    // Test output is kept by CI: a type that says it stays out of logs does.
    let (ok, text) = run("type Pw(value: str) without(Log)\n\ntest \"declared\" {\n    p = Pw(\"hunter2\")\n    assert p.value == \"zz\"\n}\n");
    assert!(!ok && text.contains("Pw is declared `without(Log)`") && !text.contains("left:"), "{text}");
    let (ok, text) = run("fn __test_7(a: A) {\n    assert a.balance == 5\n}\n\ntest \"named like one\" {\n    __test_7(A(1, 5))\n}\n");
    assert!(!ok && text.contains("takes nothing out of it"), "{text}");
    let (ok, text) = run("fn check(a: A) {\n    assert a.balance == 5\n}\n\ntest \"outside\" {\n    check(A(1, 5))\n}\n");
    assert!(!ok && text.contains("so a panic's or an `assert`'s message takes nothing out of it"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `assert x == none` shows what it found, and names the type of a value
/// that can't be shown or came from a secret (ADR 0133).
#[test]
fn assert_against_none() {
    let f = Fixture::new("against-none");
    f.write("none.fc", r#"import std.secret.{Secret}

type Op(run: fn(int) -> int)

test "found" {
    assert "41".to_int() == none
}

test "absent" {
    assert "x".to_int() != none, "a number"
}

test "function" {
    op: Op? = Op(run: x => x + 1)
    assert op == none
}

test "secret" {
    assert none == Secret("4111").reveal().to_int()
}
"#);
    let (code, out, _) = f.fastc(".", &["test"]);
    assert_eq!(code, 1, "{out}");
    for part in ["left:  41\n    right: none", "a number\n    assert \"x\".to_int() != none\n    left:  none\n    right: none",
        "left:  a value of type Op?, which can't be shown\n    right: none", "left:  none\n    right: a secret value, which can't be shown"] {
        assert!(out.contains(part), "{part}\n---\n{out}");
    }
    assert!(!out.contains("right: 4111"), "{out}");
}
