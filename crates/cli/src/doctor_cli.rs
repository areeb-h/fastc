use super::{cc, target_cpu_flag, terminal, VERSION};
use std::{env, fs, path::{Path, PathBuf}};

// Configuration-only inspection: no compiler execution, cache creation or writes.
pub(super) fn cmd_doctor(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("error: fastc doctor accepts no arguments");
        return 2;
    }
    let compiler = cc();
    let found = find_compiler(&compiler);
    println!("{}", terminal::heading(&format!("Fastc {VERSION}")));
    println!("Host: {} / {}", env::consts::OS, env::consts::ARCH);
    match env::current_exe() {
        Ok(path) => println!("Executable: {}", path.display()),
        Err(e) => println!("Executable: unavailable ({e})"),
    }
    println!("C compiler: {compiler}");
    if let Some(path) = &found {
        println!("  Found: {}", path.display());
    } else {
        println!("  Not found on PATH or at configured path");
    }
    match find_compiler("git") {
        Some(path) => println!("git (for git dependencies): {}", path.display()),
        None => println!("git (for git dependencies): not found on PATH; path dependencies still work"),
    }
    println!("Cache override: {}", env::var("FASTC_CACHE").unwrap_or_else(|_| "(default)".into()));
    println!("Optimization profile: {}", env::var("FASTC_OPT_PROFILE").unwrap_or_else(|_| "auto".into()));
    println!("CPU target: {}", target_cpu_flag().unwrap_or("portable"));
    println!("Note: compiler execution and cache writability are not tested.");
    if found.is_some() { 0 } else { 1 }
}

fn find_compiler(name: &str) -> Option<PathBuf> {
    if name.is_empty() { return None; }
    let path = Path::new(name);
    if path.is_absolute() || path.components().count() > 1 {
        return compiler_candidate(path);
    }
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths).find_map(|dir| compiler_candidate(&dir.join(path)))
    })
}

fn compiler_candidate(path: &Path) -> Option<PathBuf> {
    fn usable(path: &Path) -> bool {
        let Ok(meta) = fs::metadata(path) else { return false };
        if !meta.is_file() { return false; }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        { true }
    }
    if usable(path) { return Some(path.to_path_buf()); }
    #[cfg(windows)]
    if path.extension().is_none() {
        let candidate = path.with_extension("exe");
        if usable(&candidate) { return Some(candidate); }
    }
    None
}

#[test]
fn doctor_rejects_invalid_arguments_and_missing_compiler() {
    assert_eq!(cmd_doctor(&["--unknown".into()]), 2);
    assert!(find_compiler("").is_none());
    assert!(compiler_candidate(Path::new(".")).is_none());
}


