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
        ("json", "import std.json\n\nfn main() {\n    print(json.encode(1.5d))\n}\n", "Encode"),
        ("decode", "import std.json\n\ntype P(a: decimal[4, 2])\n\nfn main() {\n    p: P = json.decode(\"1\") catch P(1)\n    print(p)\n}\n", "Decode"),
        ("bind", "import std.sql.{SqlError}\nimport std.sqlite.{open}\n\nfn main() fails SqlError {\n    db = open(\":memory:\")?\n    a = 1.5d\n    db.run(sql { select $a })?\n}\n", "a `sql` block doesn't bind"),
        ("extern", "extern \"math.h\" {\n    fn sqrt(x: decimal[4, 2]) -> c_double\n}\n\nfn main() {\n    print(1)\n}\n", "can't cross into C"),
        ("layout", "type H(a: decimal[4, 2]) layout(c)\n\nfn main() {\n    print(H(1))\n}\n", "its bytes aren't fixed yet"),
    ] {
        let (ok, out) = run(name, &["check"], src);
        assert!(!ok && out.contains(message), "{name}: {out}");
    }
}
