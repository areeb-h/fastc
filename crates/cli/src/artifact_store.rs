//! Local trusted cache publication primitive; not yet used in production.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::artifact_identity::Manifest;

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(crate) struct Staging {
    path: PathBuf,
}

impl Staging {
    pub(crate) fn new(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".stage-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub(crate) fn artifact(&self) -> PathBuf {
        self.path.join("artifact")
    }

    /// The caller must finish and close the artifact before publishing.
    /// A conflicting complete entry is not overwritten.
    pub(crate) fn publish(self, destination: &Path, manifest: &Manifest) -> io::Result<()> {
        if !self.artifact().is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "missing staged artifact"));
        }
        fs::write(self.path.join("manifest"), manifest.as_bytes())?;
        fs::rename(&self.path, destination)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn lookup(entry: &Path, manifest: &Manifest) -> Option<PathBuf> {
    let stored = fs::read(entry.join("manifest")).ok()?;
    let artifact = entry.join("artifact");
    (manifest.matches(&stored) && artifact.is_file()).then_some(artifact)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_and_cleanup() {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let entry = root.path.join("entry");
        let manifest = Manifest::new(b"test");
        let stage = Staging::new(&root.path).unwrap();
        let staged_path = stage.path.clone();
        assert!(lookup(&entry, &manifest).is_none());
        fs::write(stage.artifact(), b"complete").unwrap();
        stage.publish(&entry, &manifest).unwrap();
        assert!(!staged_path.exists());
        assert_eq!(fs::read(lookup(&entry, &manifest).unwrap()).unwrap(), b"complete");
        assert!(lookup(&entry, &Manifest::new(b"other")).is_none());

        let failed = Staging::new(&root.path).unwrap();
        let failed_path = failed.path.clone();
        assert!(failed.publish(&root.path.join("failed"), &manifest).is_err());
        assert!(!failed_path.exists());

        let competing = Staging::new(&root.path).unwrap();
        fs::write(competing.artifact(), b"replacement").unwrap();
        assert!(competing.publish(&entry, &manifest).is_err());
        assert_eq!(fs::read(lookup(&entry, &manifest).unwrap()).unwrap(), b"complete");
    }
}
