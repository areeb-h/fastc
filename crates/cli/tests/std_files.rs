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
