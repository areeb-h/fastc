use std::{fs, process::Command};

#[test]
fn run_module_graph_and_invalidate_dependency() {
    let root = std::env::temp_dir().join(format!("fastc-module-run-{}", std::process::id()));
    // A directory left by an earlier run with the same process ID (one
    // that failed before its cleanup) would hold another run's cache.
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import math\nfn main() { print(math.value()) }\n").unwrap();
    let dependency = root.join("math.fc");
    for (source, expected) in [
        ("export fn value() -> int = 42\n", "42\n"),
        ("export fn value() -> int = 43\n", "43\n"),
    ] {
        fs::write(&dependency, source).unwrap();
        for automatic in [false, true] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_fastc"));
            if automatic {
                command.arg("run").arg(root.join("main.fc"));
            } else {
                command.args(["run-modules", root.to_str().unwrap(), "main.fc"]);
            }
            let output = command
                .env("FASTC_CACHE", root.join("cache"))
                .env("FASTC_STRICT", "1")
                .output().unwrap();
            assert!(output.status.success(), "{:?}", output);
            assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
        }
    }
    #[cfg(unix)]
    {
        let entries: Vec<_> = fs::read_dir(root.join("cache/module-c-v1")).unwrap()
            .map(|entry| entry.unwrap().path()).filter(|p| p.is_dir()).collect();
        assert_eq!(entries.len(), 2, "automatic and explicit runs must share graph artifacts");
        let clean = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .arg("explain-c").arg(root.join("main.fc")).output().unwrap();
        assert!(clean.status.success());
        assert!(entries.iter().any(|p| fs::read(p.join("artifact")).unwrap() == clean.stdout));
    }
    for command in ["check", "explain-c"] {
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .arg(command).arg(root.join("main.fc"))
            .output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        if command == "explain-c" {
            // C names carry the module's path in the project, not where
            // the project is.
            let encoded: String = b"./math.fc".iter().map(|b| format!("{b:02x}")).collect();
            assert!(String::from_utf8(output.stdout).unwrap()
                .contains(&format!("fcmod_{encoded}_value_fn")));
        }
    }
    let binary = root.join("app");
    let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .arg("build").arg(root.join("main.fc")).arg("-o").arg(&binary)
        .env("FASTC_CACHE", root.join("cache"))
        .env("FASTC_STRICT", "1")
        .output().unwrap();
    assert!(output.status.success(), "{:?}", output);
    assert_eq!(Command::new(&binary).output().unwrap().stdout, b"43\n");
    fs::write(&dependency, "fn value() -> int = 43\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .args(["run-modules", root.to_str().unwrap(), "main.fc"])
        .env("FASTC_CACHE", root.join("cache"))
        .output().unwrap();
    assert!(!output.status.success());
    for command in ["check", "explain-c", "run"] {
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .arg(command).arg(root.join("main.fc"))
            .env("FASTC_CACHE", root.join("cache"))
            .output().unwrap();
        assert!(!output.status.success(), "{command} accepted a private function");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn runtime_failure_names_dependency_source() {
    let root = std::env::temp_dir().join(format!("fastc-module-source-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import math\nfn main() { print(math.square(9223372036854775807)) }\n").unwrap();
    fs::write(root.join("math.fc"), "\nexport fn square(n: int) -> int = n * n\n").unwrap();
    for debug in [false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fastc"));
        command.arg("run");
        if debug { command.arg("--debug"); }
        command.arg(root.join("main.fc"));
        let output = command.env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("math.fc:2"), "{stderr}");
        assert!(stderr.to_lowercase().contains("overflow"), "{stderr}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn json_diagnostics_identify_imported_source() {
    let root = std::env::temp_dir().join(format!("fastc-module-json-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import math\nfn main() { print(math.value()) }\n").unwrap();
    fs::write(root.join("math.fc"), "\nexport fn value() -> int = \"wrong\"\n").unwrap();
    for flag in ["--json", "--json-v1"] {
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .arg("check").arg(root.join("main.fc")).arg(flag)
            .output().unwrap();
        assert_eq!(output.status.code(), Some(1));
        let json = String::from_utf8(output.stdout).unwrap();
        assert!(json.contains("math.fc\""), "{json}");
        assert!(json.contains("\"line\":2"), "{json}");
        assert!(json.contains("\"message\":"), "{json}");
        if flag == "--json-v1" {
            assert!(json.contains("\"schema_version\":1"), "{json}");
            assert!(json.contains("\"status\":\"source_error\""), "{json}");
        } else {
            assert!(json.starts_with('['), "{json}");
        }
    }
    fs::remove_dir_all(root).unwrap();
}


#[cfg(feature = "research-controls")]
#[test]
fn partitioned_cli_reuses_objects_and_falls_back() {
    let root = std::env::temp_dir().join(format!("fastc-partition-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import math\nfn main() { print(math.value()) }\n").unwrap();
    let binary = root.join("app");
    let build = || {
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        Command::new(&binary).output().unwrap().stdout
    };
    let count = || fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
    fs::write(root.join("math.fc"), "export fn value() -> int = 42\n").unwrap();
    assert_eq!(build(), b"42\n");
    assert_eq!(count(), 2);
    let binaries = || fs::read_dir(root.join("cache/partition-binary-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
    assert_eq!(binaries(), 1);
    fs::remove_file(&binary).unwrap();
    fs::write(&binary, b"modified output").unwrap();
    assert_eq!(build(), b"42\n");
    assert_eq!(binaries(), 1);
    assert_eq!(count(), 2);
    fs::write(root.join("math.fc"), "export fn value() -> int = 43\n").unwrap();
    assert_eq!(build(), b"43\n");
    assert_eq!(count(), 3);
    assert_eq!(binaries(), 2);
    fs::write(root.join("math.fc"), "export fn value() -> str = \"hello\"\n").unwrap();
    assert_eq!(build(), b"hello\n");
    assert_eq!(count(), 5);
    assert_eq!(binaries(), 3);
    fs::write(root.join("math.fc"), "export fn value() -> int = \"invalid\"\n").unwrap();
    let failed = Command::new(env!("CARGO_BIN_EXE_fastc"))
        .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
        .arg(&binary).arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
        .env("FASTC_STRICT", "1").output().unwrap();
    assert!(!failed.status.success());
    assert_eq!(binaries(), 3);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_string_ownership() {
    let root = std::env::temp_dir().join(format!("fastc-partition-string-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import words\nfn main() {\n a = words.make(\"hello\")\n b = words.echo(a)\n print(a)\n print(b)\n}\n").unwrap();
    fs::write(root.join("words.fc"), "export fn make(s: str) -> str = \"{s} world\"\nexport fn echo(s: str) -> str = s\n").unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        assert_eq!(run.stdout, b"hello world\nhello world\n");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_collection_ownership() {
    let root = std::env::temp_dir().join(format!("fastc-partition-collections-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), r#"export fn make(n: int) -> [str] {
    mut out: [str] = []
    for i in 0..n { out.push("item {i}") }
    out
}
export fn extend(xs: [str]) -> [str] {
    mut copy = xs
    copy.push("extra")
    copy
}
export fn table(xs: [str]) -> {str: [str]} = {"items": xs}
export fn change(m: {str: [str]}) -> {str: [str]} {
    mut copy = m
    copy["items"].push("changed")
    copy
}
"#).unwrap();
    fs::write(root.join("main.fc"), r#"import data
fn main() {
    a = data.make(2)
    b = data.extend(a)
    m = data.table(b)
    changed = data.change(m)
    print(a.count(), b.count(), m["items"].count(), changed["items"].count())
    print(a[0], b[-1], changed["items"][-1])
}
"#).unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        assert_eq!(run.stdout, b"2 3 3 4\nitem 0 extra changed\n");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_nominal_ownership() {
    let root = std::env::temp_dir().join(format!("fastc-partition-record-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), r#"type Person(name: str, tags: [str])
export fn make() -> Person = Person(name: "Ada", tags: ["dev"])
export fn extend(p: Person) -> Person {
    mut copy = p
    copy.tags.push("lead")
    copy
}
"#).unwrap();
    fs::write(root.join("main.fc"), r#"import data
fn main() {
    a = data.make()
    b = data.extend(a)
    print(a.name, a.tags.count(), b.tags.count(), b.tags[-1])
}
"#).unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        assert_eq!(run.stdout, b"Ada 1 2 lead\n");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_anonymous_ownership() {
    let root = std::env::temp_dir().join(format!("fastc-partition-anon-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), r#"export fn parse(s: str) -> int? = s.to_int()
export fn pair(s: str) -> (str, int) = ("{s}!", s.count())
export fn echo(p: (str, int)) -> (str, int) = p
"#).unwrap();
    fs::write(root.join("main.fc"), r#"import data
fn main() {
    p = data.pair("Ada")
    q = data.echo(p)
    print(p.0, q.0, q.1)
    print(data.parse("42") catch 0, data.parse("bad") catch 0)
}
"#).unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        assert_eq!(run.stdout, b"Ada! Ada! 3\n42 0\n");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_typed_errors() {
    let root = std::env::temp_dir().join(format!("fastc-partition-errors-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), r#"type ParseError(text: str)
type TooBig(value: int)
fn parse(s: str) -> int ! ParseError {
    n = s.to_int() catch return ParseError(text: s)
    n
}
export fn limited(s: str) -> int ! ParseError | TooBig {
    n = parse(s)?
    if n > 100 {
        return TooBig(value: n)
    }
    n
}
"#).unwrap();
    fs::write(root.join("main.fc"), r#"import data
fn forward(s: str) -> int ! {
    data.limited(s)?
}
fn describe(s: str) -> str {
    n = forward(s) catch e => return "failed: {e}"
    "{n}"
}
fn main() {
    print(forward("42") catch -1)
    print(forward("bad") catch -2)
    print(forward("101") catch -3)
    print(describe("bad"))
}
"#).unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        let stdout = String::from_utf8(run.stdout).unwrap();
        assert!(stdout.starts_with("42\n-2\n-3\n"), "{stdout}");
        assert!(stdout.contains("failed:") && stdout.contains("bad"), "{stdout}");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_specialized_captures() {
    let root = std::env::temp_dir().join(format!("fastc-partition-specialized-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), r#"export fn twice(x: int, f: fn(int) -> int) -> int = f(f(x))
export fn apply(s: str, f: fn(str) -> str) -> str = f(s)
"#).unwrap();
    fs::write(root.join("main.fc"), r#"import data
fn double(x: int) -> int = x * 2
fn main() {
    offset = 4
    suffix = "!"
    print(data.twice(3, it + offset), data.twice(3, double))
    print(data.apply("Ada", s => "{s}{suffix}"))
}
"#).unwrap();
    let binary = root.join("app");
    for debug in [false, true] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
        cmd.args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"]).arg(&binary);
        if debug { cmd.arg("--debug"); }
        let output = cmd.arg("--partitioned").env("FASTC_CACHE", root.join("cache"))
            .env("FASTC_STRICT", "1").output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{:?}", run);
        assert_eq!(run.stdout, b"11 12\nAda!\n");
    }
    assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 4);
    fs::remove_dir_all(root).unwrap();
}


#[cfg(feature = "research-controls")]
#[test]
fn partitioned_unrelated_specialization_reuses_dependency() {
    let root = std::env::temp_dir().join(format!("fastc-partition-spec-reuse-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"),
        "export fn twice(x: int, f: fn(int) -> int) -> int = f(f(x))\n").unwrap();
    let binary = root.join("app");
    let build = |source: &str, expected: &[u8]| {
        fs::write(root.join("main.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected);
        fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count()
    };
    // A lambda's line is part of its copy's code (a panic in it names it),
    // so `data.twice`'s lambda keeps its line while the program grows.
    assert_eq!(build("import data\nfn main() {\n print(data.twice(3, it + 4))\n}\n", b"11\n"), 2);
    assert_eq!(build("import data\nfn main() {\n print(data.twice(3, it + 4))\n print(apply(2, it * 3))\n}\nfn apply(x: int, f: fn(int) -> int) -> int = f(x)\n", b"11\n6\n"), 3);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_reordered_specializations_reuse_dependency() {
    let root = std::env::temp_dir().join(format!("fastc-partition-spec-reorder-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"),
        "export fn twice(x: int, f: fn(int) -> int) -> int = f(f(x))\n").unwrap();
    let binary = root.join("app");
    let build = |source: &str, expected: &[u8]| {
        fs::write(root.join("main.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected);
        fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count()
    };
    // The two copies swap order on one line, which each lambda keeps.
    assert_eq!(build("import data\nfn main() {\n print(data.twice(3, it + 4) * 100 + data.twice(3, it * 2))\n}\n", b"1112\n"), 2);
    assert_eq!(build("import data\nfn main() {\n print(data.twice(3, it * 2) + data.twice(3, it + 4) * 100)\n}\n", b"1112\n"), 3);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_unused_nominal_type_preserves_objects() {
    let root = std::env::temp_dir().join(format!("fastc-partition-type-reuse-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import data\nfn main() { print(data.value()) }\n").unwrap();
    let binary = root.join("app");
    for source in [
        "export fn value() -> int = 42\n",
        "type Unused(text: str)\nexport fn value() -> int = 42\n",
    ] {
        fs::write(root.join("data.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, b"42\n");
    }
    // The added declaration shifts source locations in data.fc, so its
    // object may change; the entry object must remain reusable.
    assert!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir()).count() <= 3);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_private_layout_change_reuses_caller() {
    let root = std::env::temp_dir().join(format!("fastc-private-layout-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import data\nfn main() { print(data.value()) }\n").unwrap();
    let binary = root.join("app");
    for (source, expected, objects) in [
        ("type Hidden(n: int)\nexport fn value() -> int {\n h = Hidden(n: 42)\n h.n\n}\n", b"42\n", 2),
        ("type Hidden(n: int, text: str)\nexport fn value() -> int {\n h = Hidden(n: 43, text: \"private\")\n h.n\n}\n", b"43\n", 3),
    ] {
        fs::write(root.join("data.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(&run.stdout, expected);
        assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), objects);
    }
    fs::remove_dir_all(root).unwrap();
}

#[cfg(feature = "research-controls")]
#[test]
fn partitioned_entry_error_layout_reuses_dependency() {
    let root = std::env::temp_dir().join(format!("fastc-entry-layout-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("data.fc"), "export fn value() -> int = 42\n").unwrap();
    let binary = root.join("app");
    for (source, objects) in [
        ("import data\ntype EntryError(n: int)\nfn main() -> ! EntryError {\n print(data.value())\n if data.value() < 0 { return EntryError(n: 1) }\n}\n", 2),
        ("import data\ntype EntryError(n: int, text: str)\nfn main() -> ! EntryError {\n print(data.value())\n if data.value() < 0 { return EntryError(n: 1, text: \"entry\") }\n}\n", 3),
    ] {
        fs::write(root.join("main.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, b"42\n");
        assert_eq!(fs::read_dir(root.join("cache/partition-object-v1")).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), objects);
    }
    fs::remove_dir_all(root).unwrap();
}


#[cfg(feature = "research-controls")]
#[test]
fn partitioned_semantic_history_lifecycle() {
    let root = std::env::temp_dir().join(format!("fastc-semantic-history-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("main.fc"), "import data\nfn main() { print(data.value()) }\n").unwrap();
    let binary = root.join("app");
    for (source, expected, advisory) in [
        ("export fn value() -> int = 42\n", b"42\n".as_slice(), None),
        ("export fn value() -> int = 43\n", b"43\n".as_slice(), Some("semantic advisory: 1 affected / 2 modules")),
        ("export fn value() -> int {\n print(1)\n return 43\n}\n", b"1\n43\n".as_slice(), Some("semantic advisory: 2 affected / 2 modules")),
    ] {
        fs::write(root.join("data.fc"), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc"))
            .args(["build-modules", root.to_str().unwrap(), "main.fc", "-o"])
            .arg(&binary).arg("--partitioned")
            .env("FASTC_CACHE", root.join("cache")).env("FASTC_STRICT", "1")
            .env("FASTC_TIMING_FILE", root.join("timing.tsv")).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        if let Some(message) = advisory { assert!(stderr.contains(message), "{stderr}"); }
        else { assert!(!stderr.contains("semantic advisory:"), "{stderr}"); }
        let run = Command::new(&binary).output().unwrap();
        assert!(run.status.success(), "{run:?}");
        assert_eq!(run.stdout, expected);
        assert_eq!(fs::read_dir(root.join("cache/semantic-history-v1")).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count(), 1);
        assert!(!root.join("cache/semantic-snapshot-v1").exists());
    }
    fs::remove_dir_all(root).unwrap();
}

/// The same project in two folders gets the same C names.
#[test]
fn module_names_do_not_depend_on_the_project_folder() {
    let base = std::env::temp_dir().join(format!("fastc-module-names-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let mut names = Vec::new();
    for folder in ["one", "elsewhere/two"] {
        let root = base.join(folder);
        fs::create_dir_all(root.join("geo")).unwrap();
        fs::write(root.join("main.fc"), "import geo.shapes\nfn main() { print(shapes.area(2)) }\n").unwrap();
        fs::write(root.join("geo/shapes.fc"), "export type Square(side: int)\nexport fn area(n: int) -> int = Square(side: n).side * n\n").unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("explain-c").arg(root.join("main.fc")).output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let c = String::from_utf8(output.stdout).unwrap();
        let canonical = fs::canonicalize(&root).unwrap();
        let absolute: String = canonical.as_os_str().as_encoded_bytes().iter().map(|b| format!("{b:02x}")).collect();
        assert!(!c.contains(&absolute), "C names carry the project's folder");
        let mut found: Vec<String> = c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
            .filter(|w| w.starts_with("fcmod_") || w.starts_with("FCModuleType")).map(str::to_string).collect();
        found.sort();
        found.dedup();
        assert!(found.iter().any(|w| w.starts_with("fcmod_") && w.contains("_area")), "{found:?}");
        names.push(found);
    }
    assert_eq!(names[0], names[1]);
    let _ = fs::remove_dir_all(&base);
}
