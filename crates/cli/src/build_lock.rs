//! Per-artifact advisory locks for cooperating local builders.
//! Lock files persist: unlinking a held lock would split the lock domain.
use super::{fs, validate_path, write_atomic, Path};
use std::io::{self, Read};

pub(super) fn acquire(artifact: &Path) -> io::Result<fs::File> {
    let mut name = artifact.as_os_str().to_os_string();
    name.push(".lock");
    let path = std::path::PathBuf::from(name);
    validate_path(&path, false)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(&path)?;
    validate_path(&path, false)?;
    file.lock()?;
    Ok(file)
}

pub(super) fn publish_source(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let _lock = acquire(path)?;
    if validate_path(path, false)? {
        let mut existing = Vec::new();
        fs::File::open(path)?.take(bytes.len() as u64 + 1).read_to_end(&mut existing)?;
        if existing == bytes { return Ok(()); }
        return Err(io::Error::new(io::ErrorKind::InvalidData,
            "cached generated source differs from expected bytes"));
    }
    write_atomic(path, bytes)
}
