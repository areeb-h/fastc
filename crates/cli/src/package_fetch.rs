//! Fetching and hashing packages (ADR 0051). Git sources are cloned with
//! the system `git`; a package enters the cache, under its hash, only
//! after the hash is checked, so a present entry is a verified one.
use super::sha256::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn cache_root() -> PathBuf {
    super::cache_dir().join("pkg")
}

/// Where the package with this hash is cached. Anything but a SHA-256 in
/// lowercase hex names no entry, so a lock can't point outside the cache.
pub(super) fn cached(sha256: &str) -> PathBuf {
    if is_sha256(sha256) { cache_root().join(sha256) } else { cache_root().join("invalid") }
}

/// True for 64 lowercase hex digits, the form `tree_hash` writes.
pub(super) fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Where the cache records which tree a commit of a repository has:
/// `revs/<sha256 of the url>-<commit>` holds the tree's hash.
fn rev_index(url: &str) -> (PathBuf, String) {
    let mut h = Sha256::new();
    h.update(url.as_bytes());
    (cache_root().join("revs"), format!("{}-", h.hex()))
}

/// The cached package for a commit of `url` named by `rev`, a full commit
/// or a prefix of one, if it was fetched before: no network needed.
pub(super) fn cached_rev(url: &str, rev: &str) -> Option<Fetched> {
    let (dir, prefix) = rev_index(url);
    let wanted = format!("{prefix}{rev}");
    let mut found = None;
    for entry in fs::read_dir(&dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&wanted) {
            if found.is_some() {
                return None;
            }
            found = Some(name);
        }
    }
    let name = found?;
    let sha256 = fs::read_to_string(dir.join(&name)).ok()?.trim().to_string();
    if !is_sha256(&sha256) {
        return None;
    }
    let target = cached(&sha256);
    target.is_dir().then(|| Fetched { rev: name[prefix.len()..].to_string(), sha256, dir: target })
}

/// True when the cache records that commit `rev` of `url` has the files
/// hashed `sha256`, as `fetch_git` found when it fetched them. A cached
/// folder alone says only which files it holds, not where they came from,
/// so a lock entry is used only when its url, commit and hash agree here.
pub(super) fn bound(url: &str, rev: &str, sha256: &str) -> bool {
    let full_commit = matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    full_commit && cached_rev(url, rev).is_some_and(|f| f.rev == rev && f.sha256 == sha256)
}

fn record_rev(url: &str, f: &Fetched) {
    let (dir, prefix) = rev_index(url);
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join(format!("{prefix}{}", f.rev)), &f.sha256);
    }
}

/// The hash of a package's files: every file but `.git`, as sorted paths
/// with `/` separators, each followed by its length and its bytes.
pub(super) fn tree_hash(dir: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect(dir, dir, &mut files)?;
    files.sort();
    let mut h = Sha256::new();
    for (relative, path) in files {
        let bytes = fs::read(&path).map_err(|e| format!("can't read {}: {e}", path.display()))?;
        h.update(relative.as_bytes());
        h.update(&[0]);
        h.update(&(bytes.len() as u64).to_le_bytes());
        h.update(&bytes);
    }
    Ok(h.hex())
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("can't read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("can't read {}: {e}", dir.display()))?;
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        let kind = entry.file_type().map_err(|e| format!("can't read {}: {e}", path.display()))?;
        if kind.is_symlink() {
            return Err(format!("{} is a symbolic link; packages can't contain links, which could lead outside them",
                path.strip_prefix(root).unwrap_or(&path).display()));
        }
        if kind.is_dir() {
            collect(root, &path, out)?;
        } else {
            let relative: Vec<String> = path.strip_prefix(root).unwrap_or(&path).components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            out.push((relative.join("/"), path));
        }
    }
    Ok(())
}

pub(super) struct Fetched {
    pub rev: String,
    pub sha256: String,
    pub dir: PathBuf,
}

fn git(dir: Option<&Path>, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    if let Some(dir) = dir {
        command.arg("-C").arg(dir);
    }
    let output = command.args(["-c", "protocol.ext.allow=never", "-c", "advice.detachedHead=false"]).args(args)
        .env("GIT_TERMINAL_PROMPT", "0").output()
        .map_err(|e| format!("can't run git: {e}; git dependencies need git installed"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git {} failed: {}", args[0], stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Clones `url`, checks out `rev` and caches the files. With `expect`, the
/// hash must match it or nothing is cached.
pub(super) fn fetch_git(url: &str, rev: &str, expect: Option<&str>) -> Result<Fetched, String> {
    if url.starts_with('-') || rev.starts_with('-') {
        return Err(format!("`{url}` at `{rev}` isn't a repository and a commit"));
    }
    super::cache_paths::prepare_cache().map_err(|e| format!("unsafe or unavailable cache: {e}"))?;
    let root = cache_root();
    fs::create_dir_all(&root).map_err(|e| format!("can't create {}: {e}", root.display()))?;
    let stage = Stage::new(&root)?;
    let dir = stage.0.to_string_lossy().into_owned();
    git(None, &["clone", "--quiet", "--no-checkout", "--", url, &dir])?;
    let full = git(Some(&stage.0), &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{rev}^{{commit}}")])
        .map_err(|_| format!("{url} has no commit `{rev}`"))?;
    // A tag or branch may be named like a commit prefix, and git prefers
    // it: a hex rev must name the commit it starts.
    if rev.len() >= 7 && rev.bytes().all(|b| b.is_ascii_hexdigit()) && !full.starts_with(&rev.to_ascii_lowercase()) {
        return Err(format!("`{rev}` in {url} names a tag or branch at {}, not a commit starting `{rev}`; pin the commit",
            &full[..full.len().min(12)]));
    }
    git(Some(&stage.0), &["checkout", "--quiet", &full])?;
    fs::remove_dir_all(stage.0.join(".git")).map_err(|e| format!("can't clean the checkout: {e}"))?;
    let sha256 = tree_hash(&stage.0)?;
    if let Some(expected) = expect {
        if expected != sha256 {
            return Err(format!("{url} at {} doesn't match fastc.lock: expected sha256 {expected}, found {sha256}",
                &full[..12]));
        }
    }
    let target = cached(&sha256);
    if !target.exists() {
        fs::rename(&stage.0, &target).map_err(|e| format!("can't cache {url}: {e}"))?;
    }
    let fetched = Fetched { rev: full, sha256, dir: target };
    record_rev(url, &fetched);
    Ok(fetched)
}

/// A fresh directory in the cache, removed when dropped unless renamed.
struct Stage(PathBuf);

impl Stage {
    fn new(root: &Path) -> Result<Self, String> {
        for attempt in 0..100u32 {
            let path = root.join(format!(".fetch-{}-{attempt}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("can't create {}: {e}", path.display())),
            }
        }
        Err("can't create a directory to fetch into".into())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_hash_covers_names_and_contents_but_not_git() {
        let dir = std::env::temp_dir().join(format!("fastc-tree-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join("lib.fc"), "export fn f() -> int = 1\n").unwrap();
        fs::write(dir.join("sub/a.fc"), "").unwrap();
        let first = tree_hash(&dir).unwrap();
        fs::write(dir.join(".git/HEAD"), "x").unwrap();
        assert_eq!(tree_hash(&dir).unwrap(), first);
        fs::write(dir.join("sub/a.fc"), " ").unwrap();
        let changed = tree_hash(&dir).unwrap();
        assert_ne!(changed, first);
        fs::rename(dir.join("sub/a.fc"), dir.join("sub/b.fc")).unwrap();
        assert_ne!(tree_hash(&dir).unwrap(), changed);
        fs::remove_dir_all(&dir).unwrap();
    }
}
