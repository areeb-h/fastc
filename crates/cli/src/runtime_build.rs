//! The embedded C runtime: unpacked once into the cache, checked against
//! the embedded text, and compiled once per mode and toolchain.

use super::{build_lock, cache_dir, cc, cflags, executable_cache, fs, hash_of, validate_path,
    write_atomic, Command, Mode, NativeStage, Path, PathBuf, RUNTIME};

fn runtime_hash() -> u64 {
    hash_of(RUNTIME)
}

pub(crate) fn runtime_dir() -> PathBuf {
    cache_dir().join(format!("rt-{:016x}", runtime_hash()))
}

/// std.par's pool (ADR 0117), kept out of RUNTIME so that every other
/// program's runtime directory, objects and binary are what they were.
const PAR_RUNTIME: &[(&str, &str)] = &[
    ("include/fastc/par.h", include_str!("../../../runtime/include/fastc/par.h")),
    ("include/fastc/par_hooks.h", include_str!("../../../runtime/include/fastc/par_hooks.h")),
    ("src/par.c", include_str!("../../../runtime/src/par.c")),
];

/// A program that imports std.par says so in its C's first lines.
fn wants_par(c: &str) -> bool {
    c.lines().take_while(|l| l.starts_with("// fastc-")).any(|l| l == "// fastc-runtime: par")
}

/// The runtime objects and include directory for the generated C `c`:
/// with std.par's pool, built in a directory of its own, when it asks.
pub(crate) fn runtime_for(c: &str, mode: Mode) -> Result<(Vec<PathBuf>, PathBuf), String> {
    if !wants_par(c) {
        return Ok((runtime_objects(mode)?, runtime_dir().join("include")));
    }
    let dir = cache_dir().join(format!("rt-par-{:016x}", hash_of(&(RUNTIME, PAR_RUNTIME))));
    let objs = objects_in(&dir, &[RUNTIME, PAR_RUNTIME], mode, true)?;
    Ok((objs, dir.join("include")))
}

/// Unpack the embedded runtime once and compile it once per mode.
// Only generated-code feature defines are excluded. Keep every other flag,
// including sanitizers, debug, strict warnings and future unknown flags.
pub(crate) fn runtime_cflags(mode: Mode) -> Vec<&'static str> {
    cflags(mode).into_iter().filter(|flag| !matches!(*flag,
        "-DFC_SYMBOLIC" | "-DFC_PREDICATE" | "-DFC_SIMD" |
        "-DFC_SIMD_WIDE" | "-DFC_SIMD_MAX" | "-DFC_SIMD_MASK" |
        "-DFC_SIMD_UNROLL" | "-DFC_SIMD_NARROW" | "-DFC_SIMD_DIRECT_TUNE" |
        "-DFC_PIPELINE_LAYOUT"
    )).collect()
}

pub(crate) fn runtime_objects(mode: Mode) -> Result<Vec<PathBuf>, String> {
    // A `--fast` program links the release runtime (ADR 0103): the runtime
    // is compiled once and cached, so optimizing it costs nothing per build,
    // and a release build's objects are reused.
    objects_in(&runtime_dir(), &[RUNTIME], mode, false)
}

/// Unpacks `sources` into `dir` once, checking cached copies, and compiles
/// their C files once per mode. `par`: as for a program that imports
/// std.par (fastc/par_hooks.h first in every file; fastc/par_hooks.h says
/// why rt.c's fc_out_flush is renamed).
fn objects_in(dir: &Path, sources: &[&[(&'static str, &'static str)]], mode: Mode, par: bool) -> Result<Vec<PathBuf>, String> {
    let mode = if mode == Mode::Fast { Mode::Release } else { mode };
    for (rel, text) in sources.iter().copied().flatten() {
        let p = dir.join(rel);
        validate_path(&p, false).map_err(|e| e.to_string())?;
        match fs::symlink_metadata(&p) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err(format!("invalid cached runtime source: {}", p.display()));
                }
                if meta.len() != text.len() as u64 {
                    return Err(format!("cached runtime source has unexpected length: {}", p.display()));
                }
                use std::io::Read;
                let mut bytes = Vec::new();
                fs::File::open(&p).and_then(|f| f.take(text.len() as u64 + 1).read_to_end(&mut bytes))
                    .map_err(|e| e.to_string())?;
                if bytes != text.as_bytes() {
                    return Err(format!("cached runtime source differs from embedded source: {}", p.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                write_atomic(&p, text.as_bytes()).map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let mut flags = runtime_cflags(mode);
    if par {
        flags.extend(["-pthread", "-include", "fastc/par_hooks.h"]);
    }
    let identity = executable_cache::runtime_identity(mode)
        .map_err(|_| "cannot identify native toolchain".to_owned())?;
    let obj_dir = dir.join(format!("obj-v2-{:016x}", hash_of(&(flags.clone(), identity))));
    let mut objs = Vec::new();
    let mut misses = Vec::new();
    for (rel, _) in sources.iter().copied().flatten().filter(|(r, _)| r.ends_with(".c")) {
        let name = Path::new(rel).file_stem().unwrap().to_string_lossy();
        let obj = obj_dir.join(format!("{name}.o"));
        if !validate_path(&obj, false).map_err(|e| e.to_string())? {
            misses.push((*rel, obj.clone()));
        }
        objs.push(obj);
    }
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    let queue = std::sync::Mutex::new(misses.into_iter());
    let count = queue.lock().map_err(|_| "runtime queue poisoned")?.len().min(workers);
    std::thread::scope(|scope| -> Result<(), String> {
        let handles: Vec<_> = (0..count).map(|_| {
            let (queue, obj_dir, flags) = (&queue, &obj_dir, &flags);
            scope.spawn(move || -> Result<(), String> {
                loop {
                    let next = queue.lock().map_err(|_| "runtime queue poisoned")?.next();
                    let Some((rel, obj)) = next else { break };
                    let _lock = build_lock::acquire(&obj).map_err(|e| e.to_string())?;
                    if validate_path(&obj, false).map_err(|e| e.to_string())? { continue; }
                    let stage = NativeStage::new(obj_dir).map_err(|e| e.to_string())?;
                    let tmp = stage.path.join("object.o");
                    let rename = (par && rel == "src/rt.c").then_some("-Dfc_out_flush=fc_par_out_flush");
                    let out = Command::new(cc()).args(flags).args(rename)
                        .arg("-I").arg(dir.join("include"))
                        .arg("-c").arg(dir.join(rel)).arg("-o").arg(&tmp)
                        .output().map_err(|e| format!("can't run `{}`: {e}", cc()))?;
                    if !out.status.success() {
                        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
                    }
                    fs::rename(&tmp, &obj).map_err(|e| e.to_string())?;
                }
                Ok(())
            })
        }).collect();
        let mut result = Ok(());
        for handle in handles {
            let status = handle.join().unwrap_or_else(|_| Err("runtime worker panicked".into()));
            if result.is_ok() { result = status; }
        }
        result
    })?;
    Ok(objs)
}

// The embedded runtime must remain independent of generated-code feature
// defines. If this changes, revisit runtime_cflags before sharing objects.
#[cfg(test)]
mod runtime_flag_tests {
    use super::RUNTIME;

    #[test]
    fn runtime_does_not_depend_on_generated_code_flags() {
        for (path, source) in RUNTIME {
            for flag in [
                "FC_SYMBOLIC", "FC_PREDICATE", "FC_SIMD", "FC_PIPELINE_LAYOUT",
                "FASTC_OWNERSHIP_MOVE", "FASTC_PIPELINE_FUSION", "FASTC_OWNERSHIP_REUSE", "FASTC_STRING_MATCH",
            ] {
                assert!(!source.contains(flag),
                    "{path} depends on {flag}; revisit runtime cache isolation");
            }
        }
    }
}
