//! Module constants (ADR 0116) at their limits: a long chain of constants
//! is computed in order without a deeper stack, written in either order;
//! a long cycle is reported as one; text written in place by constants is
//! bounded; the smallest int compiles under every C compiler; and a
//! constant can't share a name with a case in another module's view.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("fastc-constant-limits-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

fn fastc(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_fastc"));
    c.args(args).current_dir(dir).env("FASTC_CACHE", dir.join("cache"));
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn a_long_chain_of_deep_constants_is_computed() {
    let d = dir("deep");
    // Each constant nests the next five parentheses deep, with long sums.
    let wrap = |x: String| format!("{}{x}{}{}", "(".repeat(5), format!("{})", "+0".repeat(63)).repeat(5), "+0".repeat(63));
    let mut src = String::new();
    for i in 0..70 {
        src += &format!("const C{i} = {}\n", wrap(format!("C{}", i + 1)));
    }
    src += "const C70 = 1\nfn main() {\n    print(C0)\n}\n";
    std::fs::write(d.0.join("deep.fc"), src).unwrap();
    let o = fastc(&d.0, &["run", "deep.fc"], &[]);
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "1\n");
}

#[test]
fn a_chain_is_computed_in_either_order() {
    let d = dir("order");
    let mut src = String::new();
    for i in (1..=600).rev() {
        src += &format!("const C{i} = C{} + 1\n", i - 1);
    }
    src += "const C0 = 0\nfn main() {\n    print(C600)\n}\n";
    std::fs::write(d.0.join("order.fc"), src).unwrap();
    let o = fastc(&d.0, &["run", "order.fc"], &[]);
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(String::from_utf8_lossy(&o.stdout), "600\n");
}

#[test]
fn a_long_cycle_is_reported_as_one() {
    let d = dir("cycle");
    let mut src = String::new();
    for i in 0..1000 {
        src += &format!("const C{i} = C{} + 1\n", i + 1);
    }
    src += "const C1000 = C0\nfn main() {\n    print(C0)\n}\n";
    std::fs::write(d.0.join("cycle.fc"), src).unwrap();
    let o = fastc(&d.0, &["check", "cycle.fc"], &[]);
    assert!(!o.status.success());
    let t = text(&o);
    assert_eq!(t.matches("error:").count(), 1, "{t}");
    assert!(t.contains("constant `C0` depends on itself"), "{t}");
}

#[test]
fn text_written_in_place_is_bounded() {
    let d = dir("text");
    let mut src = format!("const S = \"{}\"\nfn f(a: str) -> int = a.count()\nfn main() {{\n    mut n = 0\n", "x".repeat(100_000));
    for _ in 0..200 {
        src += "    n = n + f(S)\n";
    }
    src += "    print(n)\n}\n";
    std::fs::write(d.0.join("text.fc"), src).unwrap();
    let o = fastc(&d.0, &["check", "text.fc"], &[]);
    assert!(!o.status.success());
    let t = text(&o);
    assert_eq!(t.matches("error:").count(), 1, "{t}");
    assert!(t.contains("constants write more than 16 MiB of text in place by here"), "{t}");
}

#[test]
fn the_smallest_int_compiles_under_every_c_compiler() {
    let d = dir("min");
    let src = "const MIN = -9223372036854775807 - 1\nfn main() {\n    mut x = 5\n    x = x + 0\n    print(x < MIN, MIN < x, MIN)\n}\n";
    std::fs::write(d.0.join("min.fc"), src).unwrap();
    for cc in ["gcc", "clang"] {
        if Command::new(cc).arg("--version").output().is_err() {
            continue;
        }
        let o = fastc(&d.0, &["run", "min.fc"], &[("CC", cc), ("FASTC_STRICT", "1")]);
        assert!(o.status.success(), "{cc}: {}", text(&o));
        assert_eq!(String::from_utf8_lossy(&o.stdout), "false true -9223372036854775808\n", "{cc}");
    }
}

#[test]
fn a_constant_cant_share_a_name_with_a_case() {
    let d = dir("case");
    std::fs::write(d.0.join("colors.fc"), "export type C = Red | Blue\nexport const Red = 1\nexport fn which() -> C = Blue\n").unwrap();
    std::fs::write(d.0.join("main.fc"), "import colors\n\nfn main() {\n    print(colors.which())\n}\n").unwrap();
    let o = fastc(&d.0, &["check", "main.fc"], &[]);
    assert!(!o.status.success());
    assert!(text(&o).contains("`Red` is both a case of `C` and a constant"), "{}", text(&o));
}
