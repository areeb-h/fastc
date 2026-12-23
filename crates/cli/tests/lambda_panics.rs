//! A panic inside a lambda's body is reported at the body's line, however
//! the lambda is compiled: stored and called, specialized into the
//! function it is passed to (in its own file or another), run by `map`,
//! or called through a table.
use std::fs;
use std::process::Command;

fn panic_line(name: &str, source: &str) -> String {
    let d = std::env::temp_dir().join(format!("fastc-lambda-panics-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let src = d.join("app.fc");
    fs::write(&src, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("run").arg(&src).env("FASTC_CACHE", d.join("cache")).output().unwrap();
    let _ = fs::remove_dir_all(&d);
    assert_eq!(out.status.code(), Some(101), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    err.lines().find(|l| l.starts_with("panic at ")).unwrap_or_else(|| panic!("{name}: {err}")).to_string()
}

#[test]
fn a_panic_in_a_lambda_names_the_lambdas_line() {
    let cases = [
        ("stored", "fn main() {\n    xs = [1, 2]\n    f = (i: int) => xs[i]\n    print(f(0))\n    print(f(5))\n}\n", 3),
        ("passed", "fn apply(f: fn(int) -> int, x: int) -> int = f(x)\nfn main() {\n    ys = [3]\n    print(apply(i => ys[i], 2))\n}\n", 4),
        ("mapped", "fn main() {\n    xs = [1, 2, 3]\n    ys = xs.map(x =>\n        xs[x + 5])\n    print(ys)\n}\n", 4),
        ("table", "fn main() {\n    xs = [1, 2]\n    fs = [(i: int) => xs[i] * 2,\n        (i: int) => xs[i + 7]]\n    f = fs[0]\n    g = fs[1]\n    print(f(1))\n    print(g(0))\n}\n", 4),
        ("it", "fn main() {\n    xs = [1, 2]\n    print(xs.map(\n        xs[it + 3]))\n}\n", 4),
    ];
    for (name, source, line) in cases {
        let got = panic_line(name, source);
        assert!(got.contains(&format!("app.fc:{line}: index")), "{name}: {got}");
    }
}

/// A lambda specialized into a function of another file names its own
/// file and line; one written in that file names that file's.
#[test]
fn a_panic_in_a_lambda_names_the_file_it_is_written_in() {
    let d = std::env::temp_dir().join(format!("fastc-lambda-panics-modules-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("data.fc"), "export fn twice(x: int, f: fn(int) -> int) -> int = f(f(x))\nexport fn each(xs: [int]) -> [int] = xs.map(x => xs[x])\n").unwrap();
    let run = |main: &str| {
        fs::write(d.join("main.fc"), main).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("run").arg(d.join("main.fc")).env("FASTC_CACHE", d.join("cache")).output().unwrap();
        assert_eq!(out.status.code(), Some(101), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let err = run("import data\nfn main() {\n    ys = [0, 1]\n    print(data.twice(1, i => ys[i]))\n    print(data.twice(1, i =>\n        ys[i + 4]))\n}\n");
    assert!(err.contains("main.fc:6: index 5"), "{err}");
    let err = run("import data\nfn main() {\n    print(data.each([0, 5]))\n}\n");
    assert!(err.contains("data.fc:2: index 5"), "{err}");
    let _ = fs::remove_dir_all(&d);
}
