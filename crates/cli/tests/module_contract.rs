//! The module contract (ADR 0113) at the command line: the explicit
//! module commands' arguments and output, the loader's limits at their
//! boundaries, a module path escaping through a symbolic link, and the
//! same output for the same graph.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fastc-module-contract-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Tree(path)
    }

    fn write(&self, name: &str, source: &str) -> &Self {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
        self
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }

    fn root(&self) -> &str {
        self.0.to_str().unwrap()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fastc(args: &[&str], cache: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_fastc")).args(args)
        .env("FASTC_CACHE", cache).env("FASTC_STRICT", "1")
        .output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn module_commands_refuse_wrong_arguments() {
    let t = Tree::new("arity");
    let cache = t.0.join("cache");
    for (args, usage) in [
        (vec!["check-modules"], "usage: fastc check-modules <root> <entry>"),
        (vec!["check-modules", "a"], "usage: fastc check-modules <root> <entry>"),
        (vec!["check-modules", "a", "b", "c"], "usage: fastc check-modules <root> <entry>"),
        (vec!["explain-modules"], "usage: fastc explain-modules <root> <entry>"),
        (vec!["explain-modules", "a", "b", "c"], "usage: fastc explain-modules <root> <entry>"),
        (vec!["run-modules", "a"], "usage: fastc run-modules <root> <entry>"),
        (vec!["build-modules", "a", "b"], "usage: fastc build-modules <root> <entry> -o <out>"),
        (vec!["build-modules", "a", "b", "-o"], "usage: fastc build-modules <root> <entry> -o <out>"),
    ] {
        let out = fastc(&args, &cache);
        assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
        assert!(text(&out.stderr).contains(usage), "{args:?}: {}", text(&out.stderr));
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    let out = fastc(&["run-modules", "a", "b", "extra"], &cache);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("program arguments must follow --"));
}

/// `check-modules` and `explain-modules` take the root modules are found
/// from; `check` takes it from `fastc.toml`, else the entry's folder.
#[test]
fn check_and_explain_modules_read_a_graph_from_its_root() {
    let t = Tree::new("explicit");
    let cache = t.0.join("cache");
    t.write("shared.fc", "export fn value() -> int = 41\n")
        .write("app/main.fc", "import shared\n\nfn main() {\n    print(shared.value() + 1)\n}\n");
    let out = fastc(&["check-modules", t.root(), "app/main.fc"], &cache);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
    // Without a project file, `check` starts from app/, where there is no shared.fc.
    let out = fastc(&["check", &t.path("app/main.fc")], &cache);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("no module `shared`: there is no shared.fc"), "{}", text(&out.stderr));
    // A project file at the root makes them agree, C included.
    t.write("fastc.toml", "[package]\nname = \"explicit\"\n");
    let out = fastc(&["check", &t.path("app/main.fc")], &cache);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let explained = fastc(&["explain-modules", t.root(), "app/main.fc"], &cache);
    assert_eq!(explained.status.code(), Some(0), "{explained:?}");
    assert!(explained.stderr.is_empty());
    assert!(text(&explained.stdout).contains("int main("), "explain-modules prints the program's C");
    let automatic = fastc(&["explain-c", &t.path("app/main.fc")], &cache);
    assert_eq!(automatic.status.code(), Some(0), "{automatic:?}");
    assert_eq!(text(&explained.stdout), text(&automatic.stdout), "explain-modules and explain-c write the same C");

    t.write("shared.fc", "\nexport fn value() -> int = \"wrong\"\n");
    for command in ["check-modules", "explain-modules"] {
        let out = fastc(&[command, t.root(), "app/main.fc"], &cache);
        assert_eq!(out.status.code(), Some(1), "{command}: {out:?}");
        assert!(out.stdout.is_empty(), "{command} prints nothing on stdout when the graph fails");
        assert!(text(&out.stderr).contains("shared.fc:2"), "{command}: {}", text(&out.stderr));
    }
    let out = fastc(&["check-modules", t.root(), "app/missing.fc"], &cache);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("can't read"), "{}", text(&out.stderr));
}

/// A chain of modules: `main` imports m1, m1 imports m2, … to m`n`.
fn chain(t: &Tree, n: usize) {
    t.write("main.fc", "import m1\n\nfn main() {\n    print(m1.v())\n}\n");
    for i in 1..=n {
        let source = if i < n {
            format!("import m{}\n\nexport fn v() -> int = m{}.v() + 1\n", i + 1, i + 1)
        } else {
            "export fn v() -> int = 1\n".to_owned()
        };
        t.write(&format!("m{i}.fc"), &source);
    }
}

/// `main` importing `n` modules directly.
fn flat(t: &Tree, n: usize) {
    let mut main: String = (1..=n).map(|i| format!("import m{i}\n")).collect();
    main.push_str("\nfn main() {\n    print(m1.v())\n}\n");
    t.write("main.fc", &main);
    for i in 1..=n {
        t.write(&format!("m{i}.fc"), &format!("export fn v() -> int = {i}\n"));
    }
}

const TOO_MANY: &str = "too many modules or too much source to load";

#[test]
fn graph_limits_hold_at_their_boundaries() {
    // Depth 64: the entry and 63 modules below it load; one more doesn't.
    let t = Tree::new("depth-ok");
    chain(&t, 63);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let t = Tree::new("depth-over");
    chain(&t, 64);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains(TOO_MANY), "{}", text(&out.stderr));

    // 256 modules, the entry included, load; the 257th is refused at its import.
    let t = Tree::new("nodes-ok");
    flat(&t, 255);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let t = Tree::new("nodes-over");
    flat(&t, 256);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains(TOO_MANY) && stderr.contains("main.fc:256:1"), "{stderr}");
    assert!(stderr.contains("help: split the program into fewer, larger modules"), "{stderr}");
}

#[test]
fn source_limit_counts_every_module() {
    let t = Tree::new("bytes");
    let main = "import lib\n\nfn main() {\n    print(lib.v())\n}\n";
    t.write("main.fc", main);
    let tail = "export fn v() -> int = 1\n";
    let room = 8 * 1024 * 1024 - main.len() - tail.len();
    let line = format!("#{}\n", "x".repeat(98));
    let mut lib = line.repeat(room / line.len());
    let rest = room - lib.len();
    if rest > 0 {
        lib.push_str(&format!("#{}\n", "x".repeat(rest - 2)));
    }
    lib.push_str(tail);
    assert_eq!(main.len() + lib.len(), 8 * 1024 * 1024);
    t.write("lib.fc", &lib);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(0), "8 MiB of source in all loads: {}", text(&out.stderr));
    lib.insert_str(0, "#\n");
    t.write("lib.fc", &lib);
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains(TOO_MANY) && stderr.contains("main.fc:1:1"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_module_reached_through_a_link_stays_in_the_project() {
    let outside = Tree::new("outside");
    outside.write("secret.fc", "export fn v() -> int = 1\n");
    let t = Tree::new("linked");
    t.write("main.fc", "import secret\nimport inside\n\nfn main() {\n    print(secret.v(), inside.v())\n}\n")
        .write("real/inside.fc", "export fn v() -> int = 2\n");
    std::os::unix::fs::symlink(outside.0.join("secret.fc"), t.0.join("secret.fc")).unwrap();
    std::os::unix::fs::symlink(t.0.join("real/inside.fc"), t.0.join("inside.fc")).unwrap();
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("`secret` leads outside the project folder"), "{stderr}");
    assert!(stderr.contains("main.fc:1:1"), "{stderr}");
    // A link that stays inside the project is followed.
    t.write("main.fc", "import inside\n\nfn main() {\n    print(inside.v())\n}\n");
    let out = fastc(&["run", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "2\n");
}

#[test]
fn a_module_that_is_not_utf8_is_refused_at_its_import() {
    let t = Tree::new("utf8");
    t.write("main.fc", "import bad\n\nfn main() {\n    print(1)\n}\n");
    std::fs::write(t.0.join("bad.fc"), b"export fn v() -> int = 1 # \xff\n").unwrap();
    let out = fastc(&["check", &t.path("main.fc")], &t.0.join("cache"));
    assert_eq!(out.status.code(), Some(1));
    let stderr = text(&out.stderr);
    assert!(stderr.contains("can't read bad.fc") && stderr.contains("main.fc:1:1"), "{stderr}");
}

/// The same graph gives the same diagnostics and the same C, whatever the
/// order modules are imported in.
#[test]
fn the_same_graph_gives_the_same_output() {
    let t = Tree::new("determinism");
    t.write("a.fc", "import c\n\nexport fn a() -> int = c.c() + 1\n")
        .write("b.fc", "import c\n\nexport fn b() -> int = c.c() + 2\n")
        .write("c.fc", "export fn c() -> int = 10\n")
        .write("main.fc", "import a\nimport b\n\nfn main() {\n    print(a.a(), b.b())\n}\n");
    let cache = t.0.join("cache");
    let first = fastc(&["explain-c", &t.path("main.fc")], &cache);
    assert_eq!(first.status.code(), Some(0), "{first:?}");
    let second = fastc(&["explain-c", &t.path("main.fc")], &cache);
    assert_eq!(first.stdout, second.stdout, "the C of one graph is the same each time");
    let run = fastc(&["run", &t.path("main.fc")], &cache);
    assert_eq!(text(&run.stdout), "11 12\n", "a module imported twice is loaded once");
    t.write("c.fc", "export fn c() -> int = \"ten\"\n");
    let one = fastc(&["check", "--json-v1", &t.path("main.fc")], &cache);
    let two = fastc(&["check", "--json-v1", &t.path("main.fc")], &cache);
    assert_eq!(one.status.code(), Some(1));
    assert_eq!(one.stdout, two.stdout);
    assert!(text(&one.stdout).contains("c.fc\""), "{}", text(&one.stdout));
}
