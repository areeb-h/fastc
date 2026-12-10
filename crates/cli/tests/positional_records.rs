use std::{fs, process::Command};

#[test]
fn positional_constructors() {
    let root = std::env::temp_dir().join(format!("fastc-positional-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let path = root.join("main.fc");
    for (source, valid) in [
        ("type Pair(a: int, b: str)\nfn main() { print(Pair(1, \"x\") == Pair(b: \"x\", a: 1)) }", true),
        ("type Shape = Circle(r: int) | Dot\nfn main() { print(Circle(2) == Circle(r: 2)) }", true),
        ("type Pair(a: int, b: str)\nfn main() { print(Pair(1)) }", false),
        ("type Pair(a: int, b: str)\nfn main() { print(Pair(1, b: \"x\")) }", false),
        ("type Pair(a: int, b: str)\nfn main() { print(Pair(\"x\", 1)) }", false),
        ("type Pair(a: int, b: str)\nfn main() { print(Pair(1, \"x\", 2)) }", false),
    ] {
        fs::write(&path, source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .arg(if valid { "run" } else { "check" }).arg(&path)
            .env("FASTC_CACHE", root.join("cache")).output().unwrap();
        assert_eq!(output.status.success(), valid, "{source}: {output:?}");
        if valid { assert_eq!(output.stdout, b"true\n"); }
    }
    fs::remove_dir_all(root).unwrap();
}
