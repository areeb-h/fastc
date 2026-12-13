//! Validate only paths consumed by this invocation. Trusted local owner and
//! stable ancestors remain prerequisites; this is not a same-UID sandbox.
use super::{cache_dir, fs, Path};
use std::io::{self, ErrorKind};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
#[cfg(unix)]
static OWNER: std::sync::OnceLock<u32> = std::sync::OnceLock::new();

fn unsafe_path(path: &Path) -> io::Error {
    io::Error::new(ErrorKind::PermissionDenied, format!("unsafe cache path: {}", path.display()))
}

pub(super) fn prepare_cache() -> io::Result<()> {
    let root = cache_dir();
    if root.as_os_str().is_empty() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "set FASTC_CACHE or HOME"));
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(&root)?;
    let meta = fs::symlink_metadata(&root)?;
    if !meta.is_dir() { return Err(unsafe_path(&root)); }
    #[cfg(unix)]
    {
        if meta.mode() & 0o022 != 0 { return Err(unsafe_path(&root)); }
        let probe = root.join(format!(".owner-probe-{}", std::process::id()));
        let file = fs::OpenOptions::new().write(true).create_new(true).open(&probe)?;
        let owner = file.metadata().map(|m| m.uid());
        drop(file);
        fs::remove_file(probe)?;
        let owner = owner?;
        if meta.uid() != owner { return Err(unsafe_path(&root)); }
        let _ = OWNER.set(owner);
    }
    Ok(())
}

pub(super) fn validate_path(path: &Path, directory: bool) -> io::Result<bool> {
    let root = cache_dir();
    #[cfg(unix)]
    let owner = *OWNER.get().ok_or_else(|| io::Error::other("cache not initialized"))?;
    validate_under(&root, path, directory, #[cfg(unix)] owner)
}

pub(super) fn validate_under(root: &Path, path: &Path, directory: bool, #[cfg(unix)] owner: u32) -> io::Result<bool> {
    // Another fastc process may create the missing part of the path while
    // this walk is under way: a component turning up below a missing one.
    // Walk again, so everything that exists is still checked. Each race
    // means the first missing component now exists, so there can't be
    // more races than components. A file another process replaces during
    // the walk is a race too; a few more walks allow for those.
    let components = path.strip_prefix(root).map_or(0, |p| p.components().count());
    for _ in 0..=components + 8 {
        match walk(root, path, directory, #[cfg(unix)] owner)? {
            Walk::Present(present) => return Ok(present),
            Walk::Raced => continue,
        }
    }
    Err(unsafe_path(path))
}

enum Walk {
    Present(bool),
    /// A component exists below one that was missing, or a file was
    /// replaced while it was looked up.
    Raced,
}

fn walk(root: &Path, path: &Path, directory: bool, #[cfg(unix)] owner: u32) -> io::Result<Walk> {
    let relative = path.strip_prefix(root).map_err(|_| unsafe_path(path))?;
    let mut current = root.to_path_buf();
    let mut parts = relative.components().peekable();
    let mut present = true;
    loop {
        let is_dir = parts.peek().is_some() || directory || current == root;
        match fs::symlink_metadata(&current) {
            Ok(_) if !present => return Ok(Walk::Raced),
            Ok(m) => {
                if if is_dir { !m.is_dir() } else { !m.is_file() } {
                    return Err(unsafe_path(&current));
                }
                // No links left: another fastc process renamed its copy over
                // this file during the lookup. The path names the new one.
                #[cfg(unix)]
                if !is_dir && m.nlink() == 0 {
                    return Ok(Walk::Raced);
                }
                #[cfg(unix)]
                if m.uid() != owner || m.mode() & 0o022 != 0 || (!is_dir && m.nlink() != 1) {
                    return Err(unsafe_path(&current));
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound && current != root => present = false,
            Err(e) => return Err(e),
        }
        match parts.next() {
            Some(std::path::Component::Normal(name)) => current.push(name),
            Some(_) => return Err(unsafe_path(path)),
            None => return Ok(Walk::Present(present)),
        }
    }
}

#[cfg(all(test, unix))]
#[test]
fn targeted_validation_rejects_unsafe_used_paths() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let stage = super::NativeStage::new(&std::env::temp_dir()).unwrap();
    let root = &stage.path;
    let owner = fs::metadata(root).unwrap().uid();
    let file = root.join("artifact");
    assert!(!validate_under(root, &file, false, owner).unwrap());
    fs::write(&file, b"data").unwrap();
    assert!(validate_under(root, &file, false, owner).unwrap());
    let link = root.join("link");
    symlink(&file, &link).unwrap();
    assert!(validate_under(root, &link, false, owner).is_err());
    assert!(validate_under(root, &file, false, owner).unwrap());
    fs::hard_link(&file, root.join("hard")).unwrap();
    assert!(validate_under(root, &file, false, owner).is_err());
    fs::remove_file(root.join("hard")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(validate_under(root, &file, false, owner).is_err());
    symlink(root, root.join("alias")).unwrap();
    assert!(validate_under(root, &root.join("alias/artifact"), false, owner).is_err());
}
