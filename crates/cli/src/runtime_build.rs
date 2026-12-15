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

/// Unpack the embedded runtime once and compile it once per mode.
// Only generated-code feature defines are excluded. Keep every other flag,
// including sanitizers, debug, strict warnings and future unknown flags.
fn runtime_cflags(mode: Mode) -> Vec<&'static str> {
    cflags(mode).into_iter().filter(|flag| !matches!(*flag,
        "-DFC_SYMBOLIC" | "-DFC_PREDICATE" | "-DFC_SIMD" |
        "-DFC_SIMD_WIDE" | "-DFC_SIMD_MAX" | "-DFC_SIMD_MASK" |
        "-DFC_SIMD_UNROLL" | "-DFC_SIMD_NARROW" | "-DFC_SIMD_DIRECT_TUNE" |
        "-DFC_PIPELINE_LAYOUT"
    )).collect()
}

pub(crate) fn runtime_objects(mode: Mode) -> Result<Vec<PathBuf>, String> {
    // A `--fast` program links the release runtime (ADR 0099): the runtime
    // is compiled once and cached, so optimizing it costs nothing per build,
    // and a release build's objects are reused.
    let mode = if mode == Mode::Fast { Mode::Release } else { mode };
    let dir = runtime_dir();
    for (rel, text) in RUNTIME {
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
    let flags = runtime_cflags(mode);
    let identity = executable_cache::runtime_identity(mode)
        .map_err(|_| "cannot identify native toolchain".to_owned())?;
    let obj_dir = dir.join(format!("obj-v2-{:016x}", hash_of(&(flags.clone(), identity))));
    let mut objs = Vec::new();
    let mut misses = Vec::new();
    for (rel, _) in RUNTIME.iter().filter(|(r, _)| r.ends_with(".c")) {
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
            let (queue, dir, obj_dir, flags) = (&queue, &dir, &obj_dir, &flags);
            scope.spawn(move || -> Result<(), String> {
                loop {
                    let next = queue.lock().map_err(|_| "runtime queue poisoned")?.next();
                    let Some((rel, obj)) = next else { break };
                    let _lock = build_lock::acquire(&obj).map_err(|e| e.to_string())?;
                    if validate_path(&obj, false).map_err(|e| e.to_string())? { continue; }
                    let stage = NativeStage::new(obj_dir).map_err(|e| e.to_string())?;
                    let tmp = stage.path.join("object.o");
                    let out = Command::new(cc()).args(flags)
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
