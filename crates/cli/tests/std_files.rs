//! std.fs and std.process (ADR 0074): a program built by fastc reads its
//! arguments and reads and writes files, with typed errors.
use std::{fs, os::unix::ffi::OsStrExt, process::Command};

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn build(dir: &Dir, name: &str, source: &str) -> std::path::PathBuf {
    let src = dir.0.join(format!("{name}.fc"));
    fs::write(&src, source).unwrap();
    let exe = dir.0.join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("build").arg(&src).arg("-o").arg(&exe)
        .env("FASTC_CACHE", dir.0.join("cache")).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    exe
}

fn temp(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("fastc-std-files-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

#[test]
fn line_count_reads_arguments_and_reports_typed_errors() {
    let dir = temp("count");
    let exe = build(&dir, "line_count", include_str!("../../../examples/io/line_count.fc"));
    let a = dir.0.join("a.txt");
    fs::write(&a, "one\ntwo\n\nthree").unwrap();
    let bad = dir.0.join("bad.txt");
    fs::write(&bad, [0x66, 0xff, 0x0a]).unwrap();
    let missing = dir.0.join("missing.txt");
    let out = Command::new(&exe).arg(&a).arg(&bad).arg(&missing).arg(&dir.0).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let expected = format!("{}: not UTF-8\n{}: not found\n{}: a directory\n3 lines in 4 files\n",
        bad.display(), missing.display(), dir.0.display());
    assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
}

#[test]
fn written_files_hold_exactly_the_bytes_given() {
    let dir = temp("write");
    let exe = build(&dir, "write", "import std.fs\nimport std.process\n\nfn run(dir: str) -> int fails fs.FsError {\n    fs.write_text(\"{dir}/t.txt\", \"héllo\")?\n    fs.write(\"{dir}/b.bin\", [0, 255, 10])?\n    fs.write_text(\"{dir}/t.txt\", \"short\")?\n    fs.read(\"{dir}/b.bin\")?.count() + fs.read_text(\"{dir}/t.txt\")?.count()\n}\n\nfn main() {\n    args = process.args() catch []\n    print(run(args[0]) catch -1)\n}\n");
    let out = Command::new(&exe).arg(&dir.0).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "8\n");
    assert_eq!(fs::read(dir.0.join("t.txt")).unwrap(), b"short");
    assert_eq!(fs::read(dir.0.join("b.bin")).unwrap(), [0, 255, 10]);
}

#[test]
fn an_argument_that_is_not_utf8_is_a_typed_error() {
    let dir = temp("args");
    let exe = build(&dir, "args", "import std.process\n\nfn main() {\n    print(process.args() catch e => [\"{e}\"])\n}\n");
    let out = Command::new(&exe).arg("ok").arg(std::ffi::OsStr::from_bytes(&[0x61, 0xff])).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "[\"NotUtf8(index: 1)\"]\n");
    let out = Command::new(&exe).arg("a b").arg("").output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "[\"a b\", \"\"]\n");
}

#[test]
fn entries_and_canonical_paths_match_the_file_system() {
    // ADR 0094: what is at a path, with and without following links, and
    // its canonical form, against Rust's own answers.
    let dir = temp("paths");
    let exe = build(&dir, "paths", "import std.fs\nimport std.fs.{Entry, FsError}\nimport std.process\n\nfn show(e: Entry) -> str = match e {\n    RegularFile => \"file\"\n    Directory => \"dir\"\n    SymbolicLink => \"link\"\n    Special => \"special\"\n}\n\nfn describe(p: str) -> str fails FsError {\n    e = show(fs.entry(p)?)\n    l = show(fs.link_entry(p)?)\n    \"{e} {l} {fs.exists(p)} {fs.canonical(p)?}\"\n}\n\nfn main() {\n    for p in process.args() catch [] {\n        print(describe(p) catch e => \"{e}\")\n    }\n}\n");
    let root = fs::canonicalize(&dir.0).unwrap();
    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/f.txt"), "x").unwrap();
    std::os::unix::fs::symlink(root.join("sub/f.txt"), root.join("to_file")).unwrap();
    std::os::unix::fs::symlink(root.join("sub"), root.join("to_dir")).unwrap();
    std::os::unix::fs::symlink(root.join("nowhere"), root.join("dangling")).unwrap();
    let cases = ["sub", "sub/f.txt", "to_file", "to_dir", "to_dir/f.txt", "sub/../sub/./f.txt", "/dev/null"];
    for case in cases {
        let path = if case.starts_with('/') { case.into() } else { root.join(case) };
        let out = Command::new(&exe).arg(&path).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        let followed = fs::metadata(&path).unwrap();
        let own = fs::symlink_metadata(&path).unwrap();
        let name = |m: &fs::Metadata| if m.is_file() { "file" } else if m.is_dir() { "dir" } else if m.file_type().is_symlink() { "link" } else { "special" };
        let expected = format!("{} {} true {}\n", name(&followed), name(&own), fs::canonicalize(&path).unwrap().display());
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected, "{case}");
    }
    // A missing path, a link to nothing (missing when followed) and a path
    // through a file: NotFound, and `exists` is false.
    for (case, expected) in [("missing", "NotFound"), ("sub/f.txt/inner", "NotFound")] {
        let path = root.join(case);
        let out = Command::new(&exe).arg(&path).output().unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{expected}(path: \"{}\")\n", path.display()), "{case}");
    }
    let dangling = root.join("dangling");
    let out = Command::new(&exe).arg(&dangling).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("NotFound(path: \"{}\")\n", dangling.display()));
    let probe = build(&dir, "probe", "import std.fs\nimport std.fs.{Entry}\nimport std.process\n\nfn main() {\n    for p in process.args() catch [] {\n        print((fs.link_entry(p) catch Special) == SymbolicLink, fs.exists(p))\n    }\n}\n");
    let out = Command::new(&probe).arg(&dangling).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "true false\n");
}
