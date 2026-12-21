//! Writing a file the user named (`-o PATH`). A new or regular file is
//! built in a stage beside it and renamed over it, so nothing ever sees
//! half a file. A path that already holds something else that isn't a
//! directory or a symlink (a device such as `/dev/null`, a FIFO, a socket)
//! is written into in place, from a stage in the temporary directory:
//! renaming over it would replace the device itself, which with root's
//! rights would turn `/dev/null` into an ordinary file for every process
//! on the machine. A symlink is replaced, as before, and a directory is
//! refused by the rename.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// True when `dest` exists and is written into rather than replaced.
pub(crate) fn writes_in_place(dest: &Path) -> bool {
    fs::symlink_metadata(dest).is_ok_and(|m| {
        let t = m.file_type();
        !t.is_file() && !t.is_dir() && !t.is_symlink()
    })
}

/// Where to stage the output for `dest`: beside it, so the rename stays
/// on one file system, unless `dest` is written in place.
pub(crate) fn stage_parent(dest: &Path) -> PathBuf {
    if writes_in_place(dest) {
        return std::env::temp_dir();
    }
    dest.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf()
}

/// Moves the staged file `staged` to `dest`, renaming it over a new or
/// regular file and copying it into anything written in place.
pub(crate) fn publish(staged: &Path, dest: &Path) -> io::Result<()> {
    if writes_in_place(dest) {
        let result = write_into(dest, &fs::read(staged)?);
        let _ = fs::remove_file(staged);
        return result;
    }
    fs::rename(staged, dest)
}

/// Writes `bytes` into an existing `dest` without creating, truncating or
/// replacing it.
pub(crate) fn write_into(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    fs::OpenOptions::new().write(true).open(dest)?.write_all(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn fifo(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("fastc-output-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        let made = std::process::Command::new("mkfifo").arg(&path).status().unwrap();
        assert!(made.success());
        path
    }

    #[test]
    fn a_fifo_is_written_into_not_replaced() {
        use std::os::unix::fs::FileTypeExt;
        let path = fifo("publish");
        let reader = { let p = path.clone(); std::thread::spawn(move || fs::read(p).unwrap()) };
        assert!(writes_in_place(&path));
        assert_eq!(stage_parent(&path), std::env::temp_dir());
        let staged = std::env::temp_dir().join(format!("fastc-output-staged-{}", std::process::id()));
        fs::write(&staged, b"artifact").unwrap();
        publish(&staged, &path).unwrap();
        assert_eq!(reader.join().unwrap(), b"artifact");
        assert!(fs::symlink_metadata(&path).unwrap().file_type().is_fifo());
        assert!(!staged.exists());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn regular_files_and_new_paths_are_replaced_atomically() {
        let dir = std::env::temp_dir().join(format!("fastc-output-regular-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("app");
        assert!(!writes_in_place(&dest));
        assert_eq!(stage_parent(&dest), dir);
        fs::write(&dest, b"old").unwrap();
        assert!(!writes_in_place(&dest));
        let staged = dir.join("staged");
        fs::write(&staged, b"new").unwrap();
        publish(&staged, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"new");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_symlink_is_replaced_not_followed() {
        let dir = std::env::temp_dir().join(format!("fastc-output-link-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("target");
        fs::write(&target, b"keep").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(!writes_in_place(&link));
        let staged = dir.join("staged");
        fs::write(&staged, b"new").unwrap();
        publish(&staged, &link).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert_eq!(fs::read(&link).unwrap(), b"new");
        fs::remove_dir_all(dir).unwrap();
    }
}
