//! The packages a project depends on (ADR 0051): where each one's modules
//! are, and which packages each may import. The command line reads them
//! from `fastc.toml` and `fastc.lock`; the loader only follows them.
use std::path::{Path, PathBuf};

/// One package: the name imports use, its directory, and the names of the
/// packages its own modules may import.
pub struct Package {
    pub name: String,
    pub root: PathBuf,
    pub dependencies: Vec<String>,
}

/// The project's own dependencies, and every package in the locked tree.
#[derive(Default)]
pub struct Packages {
    pub dependencies: Vec<String>,
    pub list: Vec<Package>,
}

/// No packages: a file outside any project.
pub const NO_PACKAGES: Packages = Packages { dependencies: Vec::new(), list: Vec::new() };

/// The directory package module paths live under. Like `<std>`, it isn't a
/// real directory: a project path is absolute, so it can't name one, and C
/// names built from it can't collide with a project file's.
const PKG_ROOT: &str = "<pkg>";

/// A package's root module, imported by the package's name alone.
pub const ROOT_MODULE: &str = "lib.fc";

/// The file that makes a folder a project (ADR 0051).
pub const MANIFEST: &str = "fastc.toml";

/// The project `file` belongs to: the nearest folder at or above the
/// file's folder that holds `fastc.toml`, canonical. A file checked alone
/// resolves its imports from this folder, as the project's build does.
/// A manifest another user could have put there is not used: see
/// [`project_root_checked`]; this gives `None` for it.
pub fn project_root(file: &Path) -> Option<PathBuf> {
    project_root_checked(file).ok().flatten()
}

/// Why a `fastc.toml` found for a file isn't used.
#[derive(Debug, PartialEq)]
pub struct UntrustedManifest {
    pub message: String,
    pub help: String,
}

/// [`project_root`], or why the manifest it found can't be trusted.
///
/// On Unix a `fastc.toml` (and the `fastc.lock` beside it) decides which
/// files a build reads, so on a shared machine one that another user put
/// in a folder above the file, such as `/tmp`, could take over the
/// build. The manifest, the lock and their folder must belong to the
/// owner of `file` (or to root), the files mustn't be writable by
/// everyone, and the folder mustn't let everyone replace them (writable
/// by all without the sticky bit). A manifest in the current folder that
/// only its owner can write to is used as is: running fastc there says
/// that project is the one meant.
pub fn project_root_checked(file: &Path) -> Result<Option<PathBuf>, UntrustedManifest> {
    let dir = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Ok(dir) = std::fs::canonicalize(dir) else { return Ok(None) };
    for folder in dir.ancestors() {
        if folder.join(MANIFEST).is_file() {
            trusted(file, folder)?;
            return Ok(Some(folder.to_path_buf()));
        }
    }
    Ok(None)
}

#[cfg(unix)]
fn trusted(file: &Path, folder: &Path) -> Result<(), UntrustedManifest> {
    use std::os::unix::fs::MetadataExt;
    let Ok(here) = std::fs::metadata(folder) else { return Ok(()) };
    let shared = here.mode() & 0o002 != 0;
    let current = std::env::current_dir().ok().and_then(|d| std::fs::canonicalize(d).ok());
    if !shared && here.mode() & 0o020 == 0 && current.as_deref() == Some(folder) {
        return Ok(());
    }
    // The owner of the file being built, else of its folder.
    let owner = std::fs::metadata(file).or_else(|_| std::fs::metadata(file.parent().filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new(".")))).map(|m| m.uid()).ok();
    let ok = |uid: u32| uid == 0 || Some(uid) == owner;
    let manifest = folder.join(MANIFEST);
    let refuse = |what: String| Err(UntrustedManifest {
        message: format!("{} isn't used for {}: {what}", manifest.display(), file.display()),
        help: format!("a fastc.toml decides which files a build reads, so fastc uses one only if it belongs to you and only you can change it; \
            if this one is yours, fix its owner or permissions, or run fastc from {}; otherwise give the file a project of its own \
            (`fastc new`) or move it out from under {}", folder.display(), folder.display()),
    });
    if !ok(here.uid()) {
        return refuse(format!("its folder belongs to another user (uid {})", here.uid()));
    }
    if shared && here.mode() & 0o1000 == 0 {
        return refuse("its folder can be changed by every user".into());
    }
    for name in [MANIFEST, "fastc.lock"] {
        // A link, and the file it leads to, both count.
        let path = folder.join(name);
        let Ok(link) = std::fs::symlink_metadata(&path) else { continue };
        let target = if link.file_type().is_symlink() { std::fs::metadata(&path).ok() } else { None };
        for meta in std::iter::once(&link).chain(target.as_ref()) {
            if !ok(meta.uid()) {
                return refuse(format!("{name} belongs to another user (uid {})", meta.uid()));
            }
            if !meta.file_type().is_symlink() && meta.mode() & 0o002 != 0 {
                return refuse(format!("{name} can be changed by every user"));
            }
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn trusted(_file: &Path, _folder: &Path) -> Result<(), UntrustedManifest> {
    Ok(())
}

impl Packages {
    pub(crate) fn get(&self, name: &str) -> Option<&Package> {
        self.list.iter().find(|p| p.name == name)
    }

    /// The packages a module may import: the project's dependencies for a
    /// project module, a package's own for one of its modules.
    pub(crate) fn visible(&self, package: Option<&str>) -> &[String] {
        match package.and_then(|name| self.get(name)) {
            Some(p) => &p.dependencies,
            None if package.is_some() => &[],
            None => &self.dependencies,
        }
    }
}

/// Where module `relative` of package `name` sits in a loaded graph.
pub fn package_path(name: &str, relative: &Path) -> PathBuf {
    Path::new(PKG_ROOT).join(name).join(relative)
}

/// True for a module that came from a package.
pub fn is_package(path: &Path) -> bool {
    path.starts_with(PKG_ROOT)
}

/// The package a module belongs to, or `None` for a project or std module.
pub fn package_of(path: &Path) -> Option<&str> {
    path.strip_prefix(PKG_ROOT).ok()?.components().next()?.as_os_str().to_str()
}

/// The file a module imported as `qualified` is in, as messages name it:
/// `geo/shapes.fc` in the project, `lib.fc in package `json`` in a package.
pub fn source_name(qualified: &str, path: &Path) -> String {
    match package_of(path) {
        Some(name) => {
            let inside = path.strip_prefix(PKG_ROOT).ok().and_then(|p| p.strip_prefix(name).ok()).unwrap_or(path);
            format!("{} in package `{name}`", inside.display())
        }
        None => qualified.replace('.', "/") + ".fc",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_paths_name_their_package() {
        let path = package_path("json", Path::new("parse/value.fc"));
        assert!(is_package(&path));
        assert_eq!(package_of(&path), Some("json"));
        assert_eq!(package_of(Path::new("/home/a/main.fc")), None);
        assert!(!is_package(Path::new("<std>/net.fc")));
        assert_eq!(source_name("json", &package_path("json", Path::new(ROOT_MODULE))), "lib.fc in package `json`");
        assert_eq!(source_name("geo.shapes", Path::new("/p/geo/shapes.fc")), "geo/shapes.fc");
    }

    #[test]
    fn each_module_sees_only_its_own_dependencies() {
        let packages = Packages {
            dependencies: vec!["json".into()],
            list: vec![Package { name: "json".into(), root: PathBuf::new(), dependencies: vec!["text".into()] }],
        };
        assert_eq!(packages.visible(None), ["json"]);
        assert_eq!(packages.visible(Some("json")), ["text"]);
        assert!(packages.visible(Some("missing")).is_empty());
    }
}
