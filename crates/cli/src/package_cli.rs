//! `fastc new`, `add`, `sync` and `verify`, and the packages a build of a
//! project imports (ADR 0051).
use super::package_fetch::{bound, cached, cached_rev, fetch_git, tree_hash, Fetched};
use super::project::{dependency_line, join_lexically, read_lock, read_manifest, set_dependency, valid_name,
    write_lock, Locked, Manifest, Source};
use fastc_syntax::packages::{Package, Packages};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) use fastc_syntax::packages::MANIFEST;
const LOCK: &str = "fastc.lock";

/// An error and the help under it.
type Failure = (String, String);

fn fail(message: impl Into<String>, help: impl Into<String>) -> Failure {
    (message.into(), help.into())
}

fn report((message, help): Failure) -> i32 {
    eprintln!("error: {message}");
    if !help.is_empty() {
        eprintln!("help: {help}");
    }
    1
}

/// The entry of the project in the current folder, for `fastc run`,
/// `build` and `check` given no file: `[package] entry`, else `main.fc`.
/// `None` outside a project; an error when its `fastc.toml` is.
pub(super) fn project_entry() -> Result<Option<&'static str>, &'static str> {
    static ENTRY: std::sync::OnceLock<Result<Option<String>, String>> = std::sync::OnceLock::new();
    ENTRY.get_or_init(|| {
        if !Path::new(MANIFEST).is_file() {
            return Ok(None);
        }
        let manifest = project_manifest(Path::new(".")).map_err(|(message, _)| message)?;
        Ok(Some(manifest.entry.unwrap_or_else(|| "main.fc".into())))
    }).as_ref().map(Option::as_deref).map_err(String::as_str)
}

static PROJECT_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Settles which project a command works on: the one holding its entry
/// file (the first `.fc` argument), found as the nearest `fastc.toml` at
/// or above the file's folder; else the current folder. A file checked
/// alone from its own subfolder, as an editor does, so reads its
/// project's databases and log settings, as the project's build does.
/// A `fastc.toml` another user could have written stops the command
/// (`packages::project_root_checked`).
pub(super) fn settle_project(args: &[String]) {
    let entry = args.iter().take_while(|a| a.as_str() != "--").find(|a| a.ends_with(".fc"));
    let checked = |file: &str| match fastc_syntax::packages::project_root_checked(Path::new(file)) {
        Ok(found) => found,
        Err(refused) => std::process::exit(report(fail(refused.message, refused.help))),
    };
    let dir = match entry {
        Some(file) => checked(file).unwrap_or_else(|| PathBuf::from(".")),
        None => {
            if Path::new(MANIFEST).is_file() {
                checked("main.fc");
            }
            PathBuf::from(".")
        }
    };
    let _ = PROJECT_DIR.set(dir);
}

/// The folder of the project this command works on (see `settle_project`).
pub(super) fn project_dir() -> &'static Path {
    PROJECT_DIR.get().map_or(Path::new("."), |d| d.as_path())
}

/// How messages name a file of the project this command works on.
pub(super) fn project_file(file: &str) -> String {
    shown(project_dir(), file)
}

fn read_text(path: &Path) -> Result<String, Failure> {
    fs::read_to_string(path).map_err(|e| fail(format!("can't read {}: {e}", path.display()), ""))
}

/// How errors name a project file: plainly in the current folder.
fn shown(dir: &Path, file: &str) -> String {
    if dir == Path::new(".") { file.into() } else { dir.join(file).display().to_string() }
}

/// A project's own manifest, once the project is trusted
/// (`packages::project_trusted`). A package's manifest, read by
/// `manifest_at`, is trusted as the project that depends on it is.
pub(super) fn project_manifest(dir: &Path) -> Result<Manifest, Failure> {
    fastc_syntax::packages::project_trusted(dir).map_err(|u| (u.message, u.help))?;
    manifest_at(dir)
}

/// A failure as one message, its help on a line of its own.
pub(super) fn with_help((message, help): Failure) -> String {
    if help.is_empty() { message } else { format!("{message}\nhelp: {help}") }
}

fn manifest_at(dir: &Path) -> Result<Manifest, Failure> {
    read_manifest(&read_text(&dir.join(MANIFEST))?, &shown(dir, MANIFEST)).map_err(|m| fail(m, ""))
}

fn lock_at(dir: &Path) -> Result<Vec<Locked>, Failure> {
    let path = dir.join(LOCK);
    if !path.exists() {
        return Ok(Vec::new());
    }
    read_lock(&read_text(&path)?, &shown(dir, LOCK)).map_err(|m| fail(m, ""))
}

/// The lock, checked against the manifest: every dependency locked as the
/// manifest asks.
fn checked_lock(dir: &Path) -> Result<(Manifest, Vec<Locked>), Failure> {
    let manifest = project_manifest(dir)?;
    let lock = lock_at(dir)?;
    for d in &manifest.dependencies {
        match lock.iter().find(|l| l.name == d.name) {
            Some(l) if l.source.satisfies(&d.source) => {}
            Some(_) => return Err(fail(format!("fastc.toml changed `{}` since fastc.lock was written", d.name), "run `fastc sync`")),
            None => return Err(fail(format!("`{}` is in fastc.toml but not in fastc.lock", d.name), "run `fastc sync`")),
        }
    }
    checked_transitive(dir, &lock)?;
    Ok((manifest, lock))
}

/// Each locked package's own dependencies, as its fastc.toml asks, are
/// locked as it asks, the check `checked_lock` makes for the project's.
/// A package not fetched yet is left to `package_dir`, which refuses it.
fn checked_transitive(project: &Path, lock: &[Locked]) -> Result<(), Failure> {
    let stale = |m: String| fail(m, "run `fastc sync`");
    for l in lock {
        let Ok(dir) = package_dir(project, l) else { continue };
        let mut names = Vec::new();
        if dir.join(MANIFEST).is_file() {
            let theirs = manifest_at(&dir)?;
            let base = match &l.source { Source::Path(p) => p.clone(), Source::Git { .. } => String::new() };
            for d in theirs.dependencies {
                let source = match d.source {
                    Source::Path(p) if matches!(l.source, Source::Path(_)) => Source::Path(join_lexically(&base, &p)),
                    Source::Path(_) => return Err(fail(format!("package `{}` comes from git, so it can't depend on `{}` by path", l.name, d.name),
                        "a git package's dependencies come from git too")),
                    git => git,
                };
                match lock.iter().find(|x| x.name == d.name) {
                    Some(x) if x.source.satisfies(&source) => {}
                    _ => return Err(stale(format!("package `{}` needs `{}` as {}, which fastc.lock doesn't pin", l.name, d.name, source.describe()))),
                }
                names.push(d.name);
            }
        }
        let mut listed = l.dependencies.clone();
        names.sort();
        listed.sort();
        if names != listed {
            return Err(stale(format!("fastc.lock lists other dependencies for `{}` than its fastc.toml", l.name)));
        }
    }
    Ok(())
}

/// The packages a build of the project at `dir` imports, or `None` outside
/// a project. Builds work offline from the lock: a git package missing
/// from the cache is an error that says to run `fastc sync`.
pub(super) fn project_packages(dir: &Path) -> Result<Option<Packages>, Failure> {
    if !dir.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (manifest, lock) = checked_lock(dir)?;
    let mut list = Vec::new();
    for l in &lock {
        list.push(Package { name: l.name.clone(), root: package_dir(dir, l)?, dependencies: l.dependencies.clone() });
    }
    Ok(Some(Packages { dependencies: manifest.dependencies.into_iter().map(|d| d.name).collect(), list }))
}

fn package_dir(project: &Path, l: &Locked) -> Result<PathBuf, Failure> {
    match (&l.source, &l.sha256) {
        (Source::Path(p), _) => fs::canonicalize(project.join(p)).map_err(|e|
            fail(format!("package `{}` should be at {p}: {e}", l.name), "fix its path in fastc.toml, then run `fastc sync`")),
        (Source::Git { url, rev }, Some(sha)) => {
            let dir = cached(sha);
            if !dir.is_dir() {
                return Err(fail(format!("package `{}` isn't fetched yet", l.name), "run `fastc sync`"));
            }
            if !bound(url, rev, sha) {
                return Err(fail(format!("fastc.lock pins `{}` to sha256 {sha}, but the package cache has no record that {} has those files",
                    l.name, l.source.describe()),
                    "run `fastc sync`: it fetches that commit and checks it against fastc.lock; if they differ, the lock was edited, so restore it from version control"));
            }
            Ok(dir)
        }
        (Source::Git { .. }, None) => Err(fail(format!("fastc.lock has no sha256 for `{}`", l.name), "run `fastc sync`")),
    }
}

/// Resolves every dependency the manifest names, transitively. Entries the
/// lock already pins as the manifest asks are reused; only new or changed
/// ones are fetched. One source per name, or an error naming both.
fn resolve(project: &Path, manifest: &Manifest, old: &[Locked]) -> Result<Vec<Locked>, Failure> {
    struct Want { name: String, source: Source, by: String, from_git: bool }
    let mut queue: Vec<Want> = manifest.dependencies.iter().map(|d|
        Want { name: d.name.clone(), source: d.source.clone(), by: "the project".into(), from_git: false }).collect();
    let mut done: Vec<(Locked, String)> = Vec::new();
    while !queue.is_empty() {
        let want = queue.remove(0);
        if let Some((l, by)) = done.iter().find(|(l, _)| l.name == want.name) {
            if l.source.satisfies(&want.source) {
                continue;
            }
            return Err(fail(format!("two packages need different `{}`: {by} wants {}, {} wants {}",
                want.name, l.source.describe(), want.by, want.source.describe()),
                "one source per name: make them agree on one"));
        }
        if want.from_git && matches!(want.source, Source::Path(_)) {
            return Err(fail(format!("{} comes from git, so it can't depend on `{}` by path", want.by, want.name),
                "a git package's dependencies come from git too"));
        }
        let (source, sha256, dir) = match &want.source {
            Source::Path(p) => {
                let dir = fs::canonicalize(project.join(p)).map_err(|e|
                    fail(format!("{} depends on `{}` at {p}, which can't be read: {e}", want.by, want.name), ""))?;
                (want.source.clone(), None, dir)
            }
            Source::Git { url, rev } => match old.iter().find(|l| l.name == want.name && l.source.satisfies(&want.source)) {
                Some(l) if l.sha256.as_ref().is_some_and(|s| cached(s).is_dir() && locked_rev(&l.source).is_some_and(|r| bound(url, r, s))) =>
                    (l.source.clone(), l.sha256.clone(), cached(l.sha256.as_deref().unwrap_or_default())),
                Some(l) => {
                    let f = fetch_named(&want.name, url, rev, l.sha256.as_deref())?;
                    (Source::Git { url: url.clone(), rev: f.rev }, Some(f.sha256), f.dir)
                }
                None => {
                    let f = fetch_named(&want.name, url, rev, None)?;
                    (Source::Git { url: url.clone(), rev: f.rev }, Some(f.sha256), f.dir)
                }
            },
        };
        let mut dependencies = Vec::new();
        if dir.join(MANIFEST).is_file() {
            let theirs = manifest_at(&dir)?;
            let base = match &source { Source::Path(p) => p.clone(), Source::Git { .. } => String::new() };
            for d in theirs.dependencies {
                let source = match d.source {
                    Source::Path(p) => Source::Path(join_lexically(&base, &p)),
                    git => git,
                };
                dependencies.push(d.name.clone());
                queue.push(Want { name: d.name, source, by: format!("package `{}`", want.name),
                    from_git: matches!(want.source, Source::Git { .. }) });
            }
        }
        done.push((Locked { name: want.name, source, sha256, dependencies }, want.by));
    }
    let mut locked: Vec<Locked> = done.into_iter().map(|(l, _)| l).collect();
    locked.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(locked)
}

/// The commit a git lock entry pins.
fn locked_rev(source: &Source) -> Option<&str> {
    match source { Source::Git { rev, .. } => Some(rev), Source::Path(_) => None }
}

/// A git package, from the cache when this commit was fetched before.
fn fetch_named(name: &str, url: &str, rev: &str, expect: Option<&str>) -> Result<Fetched, Failure> {
    if let Some(f) = cached_rev(url, rev).filter(|f| expect.is_none_or(|e| e == f.sha256)) {
        return Ok(f);
    }
    eprintln!("fetching {name} ({})", &rev[..rev.len().min(12)]);
    fetch_git(url, rev, expect).map_err(|m| fail(m, ""))
}

fn sync_in(project: &Path) -> Result<usize, Failure> {
    let manifest = project_manifest(project)?;
    let old = lock_at(project)?;
    let locked = resolve(project, &manifest, &old)?;
    let text = write_lock(&locked);
    let path = project.join(LOCK);
    if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        fs::write(&path, text).map_err(|e| fail(format!("can't write {}: {e}", path.display()), ""))?;
    }
    Ok(locked.len())
}

fn in_project() -> Result<PathBuf, Failure> {
    let here = std::env::current_dir().map_err(|e| fail(format!("can't read the current folder: {e}"), ""))?;
    if !here.join(MANIFEST).is_file() {
        return Err(fail("there's no fastc.toml in this folder", "start a project with `fastc new <name>`"));
    }
    Ok(here)
}

pub(super) fn sync(args: &[String]) -> i32 {
    if !args.is_empty() {
        return report(fail("`fastc sync` takes no arguments", ""));
    }
    match in_project().and_then(|p| sync_in(&p)) {
        Ok(n) => { println!("fastc.lock is up to date: {n} package{}", if n == 1 { "" } else { "s" }); 0 }
        Err(f) => report(f),
    }
}

pub(super) fn verify(args: &[String]) -> i32 {
    if !args.is_empty() {
        return report(fail("`fastc verify` takes no arguments", ""));
    }
    let result = in_project().and_then(|project| {
        let (_, lock) = checked_lock(&project)?;
        for l in &lock {
            let dir = package_dir(&project, l)?;
            if let Some(expected) = &l.sha256 {
                let found = tree_hash(&dir).map_err(|m| fail(m, ""))?;
                if &found != expected {
                    return Err(fail(format!("package `{}` doesn't match fastc.lock: expected sha256 {expected}, found {found}", l.name),
                        format!("its cached files changed; remove {} and run `fastc sync`", dir.display())));
                }
            }
        }
        Ok(lock.len())
    });
    match result {
        Ok(n) => { println!("verified {n} package{} against fastc.lock", if n == 1 { "" } else { "s" }); 0 }
        Err(f) => report(f),
    }
}

pub(super) fn add(args: &[String]) -> i32 {
    match add_inner(args) {
        Ok(()) => 0,
        Err(f) => report(f),
    }
}

fn add_inner(args: &[String]) -> Result<(), Failure> {
    let usage = "fastc add <name> --git <url> [--rev <commit>] | fastc add <name> --path <dir>";
    let (name, mut git, mut rev, mut path) = (args.first().cloned(), None, None, None);
    let mut it = args.iter().skip(1);
    while let Some(flag) = it.next() {
        let value = it.next().cloned();
        match (flag.as_str(), value) {
            ("--git", Some(v)) => git = Some(v),
            ("--rev", Some(v)) => rev = Some(v),
            ("--path", Some(v)) => path = Some(v),
            _ => return Err(fail(format!("unexpected `{flag}`"), usage)),
        }
    }
    let Some(name) = name.filter(|n| !n.starts_with('-')) else { return Err(fail("`fastc add` needs a name", usage)) };
    if !valid_name(&name) {
        return Err(fail(format!("`{name}` can't name a dependency"),
            "imports use the name, so it's a module name: letters, digits and `_`, not a keyword or `std`"));
    }
    let project = in_project()?;
    if project.join(&name).with_extension("fc").exists() || project.join(&name).is_dir() {
        return Err(fail(format!("`{name}` would name both a dependency and a module in this folder"),
            "choose another name for the dependency"));
    }
    let (source, note) = match (git, rev, path) {
        (Some(url), rev, None) => {
            let asked = rev.unwrap_or_else(|| "HEAD".into());
            eprintln!("fetching {name} ({asked})");
            let f = fetch_git(&url, &asked, None).map_err(|m| fail(m, ""))?;
            let short = f.rev[..12].to_string();
            let note = (!f.rev.starts_with(asked.as_str())).then_some(asked);
            (Source::Git { url, rev: short }, note)
        }
        (None, None, Some(p)) => {
            if !project.join(&p).is_dir() {
                return Err(fail(format!("{p} isn't a folder"), "a path dependency is a folder of modules"));
            }
            (Source::Path(p), None)
        }
        _ => return Err(fail("give either --git (with an optional --rev) or --path", usage)),
    };
    // Refused before it is changed, not only by the sync after.
    fastc_syntax::packages::project_trusted(&project).map_err(|u| (u.message, u.help))?;
    let manifest_path = project.join(MANIFEST);
    let before = read_text(&manifest_path)?;
    let after = set_dependency(&before, &name, &dependency_line(&name, &source, note.as_deref()));
    fs::write(&manifest_path, &after).map_err(|e| fail(format!("can't write fastc.toml: {e}"), ""))?;
    if let Err(f) = sync_in(&project) {
        let _ = fs::write(&manifest_path, &before);
        return Err(f);
    }
    println!("added {name} ({})", source.describe());
    Ok(())
}

pub(super) fn new(args: &[String]) -> i32 {
    let [name] = args else { return report(fail("`fastc new` takes a project name", "fastc new todo_api")) };
    if !valid_name(name) {
        return report(fail(format!("`{name}` can't name a project"),
            "a project is also a package, imported by its name: letters, digits and `_`, starting with a letter"));
    }
    let dir = Path::new(name);
    if dir.exists() {
        return report(fail(format!("{name} already exists"), ""));
    }
    let manifest = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n");
    let main = "fn main() {\n    print(\"hello from fastc\")\n}\n";
    let result = fs::create_dir(dir)
        .and_then(|()| fs::write(dir.join(MANIFEST), manifest))
        .and_then(|()| fs::write(dir.join("main.fc"), main));
    match result {
        Ok(()) => { println!("created {name}/ with fastc.toml and main.fc\nrun it: cd {name} && fastc run"); 0 }
        Err(e) => report(fail(format!("can't create {name}: {e}"), "")),
    }
}
