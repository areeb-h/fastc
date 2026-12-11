//! std.net (ADR 0044) under a low descriptor limit, so a socket that isn't
//! closed shows up as `TooManyFiles` instead of going unnoticed.

use std::path::PathBuf;
use std::process::Command;

/// Builds `source` and runs it with at most 256 open descriptors.
fn run_limited(name: &str, source: &str) -> String {
    let dir = std::env::temp_dir().join(format!("fastc-std-net-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (src, bin): (PathBuf, PathBuf) = (dir.join("app.fc"), dir.join("app"));
    std::fs::write(&src, source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_fastc")).env_remove("FASTC_STRICT")
        .arg("build").arg(&src).arg("-o").arg(&bin).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let out = Command::new("bash").arg("-c").arg("ulimit -n 256 && exec \"$0\"").arg(&bin).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn sockets_are_closed_when_dropped() {
    let out = run_limited("closed", "import std.net.{NetError, listen, port, accept, connect}\n\n\
fn round() fails NetError {\n    l = listen(\"127.0.0.1\", 0)?\n    _c = connect(\"127.0.0.1\", port(l))?\n    _s = accept(l)?\n}\n\n\
fn main() {\n    for i in 0..1000 {\n        round() catch e => panic(\"round {i}: {e}\")\n    }\n    print(\"ok\")\n}\n");
    assert_eq!(out, "ok\n");
}

#[test]
fn sockets_held_past_the_limit_fail_as_too_many_files() {
    let out = run_limited("held", "import std.net.{Listener, listen}\n\n\
fn hold() -> str {\n    mut held: [Listener] = []\n    for _ in 0..300 {\n        l = listen(\"127.0.0.1\", 0) catch e => return \"{e}\"\n        held.push(l)\n    }\n    return \"held {held.count()}\"\n}\n\nfn main() {\n    print(hold())\n}\n");
    assert_eq!(out, "TooManyFiles\n");
}
