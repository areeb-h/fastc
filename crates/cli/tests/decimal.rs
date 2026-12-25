//! Exact decimals (ADR 0086) against an independent implementation:
//! Python's `decimal`, through scripts/decimal-differential.py.

use std::path::Path;
use std::process::Command;

#[test]
fn results_equal_pythons_decimal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let run = Command::new("python3").arg("-I").arg(root.join("scripts/decimal-differential.py"))
        .args(["--fastc", env!("CARGO_BIN_EXE_fastc"), "--programs", "4", "--cases", "25"])
        .output().expect("python3 runs the comparison");
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && out.starts_with("ok: "), "{out}{}", String::from_utf8_lossy(&run.stderr));
}

fn run(name: &str, args: &[&str], src: &str) -> (bool, String) {
    let dir = std::env::temp_dir().join(format!("fastc-decimal-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.fc"), src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).arg("app.fc").current_dir(&dir)
        .env("FASTC_LOG_FORMAT", "json").output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

/// A property's decimals reach both ends of their type and never leave
/// it, for small, 128-bit and all-fraction types.
#[test]
fn properties_generate_decimals() {
    let (ok, out) = run("held", &["test"], "type Pay(net: decimal[18, 2], fee: decimal[3, 3]?)\n\n\
        test \"in range\" (a: decimal[4, 2], b: decimal[38, 6], c: decimal[5, 5], pays: [Pay]) {\n    \
        assert \"{a}\".to_decimal(4, 2) == a.checked_fit(4, 2)\n    assert b <= b.abs()\n    assert c < 1\n    assert c > -1\n    \
        assert pays.map(p => p.net).sum() - pays.map(p => p.net).sum() == 0\n}\n");
    assert!(ok && out.contains("1 passed"), "{out}");
    for bound in ["a < 99.99", "a > -99.99", "a != 0.01"] {
        let (ok, out) = run("edge", &["test", "--inputs", "1000"], &format!("test \"edge\" (a: decimal[4, 2]) {{\n    assert {bound}\n}}\n"));
        assert!(!ok && out.contains("input: a = "), "{bound} never failed: {out}");
    }
}

/// A log field is the decimal's exact text, and a failed `assert` shows
/// both values.
#[test]
fn logs_and_asserts_show_decimals() {
    let (ok, out) = run("log", &["run"], "import std.log\n\nfn main() {\n    due = 1234567890123456.70d\n    log.info(\"due {due}\")\n    assert due == 0.1d\n}\n");
    assert!(!ok && out.contains(r#""due":"1234567890123456.70""#) && out.contains("left:  1234567890123456.70") && out.contains("right: 0.1"), "{out}");
}

/// Where exact values would be lost or aren't supported yet, a decimal is
/// a compile error, never a float.
#[test]
fn unsupported_places_are_refused() {
    for (name, src, message) in [
        ("row", "import std.sql.{SqlError}\nimport std.sqlite.{all, open}\n\ntype R(a: decimal[4, 2])\n\nfn main() fails SqlError {\n    db = open(\":memory:\")?\n    rows: [R] = all(db, sql { select 1 as a })?\n    print(rows)\n}\n", "which no column holds"),
        ("bind", "import std.sql.{SqlError}\nimport std.sqlite.{open}\n\nfn main() fails SqlError {\n    db = open(\":memory:\")?\n    a = 1.5d\n    db.run(sql { select $a })?\n}\n", "a `sql` block doesn't bind"),
        ("extern", "extern \"math.h\" {\n    fn sqrt(x: decimal[4, 2]) -> c_double\n}\n\nfn main() {\n    print(1)\n}\n", "can't cross into C"),
        ("layout", "type H(a: decimal[4, 2]) layout(c)\n\nfn main() {\n    print(H(1))\n}\n", "its bytes aren't fixed yet"),
    ] {
        let (ok, out) = run(name, &["check"], src);
        assert!(!ok && out.contains(message), "{name}: {out}");
    }
}

/// What std.json writes for any decimal, it reads back as the same value,
/// inside records, arrays, maps and optionals.
#[test]
fn json_gives_back_every_decimal() {
    let (ok, out) = run("round-trip", &["test", "--inputs", "2000"], "import std.json.{decode, encode}\n\ntype Pay(net: decimal[18, 2], fee: decimal[3, 3]?, wide: decimal[38, 19], all: {str: [decimal[38, 0]]})\n\n\
        test \"round trip\" (p: Pay, small: decimal[38, 38]) {\n    back: Pay = decode(encode(p))?\n    assert back == p\n    \
        one: decimal[38, 38] = decode(encode(small))?\n    assert one == small\n}\n");
    assert!(ok && out.contains("1 passed"), "{out}");
}

/// JSON numbers in every form, against Python's `decimal`: the same value,
/// or refused exactly when the type can't hold it.
#[test]
fn json_numbers_are_read_exactly() {
    let script = r##"
import decimal, json, random
decimal.getcontext().prec = 2000
r = random.Random(20)
texts, want = [], []
for _ in range(4000):
    t = "-" * r.randint(0, 1) + str(r.choice([0, r.randrange(10), r.randrange(10 ** r.randint(1, 30))]))
    if r.random() < .6: t += "." + "".join(r.choice("0001234569") for _ in range(r.randint(1, 25)))
    if r.random() < .6: t += r.choice("eE") + r.choice(["", "+", "-"]) + str(r.randrange(r.choice([4, 45])))
    v = decimal.Decimal(t)
    q = v.quantize(decimal.Decimal("1e-8"))
    texts.append(t)
    want.append(f"{abs(q) if q == 0 else q:f}" if q == v and abs(v) < 10 ** 14 else "none")
print("import std.json.{decode}\n\nfn main() {")
print('    texts = """' + " ".join(texts) + '""".split(" ")')
print('    for t in texts {\n        d: decimal[22, 8]? = read(t)\n        if let v = d {\n            print(v)\n        } else {\n            print("none")\n        }\n    }\n}\n')
print("fn read(t: str) -> decimal[22, 8]? {\n    v: decimal[22, 8] = decode(t) catch return none\n    v\n}")
print("#WANT")
print("\n".join(want))
"##;
    let made = Command::new("python3").args(["-I", "-c", script]).output().expect("python3 writes the cases");
    let made = String::from_utf8(made.stdout).unwrap();
    let (src, want) = made.split_once("#WANT\n").expect("cases");
    let (ok, out) = run("numbers", &["run"], src);
    assert!(ok, "{out}");
    let (got, want): (Vec<&str>, Vec<&str>) = (out.lines().collect(), want.lines().collect());
    assert_eq!(got.len(), want.len());
    let refused = want.iter().filter(|w| **w == "none").count();
    assert!(refused > 500 && refused < 3500, "a lopsided sample: {refused}");
    for (i, (g, w)) in got.iter().zip(&want).enumerate() {
        assert_eq!(g, w, "case {i}");
    }
}
