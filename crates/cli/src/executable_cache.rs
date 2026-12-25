//! Exact declared-input manifests and atomic directory publication.
//! Native toolchain closure is not yet tracked; the cache is local and trusted.
use super::{artifact_identity::Manifest, build_c, build_lock, cache_dir, cc, cflags,
    fs, hash_of, validate_path, Mode, NativeStage, Path, PathBuf, RUNTIME};
use std::io::{self, Read};

// Preserve unset versus empty, and avoid lossy conversion of OS strings.
fn environment_field(m: &mut Manifest, name: &str, value: Option<&std::ffi::OsStr>) {
    m.field(b"environment-name", name.as_bytes());
    match value {
        Some(value) => m.field(b"environment-present", value.as_encoded_bytes()),
        None => m.field(b"environment-absent", b""),
    }
}

fn manifest(c: &str, mode: Mode) -> Manifest {
    let mut m = Manifest::new(b"native-executable-v9");
    m.field(b"generated-c", c.as_bytes());
    m.field(b"driver-command", cc().as_bytes());
    for name in ["PATH", "CPATH", "C_INCLUDE_PATH", "LIBRARY_PATH",
        "COMPILER_PATH", "GCC_EXEC_PREFIX", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET",
        "LD_LIBRARY_PATH", "LD_PRELOAD", "SOURCE_DATE_EPOCH"] {
        environment_field(&mut m, name, std::env::var_os(name).as_deref());
    }
    for flag in cflags(mode) {
        m.field(b"flag", flag.as_bytes());
    }
    m.field(b"link-policy", b"v1:gc-sections-release-linux;pie-relro-now-noexecstack-linux;lm");
    m.field(b"host-os", std::env::consts::OS.as_bytes());
    m.field(b"host-arch", std::env::consts::ARCH.as_bytes());
    for (name, source) in RUNTIME {
        m.field(b"runtime-name", name.as_bytes());
        m.field(b"runtime-source", source.as_bytes());
    }
    m
}

fn driver_version(m: &mut Manifest, stdout: &[u8], stderr: &[u8]) {
    m.field(b"driver-version-stdout", stdout);
    m.field(b"driver-version-stderr", stderr);
}

// Metadata is a change detector, not a cryptographic content fingerprint.
#[cfg(unix)]
fn driver_metadata(m: &mut Manifest, path: &Path) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let resolved = fs::canonicalize(path)?;
    let meta = fs::metadata(&resolved)?;
    m.field(b"driver-path", resolved.as_os_str().as_encoded_bytes());
    for value in [meta.dev(), meta.ino(), meta.size(), meta.mode() as u64,
        meta.mtime() as u64, meta.mtime_nsec() as u64,
        meta.ctime() as u64, meta.ctime_nsec() as u64] {
        m.field(b"driver-stat", &value.to_le_bytes());
    }
    Ok(())
}

#[cfg(unix)]
fn resolve_driver(command: &str) -> io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = Path::new(command);
    if command.contains('/') {
        return fs::canonicalize(path);
    }
    let search = std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
    for dir in std::env::split_paths(&search) {
        let candidate = dir.join(path);
        if fs::metadata(&candidate).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0) {
            return fs::canonicalize(candidate);
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "native compiler not found"))
}

fn lookup(entry: &Path, expected: &Manifest) -> io::Result<Option<PathBuf>> {
    lookup_with(entry, expected, validate_path)
}

fn lookup_with(entry: &Path, expected: &Manifest, validate: impl Fn(&Path, bool) -> io::Result<bool>) -> io::Result<Option<PathBuf>> {
    if !validate(entry, true)? { return Ok(None); }
    let path = entry.join("manifest");
    let bin = entry.join("artifact");
    if !validate(&path, false)? || !validate(&bin, false)? {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "incomplete executable cache entry"));
    }
    let mut stored = Vec::new();
    fs::File::open(path)?.take(expected.as_bytes().len() as u64 + 1).read_to_end(&mut stored)?;
    if !expected.matches(&stored) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "executable cache manifest mismatch"));
    }
    Ok(Some(bin))
}

fn report(e: io::Error) -> i32 {
    eprintln!("error: executable cache: {e}");
    1
}

pub(super) fn get_or_build(c: &str, mode: Mode) -> Result<PathBuf, i32> {
    let mut expected = manifest(c, mode);
    native_identity(&mut expected)?;
    let parent = cache_dir().join("bin-v9");
    let entry = parent.join(format!("{:016x}", hash_of(&expected.as_bytes())));
    if let Some(bin) = lookup(&entry, &expected).map_err(report)? { return Ok(bin); }
    let _lock = build_lock::acquire(&entry).map_err(report)?;
    if let Some(bin) = lookup(&entry, &expected).map_err(report)? { return Ok(bin); }
    let stage = NativeStage::new(&parent).map_err(report)?;
    build_c(c, mode, &stage.path.join("artifact"))?;
    super::write_atomic(&stage.path.join("manifest"), expected.as_bytes()).map_err(report)?;
    fs::rename(&stage.path, &entry).map_err(report)?;
    lookup(&entry, &expected).map_err(report)?.ok_or_else(|| report(io::Error::other("published entry missing")))
}

#[test]
fn manifest_tracks_source_and_mode() {
    let a = manifest("first", Mode::Release);
    assert_ne!(a, manifest("second", Mode::Release));
    assert_ne!(a, manifest("first", Mode::Debug));
}


#[test]
fn environment_identity_distinguishes_unset_empty_and_value() {
    let make = |value: Option<&std::ffi::OsStr>| {
        let mut m = Manifest::new(b"test");
        environment_field(&mut m, "CPATH", value);
        m
    };
    assert_ne!(make(None), make(Some(std::ffi::OsStr::new(""))));
    assert_ne!(make(Some(std::ffi::OsStr::new(""))),
        make(Some(std::ffi::OsStr::new("/headers"))));
}


#[test]
fn driver_version_changes_manifest() {
    let mut a = Manifest::new(b"test");
    let mut b = Manifest::new(b"test");
    driver_version(&mut a, b"compiler 1", b"");
    driver_version(&mut b, b"compiler 2", b"");
    assert_ne!(a, b);
}


#[cfg(unix)]
#[test]
fn driver_metadata_detects_size_change() {
    let path = std::env::temp_dir().join(format!("fastc-driver-stat-{}", std::process::id()));
    fs::write(&path, b"one").unwrap();
    let mut a = Manifest::new(b"test");
    driver_metadata(&mut a, &path).unwrap();
    fs::write(&path, b"longer").unwrap();
    let mut b = Manifest::new(b"test");
    driver_metadata(&mut b, &path).unwrap();
    fs::remove_file(path).unwrap();
    assert_ne!(a, b);
}


#[cfg(unix)]
#[test]
fn driver_metadata_detects_retargeted_symlink() {
    use std::os::unix::fs::symlink;
    let stage = NativeStage::new(&std::env::temp_dir()).unwrap();
    let first = stage.path.join("first");
    let second = stage.path.join("second");
    let link = stage.path.join("driver");
    fs::write(&first, b"same").unwrap();
    fs::write(&second, b"same").unwrap();
    symlink(&first, &link).unwrap();
    let mut a = Manifest::new(b"test");
    driver_metadata(&mut a, &link).unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&second, &link).unwrap();
    let mut b = Manifest::new(b"test");
    driver_metadata(&mut b, &link).unwrap();
    assert_ne!(a, b);
}

pub(super) fn native_identity(expected: &mut Manifest) -> Result<(), i32> {
    let cwd = std::env::current_dir().map_err(report)?;
    expected.field(b"working-directory", cwd.as_os_str().as_encoded_bytes());
    #[cfg(unix)]
    driver_metadata(expected, &resolve_driver(&cc()).map_err(report)?).map_err(report)?;
    #[cfg(unix)]
    {
        // Reuse discovery only under a stable, trusted local installation.
        // Re-resolve reported tools on every invocation.
        let data = native_fact(b"native-discovery-v1", discover_tools)?;
        let mut fields = data.split(|&b| b == 0);
        let version = fields.next().unwrap_or_default();
        expected.field(b"discovered-version", version);
        for tool in ["as", "ld"] {
            let name = fields.next().and_then(|b| std::str::from_utf8(b).ok())
                .filter(|s| !s.is_empty()).ok_or_else(|| report(io::Error::other("invalid discovery record")))?;
            expected.field(b"native-tool", tool.as_bytes());
            driver_metadata(expected, &resolve_driver(name).map_err(report)?).map_err(report)?;
        }
    }
    #[cfg(not(unix))]
    {
        let version = std::process::Command::new(cc()).arg("--version").output().map_err(report)?;
        if !version.status.success() { return Err(report(io::Error::other("native compiler version query failed"))); }
        driver_version(expected, &version.stdout, &version.stderr);
    }

    Ok(())
}

// Cache generated C separately from native executables. A hit skips checking
// and emission, but still passes through the native executable cache.
pub(super) fn generated_c(identity: &[u8], emit: impl FnOnce() -> Result<String, i32>)
    -> Result<String, i32> {
    #[cfg(not(unix))]
    { let _ = identity; emit() }
    #[cfg(unix)]
    {
        let mut expected = Manifest::new(b"module-generated-c-v1");
        expected.field(b"graph", identity);
        let exe = std::env::current_exe().map_err(report)?;
        driver_metadata(&mut expected, &exe).map_err(report)?;
        let options = super::emit_options();
        expected.field(b"emit-options", &[options.pipeline_layout as u8,
            options.ownership_move as u8, options.string_match as u8, options.ownership_borrow as u8, options.pipeline_fusion as u8, options.ownership_reuse as u8,
        options.bounds_affine as u8, options.overflow_blocks as u8, options.noalias as u8, options.loop_outline as u8, options.form_pointers as u8, options.loop_nest as u8, options.bounds_mask as u8, options.element_counters as u8, options.range_facts as u8, options.range_loops as u8, options.if_chain_else as u8]);
        let parent = cache_dir().join("module-c-v1");
        let entry = parent.join(format!("{:016x}", hash_of(&expected.as_bytes())));
        if let Some(path) = lookup(&entry, &expected).map_err(report)? {
            return fs::read_to_string(path).map_err(report);
        }
        let _lock = build_lock::acquire(&entry).map_err(report)?;
        if let Some(path) = lookup(&entry, &expected).map_err(report)? {
            return fs::read_to_string(path).map_err(report);
        }
        let c = emit()?;
        let stage = NativeStage::new(&parent).map_err(report)?;
        super::write_atomic(&stage.path.join("artifact"), c.as_bytes()).map_err(report)?;
        super::write_atomic(&stage.path.join("manifest"), expected.as_bytes()).map_err(report)?;
        fs::rename(&stage.path, &entry).map_err(report)?;
        Ok(c)
    }
}

pub(super) fn runtime_identity(mode: Mode) -> Result<Vec<u8>, i32> {
    let mut m = manifest("", mode);
    native_identity(&mut m)?;
    Ok(m.as_bytes().to_vec())
}

/// A fact about the native driver, computed once for each driver
/// installation, working directory and toolchain environment, and cached
/// under `tag`: tool discovery, and which flags the driver accepts.
#[cfg(unix)]
pub(super) fn native_fact(tag: &[u8], compute: impl FnOnce() -> Result<Vec<u8>, i32>) -> Result<Vec<u8>, i32> {
    let cwd = std::env::current_dir().map_err(report)?;
    let mut key = Manifest::new(tag);
    key.field(b"cwd", cwd.as_os_str().as_encoded_bytes());
    key.field(b"command", cc().as_bytes());
    for name in ["PATH", "CPATH", "C_INCLUDE_PATH", "LIBRARY_PATH",
        "COMPILER_PATH", "GCC_EXEC_PREFIX", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET",
        "LD_LIBRARY_PATH", "LD_PRELOAD", "SOURCE_DATE_EPOCH"] {
        environment_field(&mut key, name, std::env::var_os(name).as_deref());
    }
    driver_metadata(&mut key, &resolve_driver(&cc()).map_err(report)?).map_err(report)?;
    let tag = std::str::from_utf8(tag).map_err(|_| report(io::Error::other("invalid fact tag")))?;
    let parent = cache_dir().join(tag);
    let entry = parent.join(format!("{:016x}", hash_of(&key.as_bytes())));
    if let Some(path) = lookup(&entry, &key).map_err(report)? {
        return fs::read(path).map_err(report);
    }
    let _lock = build_lock::acquire(&entry).map_err(report)?;
    if let Some(path) = lookup(&entry, &key).map_err(report)? {
        return fs::read(path).map_err(report);
    }
    let data = compute()?;
    let stage = NativeStage::new(&parent).map_err(report)?;
    super::write_atomic(&stage.path.join("artifact"), &data).map_err(report)?;
    super::write_atomic(&stage.path.join("manifest"), key.as_bytes()).map_err(report)?;
    fs::rename(&stage.path, &entry).map_err(report)?;
    Ok(data)
}

#[cfg(unix)]
fn discover_tools() -> Result<Vec<u8>, i32> {
    let started = std::time::Instant::now();
    let version = std::process::Command::new(cc()).arg("--version").output().map_err(report)?;
    if !version.status.success() { return Err(report(io::Error::other("native compiler version query failed"))); }
    let mut m = Manifest::new(b"version");
    driver_version(&mut m, &version.stdout, &version.stderr);
    // Encode version bytes as hex so NUL can delimit the discovery record.
    let mut data = Vec::new();
    for byte in m.as_bytes() {
        data.extend_from_slice(format!("{byte:02x}").as_bytes());
    }
    super::timing("native_driver_version", started);
    for tool in ["as", "ld"] {
        let started = std::time::Instant::now();
        let output = std::process::Command::new(cc()).arg(format!("-print-prog-name={tool}")).output().map_err(report)?;
        if !output.status.success() { return Err(report(io::Error::other("native compiler tool query failed"))); }
        let name = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
        if name.is_empty() || name.contains(&0) { return Err(report(io::Error::other("invalid native tool name"))); }
        data.push(0);
        data.extend_from_slice(name);
        super::timing(if tool == "as" { "native_assembler_query" } else { "native_linker_query" }, started);
    }
    Ok(data)
}


/// Research-only object cache; same trusted native installation assumptions
/// as the executable cache. Exact manifests prevent short-hash aliasing.
#[cfg(test)]
pub(super) fn partition_object(c: &str, mode: Mode) -> Result<(PathBuf, bool), i32> {
    partition_object_with_identity(c, mode, &runtime_identity(mode)?)
}

#[cfg(test)]
pub(super) fn partition_object_with_identity(c: &str, mode: Mode, identity: &[u8]) -> Result<(PathBuf, bool), i32> {
    match probe_partition_object(c, identity)? {
        ObjectProbe::Hit(path) => Ok((path, true)),
        ObjectProbe::Miss(job) => compile_partition_object(c, mode, job),
    }
}

pub(super) struct ObjectJob { entry: PathBuf, expected: Manifest }
pub(super) enum ObjectProbe { Hit(PathBuf), Miss(ObjectJob) }

pub(super) fn probe_partition_object(c: &str, identity: &[u8]) -> Result<ObjectProbe, i32> {
    let mut expected = Manifest::new(b"partition-object-v1");
    expected.field(b"native", identity);
    expected.field(b"source", c.as_bytes());
    let parent = cache_dir().join("partition-object-v1");
    let entry = parent.join(format!("{:016x}", hash_of(&expected.as_bytes())));
    if let Some(path) = lookup(&entry, &expected).map_err(report)? { return Ok(ObjectProbe::Hit(path)); }
    Ok(ObjectProbe::Miss(ObjectJob { entry, expected }))
}

pub(super) fn compile_partition_object(c: &str, mode: Mode, job: ObjectJob) -> Result<(PathBuf, bool), i32> {
    let ObjectJob { entry, expected } = job;
    let parent = entry.parent().ok_or_else(|| report(io::Error::other("missing object parent")))?;
    let _lock = build_lock::acquire(&entry).map_err(report)?;
    if let Some(path) = lookup(&entry, &expected).map_err(report)? { return Ok((path, true)); }
    let stage = NativeStage::new(parent).map_err(report)?;
    let source = stage.path.join("unit.c");
    super::write_atomic(&source, c.as_bytes()).map_err(report)?;
    let started = std::time::Instant::now();
    let output = std::process::Command::new(cc()).args(cflags(mode))
        .arg("-I").arg(super::runtime_dir().join("include"))
        .args(super::extern_build::library_dirs(c).0)
        .arg("-c").arg(&source).arg("-o").arg(stage.path.join("artifact"))
        .output().map_err(report)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        match super::extern_build::explain(c, &stderr) {
            Some(errors) => eprintln!("{}", errors.join("\n\n")),
            None => eprintln!("{stderr}"),
        }
        return Err(1);
    }
    super::timing("partition_native_compile", started);
    fs::remove_file(source).map_err(report)?;
    super::write_atomic(&stage.path.join("manifest"), expected.as_bytes()).map_err(report)?;
    fs::rename(&stage.path, &entry).map_err(report)?;
    let path = lookup(&entry, &expected).map_err(report)?
        .ok_or_else(|| report(io::Error::other("published object missing")))?;
    Ok((path, false))
}


/// Cache the final experimental build against the exact loaded graph and native policy.
pub(super) fn partition_binary(graph: &[u8], mode: Mode,
    build: impl FnOnce(&Path) -> Result<(), i32>) -> Result<PathBuf, i32> {
    let mut expected = Manifest::new(b"partition-binary-v1");
    expected.field(b"graph", graph);
    expected.field(b"native", &runtime_identity(mode)?);
    #[cfg(unix)]
    driver_metadata(&mut expected, &std::env::current_exe().map_err(report)?).map_err(report)?;
    #[cfg(not(unix))]
    expected.field(b"compiler", &fs::read(std::env::current_exe().map_err(report)?).map_err(report)?);
    let options = super::emit_options();
    expected.field(b"emit-options", &[options.pipeline_layout as u8,
        options.ownership_move as u8, options.string_match as u8, options.ownership_borrow as u8, options.pipeline_fusion as u8, options.ownership_reuse as u8,
        options.bounds_affine as u8, options.overflow_blocks as u8, options.noalias as u8, options.loop_outline as u8, options.form_pointers as u8, options.loop_nest as u8, options.bounds_mask as u8, options.element_counters as u8, options.range_facts as u8, options.range_loops as u8, options.if_chain_else as u8]);
    let parent = cache_dir().join("partition-binary-v1");
    let entry = parent.join(format!("{:016x}", hash_of(&expected.as_bytes())));
    if let Some(path) = lookup(&entry, &expected).map_err(report)? { return Ok(path); }
    let _lock = build_lock::acquire(&entry).map_err(report)?;
    if let Some(path) = lookup(&entry, &expected).map_err(report)? { return Ok(path); }
    let stage = NativeStage::new(&parent).map_err(report)?;
    build(&stage.path.join("artifact"))?;
    super::write_atomic(&stage.path.join("manifest"), expected.as_bytes()).map_err(report)?;
    fs::rename(&stage.path, &entry).map_err(report)?;
    lookup(&entry, &expected).map_err(report)?
        .ok_or_else(|| report(io::Error::other("published binary missing")))
}


/// Advisory snapshots use the existing exact-manifest publication protocol.
/// Failure is a cache miss, never permission to skip semantic checking.
fn semantic_snapshot_manifest(identity: &[u8]) -> io::Result<Manifest> {
    let mut expected = Manifest::new(b"semantic-snapshot-v1");
    expected.field(b"graph", identity);
    let exe = std::env::current_exe()?;
    #[cfg(unix)]
    driver_metadata(&mut expected, &exe)?;
    #[cfg(not(unix))]
    expected.field(b"compiler", &fs::read(exe)?);
    Ok(expected)
}

#[cfg(test)]
fn read_semantic_snapshot(parent: &Path, identity: &[u8], max: usize) -> io::Result<Option<Vec<u8>>> {
    let expected = semantic_snapshot_manifest(identity)?;
    let entry = parent.join(format!("{:016x}", hash_of(&expected.as_bytes())));
    #[cfg(unix)]
    let owner = { use std::os::unix::fs::MetadataExt; fs::metadata(parent)?.uid() };
    let Some(path) = lookup_with(&entry, &expected, |path, directory|
        super::cache_paths::validate_under(parent, path, directory, #[cfg(unix)] owner))? else { return Ok(None); };
    let mut bytes = Vec::new();
    fs::File::open(path)?.take((max as u64).saturating_add(1)).read_to_end(&mut bytes)?;
    Ok((bytes.len() <= max).then_some(bytes))
}

#[test]
fn semantic_snapshot_storage_checks_identity_and_budget() {
    let stage = NativeStage::new(&std::env::temp_dir()).unwrap();
    let expected = semantic_snapshot_manifest(b"graph-a").unwrap();
    let entry = stage.path.join(format!("{:016x}", hash_of(&expected.as_bytes())));
    assert!(read_semantic_snapshot(&stage.path, b"graph-a", 16).unwrap().is_none());
    fs::create_dir(&entry).unwrap();
    fs::write(entry.join("manifest"), expected.as_bytes()).unwrap();
    fs::write(entry.join("artifact"), b"snapshot").unwrap();
    assert_eq!(read_semantic_snapshot(&stage.path, b"graph-a", 8).unwrap(), Some(b"snapshot".to_vec()));
    assert!(read_semantic_snapshot(&stage.path, b"graph-a", 7).unwrap().is_none());
    assert!(read_semantic_snapshot(&stage.path, b"graph-b", 16).unwrap().is_none());
    fs::write(entry.join("manifest"), b"wrong").unwrap();
    assert!(read_semantic_snapshot(&stage.path, b"graph-a", 16).is_err());
}


/// One advisory history slot per entry point and compiler identity.
/// Serialize readers and writers; never use these facts to authorize reuse.
pub(super) fn exchange_semantic_snapshot(entry_path: &Path, bytes: &[u8], max: usize)
    -> io::Result<Option<Vec<u8>>> {
    if bytes.len() > max { return Ok(None); }
    let expected = semantic_snapshot_manifest(entry_path.as_os_str().as_encoded_bytes())?;
    let parent = cache_dir().join("semantic-history-v1");
    let entry = parent.join(format!("{:016x}", hash_of(expected.as_bytes())));
    let _lock = build_lock::acquire(&entry)?;
    if let Some(path) = lookup(&entry, &expected)? {
        let mut prior = Vec::new();
        fs::File::open(&path)?.take((max as u64).saturating_add(1)).read_to_end(&mut prior)?;
        super::write_atomic(&path, bytes)?;
        return Ok((prior.len() <= max).then_some(prior));
    }
    let stage = NativeStage::new(&parent)?;
    super::write_atomic(&stage.path.join("artifact"), bytes)?;
    super::write_atomic(&stage.path.join("manifest"), expected.as_bytes())?;
    fs::rename(&stage.path, &entry)?;
    Ok(None)
}
