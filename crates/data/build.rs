//! Builds SQLite into the compiler for the schema database (ADR 0083
//! DB3, section 7), with the configuration measured in
//! docs/native-data/db0-size.md. Uses only the C compiler and `ar`: no
//! crates, so `Cargo.lock` stays as it is and `--locked` builds offline.
use std::{env, path::PathBuf, process::Command};

/// The measured `-Os` configuration with column metadata and the trims,
/// plus no operating-system layer: `fastc_schema.c` supplies a file
/// system that opens nothing. Single-threaded: `sqlite_schema.rs` holds a
/// process-wide lock around every call, so no SQLite mutexes are needed.
const FLAGS: &[&str] = &[
    "-Os", "-w", "-fPIC", "-ffunction-sections", "-fdata-sections",
    "-DSQLITE_OS_OTHER=1", "-DSQLITE_THREADSAFE=0", "-DSQLITE_TEMP_STORE=3",
    "-DSQLITE_DQS=0", "-DSQLITE_DEFAULT_MEMSTATUS=0", "-DSQLITE_ENABLE_COLUMN_METADATA",
    "-DSQLITE_OMIT_LOAD_EXTENSION", "-DSQLITE_OMIT_SHARED_CACHE", "-DSQLITE_OMIT_DEPRECATED",
    "-DSQLITE_OMIT_UTF16", "-DSQLITE_OMIT_COMPLETE", "-DSQLITE_OMIT_GET_TABLE", "-DSQLITE_OMIT_TRACE",
    "-DSQLITE_OMIT_WAL", "-DSQLITE_UNTESTABLE",
];

fn main() {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("sqlite");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let cc = env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut objects = Vec::new();
    for name in ["sqlite3", "fastc_schema"] {
        let obj = out.join(format!("{name}.o"));
        let ok = Command::new(&cc).args(FLAGS).arg("-I").arg(&dir).arg("-c").arg(dir.join(format!("{name}.c")))
            .arg("-o").arg(&obj).status().unwrap_or_else(|e| panic!("running {cc}: {e}")).success();
        assert!(ok, "compiling {name}.c failed");
        objects.push(obj);
        println!("cargo:rerun-if-changed=sqlite/{name}.c");
    }
    let lib = out.join("libfastcsqlite.a");
    let _ = std::fs::remove_file(&lib);
    let ar = env::var("AR").unwrap_or_else(|_| "ar".into());
    assert!(Command::new(&ar).arg("rcs").arg(&lib).args(&objects).status().expect("ar").success(), "ar failed");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=fastcsqlite");
    println!("cargo:rerun-if-changed=sqlite/sqlite3.h");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=CC");
}
