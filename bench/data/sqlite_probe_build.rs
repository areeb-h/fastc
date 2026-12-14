//! Throwaway build script for bench/data/sqlite-size.sh (DB0, ADR 0083):
//! copied into a scratch copy of crates/cli as build.rs. Compiles the
//! amalgamation named by SQLITE_PROBE_SRC with SQLITE_PROBE_CFLAGS and links
//! it statically, the way a vendored SQLite would be built with the
//! compiler. Uses only the C compiler and ar, no crates.
use std::{env, path::PathBuf, process::Command};

fn main() {
    let src = PathBuf::from(env::var("SQLITE_PROBE_SRC").expect("SQLITE_PROBE_SRC"));
    let flags = env::var("SQLITE_PROBE_CFLAGS").expect("SQLITE_PROBE_CFLAGS");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cc = env::var("CC").unwrap_or_else(|_| "cc".into());
    let obj = out.join("sqlite3.o");
    let ok = Command::new(&cc).args(flags.split_whitespace()).arg("-c").arg(src.join("sqlite3.c")).arg("-o").arg(&obj)
        .status().expect("cc").success();
    assert!(ok, "compiling sqlite3.c failed");
    let lib = out.join("libfastcsqlite.a");
    let _ = std::fs::remove_file(&lib);
    assert!(Command::new("ar").arg("rcs").arg(&lib).arg(&obj).status().expect("ar").success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=fastcsqlite");
    println!("cargo:rustc-check-cfg=cfg(sqlite_colmeta)");
    if flags.contains("SQLITE_ENABLE_COLUMN_METADATA") {
        println!("cargo:rustc-cfg=sqlite_colmeta");
    }
    println!("cargo:rerun-if-env-changed=SQLITE_PROBE_SRC");
    println!("cargo:rerun-if-env-changed=SQLITE_PROBE_CFLAGS");
}
