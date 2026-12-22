//! Format specs in string holes: `0` before the width fills a number with
//! zeros after its sign, and is refused on anything but a number or after
//! an alignment. A width or precision is at most 65535.
use std::fs;
use std::process::Command;

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-format-specs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn fastc(d: &Dir, cmd: &str, source: &str) -> std::process::Output {
    let src = d.0.join("app.fc");
    fs::write(&src, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_fastc")).arg(cmd).arg(&src).env("FASTC_CACHE", d.0.join("cache")).output().unwrap()
}

#[test]
fn zero_fills_numbers_after_the_sign() {
    let d = dir("run");
    let out = fastc(&d, "run", r#"fn main() {
    n = 7
    m = -42
    b: byte = 9
    small: i32 = -5
    x = 3.14159
    print("{n:06}|{m:06}|{m:02}|{b:03}|{small:04}|{123456:03}|")
    print("{x:08.2}|{-2.5:07}|{1.0 / 0.0:06}|{n:0}|{n:00}|")
    print("{n:6}|{n:<6}|{n:^6}|{m:>6}|")
}
"#);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "000007|-00042|-42|009|-005|123456|\n00003.14|-0002.5|   inf|7|7|\n     7|7     |  7   |   -42|\n"
    );
}

#[test]
fn zero_padding_is_refused_on_other_types() {
    let d = dir("types");
    for (hole, ty) in [("{s:06}", "str"), ("{true:05}", "bool"), ("{[1]:03}", "[int]")] {
        let out = fastc(&d, "check", &format!("fn main() {{\n    s = \"ab\"\n    print(\"{{s}}{hole}\")\n}}\n"));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{hole}: {err}");
        assert!(err.contains(&format!("zero padding like `:06` applies to numbers, not {ty}")), "{hole}: {err}");
        assert!(err.contains("pad with spaces instead"), "{hole}: {err}");
    }
}

#[test]
fn a_zero_after_an_alignment_is_refused() {
    let d = dir("align");
    for spec in ["<06", "^06", ">00", "0>6", "0<6"] {
        let out = fastc(&d, "check", &format!("fn main() {{\n    n = 7\n    print(\"{{n:{spec}}}\")\n}}\n"));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{spec}: {err}");
        assert!(err.contains(&format!("invalid format spec `:{spec}`")), "{spec}: {err}");
        assert!(err.contains("[<>^ or 0][width][.precision]"), "{spec}: {err}");
    }
}

#[test]
fn a_width_or_precision_is_at_most_65535() {
    let d = dir("bound");
    for spec in [".65536", "65536", ">70000", "06553600", ".3000000000", "99999999999999999999", ".99999999999999999999"] {
        let out = fastc(&d, "check", &format!("fn main() {{\n    x = 1.5\n    print(\"{{x:{spec}}}\")\n}}\n"));
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{spec}: {err}");
        assert!(err.contains("a format width or precision is at most 65535"), "{spec}: {err}");
    }
    let out = fastc(&d, "run", "fn main() {\n    x = 1.5\n    s = \"{x:65535.65535}\"\n    print(\"{s.count()}\")\n}\n");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "65537\n");
}
