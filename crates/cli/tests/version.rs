//! `fastc version` (ADR 0070 section 4): `fastc X.Y.Z` on stdout under
//! each of its three names, and anything after it refused with exit 2.
use std::process::Command;

fn fastc(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).args(args).output().unwrap();
    (out.status.code(), String::from_utf8_lossy(&out.stdout).into(), String::from_utf8_lossy(&out.stderr).into())
}

#[test]
fn version_prints_the_compiler_version_and_refuses_extra_arguments() {
    let want = format!("fastc {}\n", env!("CARGO_PKG_VERSION"));
    for name in ["version", "--version", "-V"] {
        assert_eq!(fastc(&[name]), (Some(0), want.clone(), String::new()), "{name}");
        assert_eq!(fastc(&[name, "extra"]), (Some(2), String::new(), "usage: fastc version\n".into()), "{name} extra");
    }
}
