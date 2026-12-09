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
    wait_for_lock(&file, std::time::Duration::from_secs(120))?;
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

fn wait_for_lock(file: &fs::File, budget: std::time::Duration) -> io::Result<()> {
    use std::fs::TryLockError;
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut delay = Duration::from_millis(1);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) => {},
            Err(TryLockError::Error(e)) => return Err(e),
        }
        let remaining = budget.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "native artifact lock deadline exceeded"));
        }
        std::thread::sleep(delay.min(remaining));
        delay = (delay * 2).min(Duration::from_millis(32));
    }
}

#[cfg(all(test, unix))]
#[test]
fn lock_contention_has_deadline_and_recovers() {
    use std::time::Duration;
    let stage = super::NativeStage::new(&std::env::temp_dir()).unwrap();
    let path = stage.path.join("lock");
    let first = fs::File::create(&path).unwrap();
    let second = fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    first.lock().unwrap();
    assert_eq!(wait_for_lock(&second, Duration::ZERO).unwrap_err().kind(), io::ErrorKind::TimedOut);
    drop(first);
    wait_for_lock(&second, Duration::ZERO).unwrap();
}
