//! The standard library: modules shipped inside the compiler (ADR 0043).
//! `import std.net` loads `std/net.fc` from the table below, never from disk.
use crate::module_path::ModulePath;
use std::path::{Path, PathBuf};

/// One std module: its name after `std.` and its source.
pub type StdSource = (&'static str, &'static str);

/// The std modules this compiler ships, embedded from the repository's
/// `std/` directory. Each is added with its own ADR.
pub const STD_SOURCES: &[StdSource] = &[
    ("action", include_str!("../../../std/action.fc")),
    ("auth", include_str!("../../../std/auth.fc")),
    ("crypto", include_str!("../../../std/crypto.fc")),
    ("fs", include_str!("../../../std/fs.fc")),
    ("html", include_str!("../../../std/html.fc")),
    ("http", include_str!("../../../std/http.fc")),
    ("io", include_str!("../../../std/io.fc")),
    ("json", include_str!("../../../std/json.fc")),
    ("log", include_str!("../../../std/log.fc")),
    ("math", include_str!("../../../std/math.fc")),
    ("memory", include_str!("../../../std/memory.fc")),
        ("net", include_str!("../../../std/net.fc")),
    ("par", include_str!("../../../std/par.fc")),
    ("postgres", include_str!("../../../std/postgres.fc")),
    ("process", include_str!("../../../std/process.fc")),
    ("property", include_str!("../../../std/property.fc")),
    ("secret", include_str!("../../../std/secret.fc")),
    ("sql", include_str!("../../../std/sql.fc")),
    ("sqlite", include_str!("../../../std/sqlite.fc")),
    ("time", include_str!("../../../std/time.fc")),
    ("uuid", include_str!("../../../std/uuid.fc")),
];

/// The std modules exporting a type (`types`) or a function named `name`,
/// for the help on a name nothing here declares: `std.secret`.
pub fn std_exporters(name: &str, types: bool) -> Vec<String> {
    let declares = |line: &str| {
        let line = line.strip_prefix("export ")?;
        let line = line.strip_prefix("builtin ").unwrap_or(line);
        let rest = if types { line.strip_prefix("type ") } else { line.strip_prefix("sync ").unwrap_or(line).strip_prefix("fn ") }?;
        let after = rest.strip_prefix(name)?.chars().next();
        (!after.is_some_and(|c| c.is_alphanumeric() || c == '_')).then_some(())
    };
    // Property tests import their own module.
    STD_SOURCES.iter().filter(|(module, src)| *module != "property" && src.lines().any(|l| declares(l).is_some()))
        .map(|(module, _)| format!("std.{module}")).collect()
}

/// The C shims std modules carry (ADR 0042, section 8), by module name:
/// pasted into the generated C of a program that imports the module.
/// In the order they are pasted: std.par's first, since its header
/// (fastc/par_hooks.h) must come before the runtime's headers and turns
/// std.http's `fork()` into std.par's; then std.sql's, since the engines'
/// use it.
const STD_SHIMS: &[(&str, &str)] = &[
    ("par", include_str!("../../../std/par.c")),
    ("sql", include_str!("../../../std/sql.c")),
    ("auth", include_str!("../../../std/auth.c")),
        ("crypto", include_str!("../../../std/crypto.c")),
    ("fs", include_str!("../../../std/fs.c")),
    ("http", include_str!("../../../std/http.c")),
    ("log", include_str!("../../../std/log.c")),
    ("math", include_str!("../../../std/math.c")),
        ("net", include_str!("../../../std/net.c")),
    ("process", include_str!("../../../std/process.c")),
    ("property", include_str!("../../../std/property.c")),
    ("time", include_str!("../../../std/time.c")),
    ("uuid", include_str!("../../../std/uuid.c")),

    ("sqlite", include_str!("../../../std/sqlite.c")),
    ("postgres", include_str!("../../../std/postgres.c")),
];

/// The C shim of the std module `name` (the part after `std.`), if it
/// has one.
pub fn std_shim_named(name: &str) -> Option<&'static str> {
    STD_SHIMS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The C shims of the std modules at `paths`, in the order they are pasted.
pub fn std_shims<'a>(paths: impl Iterator<Item = &'a Path>) -> Vec<&'static str> {
    let names: Vec<&str> = paths.filter(|p| is_std(p)).filter_map(|p| p.file_stem()?.to_str()).collect();
    STD_SHIMS.iter().filter(|(n, _)| names.contains(n)).map(|(_, c)| *c).collect()
}

/// The C shim of the std module at `path`, if it has one.
pub fn std_shim(path: &Path) -> Option<&'static str> {
    if !is_std(path) {
        return None;
    }
    let name = path.file_stem()?.to_str()?;
    STD_SHIMS.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// The directory std module paths live under. It isn't a real directory:
/// a project path is always absolute, so `<std>/net.fc` can't name one, and
/// C names built from it can't collide with a project file's.
const STD_ROOT: &str = "<std>";

/// The std module an import names, when its first segment is `std`:
/// `Some(Some(name))` for `std.net`, and `Some(None)` for a path that is
/// `std` alone or nested deeper, which can't name a std module.
pub fn std_import(path: &ModulePath) -> Option<Option<&str>> {
    match path.segments() {
        [first, name] if first == "std" => Some(Some(name)),
        [first, ..] if first == "std" => Some(None),
        _ => None,
    }
}

/// Where a std module's source sits in a loaded graph.
pub fn std_path(name: &str) -> PathBuf {
    Path::new(STD_ROOT).join(name).with_extension("fc")
}

/// True for a module that came from the standard library.
pub fn is_std(path: &Path) -> bool {
    path.starts_with(STD_ROOT)
}

/// A module's path relative to the project root, or its std or package
/// path, which is already relative. This is how snapshots, caches and
/// stable identities key a module, so they treat every module alike.
pub fn module_key<'a>(root: &Path, path: &'a Path) -> Option<&'a Path> {
    if is_std(path) || crate::packages::is_package(path) { Some(path) } else { path.strip_prefix(root).ok() }
}

/// The help for `import std.name` when no such module ships.
pub fn missing_help(name: &str, sources: &[StdSource]) -> String {
    if sources.is_empty() {
        return "this compiler ships no std modules yet".into();
    }
    let names: Vec<&str> = sources.iter().map(|(n, _)| *n).collect();
    match crate::diag::near_match(name, names.iter().copied()) {
        Some(m) => format!("did you mean `std.{m}`?"),
        None => format!("the std modules are {}", names.iter().map(|n| format!("`std.{n}`")).collect::<Vec<_>>().join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn std_paths_never_look_like_project_paths() {
        let root = Path::new("/home/project");
        let net = std_path("net");
        assert!(is_std(&net) && !net.is_absolute());
        assert_eq!(module_key(root, &net), Some(net.as_path()));
        assert_eq!(module_key(root, Path::new("/home/project/a/b.fc")), Some(Path::new("a/b.fc")));
        assert!(!is_std(Path::new("/home/project/std/net.fc")));
    }

    #[test]
    fn std_imports_are_one_level() {
        let parse = |s| ModulePath::parse(s).unwrap();
        assert_eq!(std_import(&parse("std.net")), Some(Some("net")));
        assert_eq!(std_import(&parse("std")), Some(None));
        assert_eq!(std_import(&parse("std.net.tcp")), Some(None));
        assert_eq!(std_import(&parse("geo.std")), None);
    }

    #[test]
    fn missing_module_help_names_what_exists() {
        assert_eq!(missing_help("net", &[]), "this compiler ships no std modules yet");
        let some = [("net", ""), ("sqlite", "")];
        assert_eq!(missing_help("nett", &some), "did you mean `std.net`?");
        assert_eq!(missing_help("json", &some), "the std modules are `std.net`, `std.sqlite`");
    }
}
