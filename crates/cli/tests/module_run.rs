use std::{fs, process::Command};

#[test]
fn run_module_graph_and_invalidate_dependency() {
    let root = std::env::temp_dir().join(format!("fastc-module-run-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import math\nfn main() { print(math.value()) }\n").unwrap();
    let dependency = root.join("math.fc");
    for (source, expected) in [
        ("export fn value() -> int = 42\n", "42\n"),
        ("export fn value() -> int = 43\n", "43\n"),
    ] {
        fs::write(&dependency, source).unwrap();
        for _ in 0..2 {
            let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
                .args(["run-modules", root.to_str().unwrap(), "main.fc"])
                .env("FASTC_CACHE", root.join("cache"))
                .env("FASTC_STRICT", "1")
                .output().unwrap();
            assert!(output.status.success(), "{:?}", output);
            assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
        }
    }
    fs::write(&dependency, "fn value() -> int = 43\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .args(["run-modules", root.to_str().unwrap(), "main.fc"])
        .env("FASTC_CACHE", root.join("cache"))
        .output().unwrap();
    assert!(!output.status.success());
    fs::remove_dir_all(root).unwrap();
}
