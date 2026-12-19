//! std.fs and std.process (ADR 0074): a program built by fastc reads its
//! arguments and environment variables and reads and writes files, with
//! typed errors.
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
    // A missing path and a link to nothing (missing when followed) are
    // NotFound; a path through a file is NotDirectory.
    for (case, expected) in [("missing", "NotFound"), ("sub/f.txt/inner", "NotDirectory")] {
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

#[test]
fn each_error_is_one_errno_with_the_systems_text() {
    // ADR 0094: `fs.code` and `fs.describe` give what Rust's io::Error
    // gives for the same failure: its raw errno and the system's text.
    let dir = temp("errno");
    let exe = build(&dir, "errno", "import std.fs\nimport std.fs.{FsError}\nimport std.process\n\nfn main() {\n    for p in process.args() catch [] {\n        fs.read_text(p) catch e { print(\"{e} {fs.code(e)} {fs.describe(e)}\") }\n    }\n}\n");
    let root = &dir.0;
    fs::write(root.join("file"), "x").unwrap();
    fs::create_dir(root.join("folder")).unwrap();
    fs::write(root.join("bad"), [0xff]).unwrap();
    std::os::unix::fs::symlink("loop", root.join("loop")).unwrap();
    for (case, variant) in [("missing", "NotFound"), ("file/inner", "NotDirectory"), ("folder", "IsDirectory"), ("loop", "Other")] {
        let path = root.join(case);
        let out = Command::new(&exe).arg(&path).output().unwrap();
        let error = fs::read(&path).err().unwrap_or_else(|| fs::File::open(&path).and_then(|mut f| std::io::Read::read_to_end(&mut f, &mut Vec::new())).unwrap_err());
        let code = error.raw_os_error().unwrap();
        let text = error.to_string();
        let text = text.strip_suffix(&format!(" (os error {code})")).unwrap();
        let shown = if variant == "Other" { format!("Other(path: \"{}\", code: {code})", path.display()) } else { format!("{variant}(path: \"{}\")", path.display()) };
        assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{shown} {code} {text}\n"), "{case}");
    }
    let out = Command::new(&exe).arg(root.join("bad")).output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("NotUtf8(path: \"{}\") 0 not UTF-8\n", root.join("bad").display()));
}

#[test]
fn environment_variables_are_read_with_typed_errors_and_secrets_stay_hidden() {
    let dir = temp("env");
    let exe = build(&dir, "env", r#"import std.process.{env, env_secret, EnvError}
import std.log

fn show(name: str) {
    v = env(name) catch e {
        print("{name.bytes()}: {e}")
        return
    }
    print("{name}: {v}")
}

fn main() {
    for name in ["SET", "EMPTY", "MISSING", "", "A=B", "NUL\0", "BAD"] {
        show(name)
    }
    token = env_secret("TOKEN") catch none
    if let t = token {
        size = t.reveal().count()
        print(t, size)
        log.info("token of {size} bytes")
    }
    print(env_secret("MISSING") catch none, env_secret("BAD") catch none)
}
"#);
    let out = Command::new(&exe).env_clear().env("SET", "héllo").env("EMPTY", "").env("TOKEN", "hunter2")
        .env("BAD", std::ffi::OsStr::from_bytes(&[0x61, 0xff])).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout, "SET: héllo\nEMPTY: \nMISSING: none\n[]: InvalidName(name: \"\")\n[65, 61, 66]: InvalidName(name: \"A=B\")\n[78, 85, 76, 0]: InvalidName(name: \"NUL\0\")\n[66, 65, 68]: ValueNotUtf8(name: \"BAD\")\nSecret(…) 7\nnone none\n");
    assert!(!stdout.contains("hunter2") && !String::from_utf8_lossy(&out.stderr).contains("hunter2"), "{stdout}");
}

#[test]
fn empty_files_nul_paths_and_folders_are_boundaries_of_their_own() {
    // ADR 0074 and 0094's edges: an empty file and an empty write, a
    // file with no size (`/dev/null`, read to its end), a path holding
    // NUL refused by every function as `Other` with EINVAL before any
    // system call, and a folder read or written as a file.
    let dir = temp("edges");
    let exe = build(&dir, "edges", r#"import std.fs
import std.process

fn sizes(dir: str) -> str fails fs.FsError {
    fs.write("{dir}/empty.bin", [])?
    fs.write_text("{dir}/empty.txt", "")?
    a = fs.read("{dir}/empty.bin")?.count()
    b = fs.read_text("{dir}/empty.txt")?.count()
    c = fs.read("/dev/null")?.count()
    "{a} {b} {c}"
}

fn read(p: str) -> str fails fs.FsError = "{fs.read(p)?.count()}"
fn read_text(p: str) -> str fails fs.FsError = fs.read_text(p)?
fn write(p: str) -> str fails fs.FsError {
    fs.write(p, [1])?
    "written"
}
fn write_text(p: str) -> str fails fs.FsError {
    fs.write_text(p, "x")?
    "written"
}
fn entry(p: str) -> str fails fs.FsError {
    _ = fs.entry(p)?
    "an entry"
}
fn link_entry(p: str) -> str fails fs.FsError {
    _ = fs.link_entry(p)?
    "an entry"
}
fn canonical(p: str) -> str fails fs.FsError = fs.canonical(p)?

fn main() {
    args = process.args() catch []
    dir = args[0]
    print(sizes(dir) catch e => "{e}")
    bad = "{dir}/a\0b"
    print(read(bad) catch e => "read {fs.code(e)}")
    print(read_text(bad) catch e => "read_text {fs.code(e)}")
    print(write(bad) catch e => "write {fs.code(e)}")
    print(write_text(bad) catch e => "write_text {fs.code(e)}")
    print(entry(bad) catch e => "entry {fs.code(e)}")
    print(link_entry(bad) catch e => "link_entry {fs.code(e)}")
    print(canonical(bad) catch e => "canonical {fs.code(e)}", fs.exists(bad))
    print(read_text(dir) catch e => "read folder: {e}")
    print(write_text(dir) catch e => "write folder: {e}")
}
"#);
    let out = Command::new(&exe).arg(&dir.0).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let d = dir.0.display();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!(
        "0 0 0\nread 22\nread_text 22\nwrite 22\nwrite_text 22\nentry 22\nlink_entry 22\ncanonical 22 false\nread folder: IsDirectory(path: \"{d}\")\nwrite folder: IsDirectory(path: \"{d}\")\n"));
    assert_eq!(fs::read(dir.0.join("empty.bin")).unwrap(), b"");
    assert!(!dir.0.join("a").exists(), "a NUL path must not create the file before the NUL");
}

#[test]
fn every_descriptor_is_closed_on_every_path() {
    // ADR 0074: the descriptor is a handle closed when the function
    // returns by any path. 2,000 reads, writes and failed reads (a
    // folder opens, then fails as `IsDirectory`) under a limit of 64
    // descriptors would run out if one stayed open.
    let dir = temp("descriptors");
    let exe = build(&dir, "descriptors", r#"import std.fs
import std.process

fn round(dir: str, i: int) -> int fails fs.FsError {
    fs.write_text("{dir}/f.txt", "round {i}")?
    fs.read_text("{dir}/f.txt")?.count()
}

fn main() {
    args = process.args() catch []
    mut total = 0
    mut failed = 0
    for i in 0..2000 {
        total += round(args[0], i % 10) catch -1000000
        _ = fs.read(args[0]) catch _ {
            failed += 1
            [0]
        }
    }
    print(total, failed)
}
"#);
    let out = Command::new("sh").arg("-c").arg(format!("ulimit -n 64 && '{}' '{}'", exe.display(), dir.0.display())).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "14000 2000\n");
}
