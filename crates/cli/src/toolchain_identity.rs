//! Driver identity only: not a complete toolchain fingerprint.
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use super::artifact_identity::Manifest;

fn resolve(driver: &OsStr, cwd: &Path, search: &[PathBuf]) -> io::Result<PathBuf> {
    let path = Path::new(driver);
    if path.components().count() != 1 || path.is_absolute() {
        return cwd.join(path).canonicalize();
    }
    for dir in search {
        let candidate = cwd.join(dir).join(path);
        if let Ok(metadata) = candidate.metadata() {
            if !metadata.is_file() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            return candidate.canonicalize();
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "compiler driver not found"))
}

pub(crate) fn driver_manifest(
    driver: &OsStr,
    cwd: &Path,
    search: &[PathBuf],
) -> io::Result<Manifest> {
    let resolved = resolve(driver, cwd, search)?;
    let mut manifest = Manifest::new(b"compiler-driver");
    manifest.field(b"command", driver.as_encoded_bytes());
    manifest.field(b"cwd", cwd.as_os_str().as_encoded_bytes());
    manifest.field(b"resolved", resolved.as_os_str().as_encoded_bytes());
    manifest.field(b"driver-bytes", &std::fs::read(resolved)?);
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_identity_detects_replacement() {
        let dir = std::env::temp_dir().join(format!(
            "fastc-driver-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .unwrap().as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let driver = dir.join("compiler");
        std::fs::write(&driver, b"version one").unwrap();
        let first = driver_manifest(driver.as_os_str(), &dir, &[]).unwrap();
        std::fs::write(&driver, b"version two").unwrap();
        let second = driver_manifest(driver.as_os_str(), &dir, &[]).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn missing_driver_is_not_an_identity() {
        let cwd = std::env::current_dir().unwrap();
        assert!(driver_manifest(OsStr::new("missing-driver"), &cwd, &[]).is_err());
    }
}
