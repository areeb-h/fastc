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

/// The project a file in `dir` belongs to: the nearest folder at or above
/// `dir` that holds `fastc.toml`, canonical. With `ceiling`, the search
/// stops there. A file checked alone resolves its imports from this
/// folder, as the project's build does.
pub fn project_root(dir: &Path, ceiling: Option<&Path>) -> Option<PathBuf> {
    let dir = std::fs::canonicalize(dir).ok()?;
    for folder in dir.ancestors() {
        if folder.join(MANIFEST).is_file() {
            return Some(folder.to_path_buf());
        }
        if ceiling.is_some_and(|c| folder == c) {
            break;
        }
    }
    None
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
