//! A project's `fastc.toml` and `fastc.lock` as types (ADR 0051), and the
//! one edit `fastc add` makes to a manifest.
use super::manifest::{parse, quote, Section, Value};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Source {
    /// A directory, relative to the project.
    Path(String),
    /// A repository and a commit: a prefix in a manifest, all 40 digits in
    /// a lock.
    Git { url: String, rev: String },
}

impl Source {
    /// True when a lock entry (`self`, fully pinned) is what `wanted`
    /// asks for.
    pub(super) fn satisfies(&self, wanted: &Source) -> bool {
        match (self, wanted) {
            (Source::Path(a), Source::Path(b)) => a == b,
            (Source::Git { url: a, rev: full }, Source::Git { url: b, rev: prefix }) =>
                a == b && full.starts_with(prefix.as_str()),
            _ => false,
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            Source::Path(p) => format!("path {p}"),
            Source::Git { url, rev } => format!("{url} at {}", &rev[..rev.len().min(12)]),
        }
    }
}

pub(super) struct Dependency {
    pub name: String,
    pub source: Source,
}

pub(super) struct Manifest {
    /// `[package] entry`: the file `fastc run`, `build` and `check` use
    /// when given none, relative to the project; `main.fc` when unset.
    pub entry: Option<String>,
    pub dependencies: Vec<Dependency>,
    pub log: LogTable,
    pub databases: Vec<DatabaseTable>,
}

/// `[database.NAME]` (ADR 0083 section 2), or `[database]` for `main`.
#[derive(Debug, PartialEq)]
pub(super) struct DatabaseTable {
    pub name: String,
    pub engine: String,
    /// The folder of migration files, relative to the project.
    pub migrations: Option<String>,
    /// `sqlite_minimum = "3.37"`: the oldest library `open` accepts.
    pub sqlite_minimum: Option<i32>,
    pub exclusive: bool,
    pub line: usize,
}

/// `[log]` (ADR 0063, "Slice 4 as implemented"): std.log's defaults for
/// the program, each overridden by its environment variable when it runs,
/// and the level below which calls are left out when it's built.
#[derive(Debug, Default, PartialEq)]
pub(super) struct LogTable {
    /// Like `FASTC_LOG`: `warn,billing=debug`.
    pub level: Option<String>,
    /// `json`, `text` or `auto` (text on a terminal).
    pub format: Option<String>,
    pub max_event: Option<u64>,
    pub max_field: Option<u64>,
    pub buffer: Option<u64>,
    pub remove_below: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Locked {
    pub name: String,
    pub source: Source,
    /// The hash of a git package's files. A path package is code being
    /// edited alongside the project, so it has none.
    pub sha256: Option<String>,
    pub dependencies: Vec<String>,
}

/// A name a dependency can have: one import segment, and not `std`.
pub(super) fn valid_name(name: &str) -> bool {
    !name.contains('.') && name != "std" && fastc_syntax::module_path::ModulePath::parse(name).is_ok()
}

fn strings<'a>(section: &'a Section, file: &str, keys: &[&str]) -> Result<Vec<Option<&'a str>>, String> {
    for e in &section.entries {
        if !keys.contains(&e.key.as_str()) {
            return Err(format!("{file}:{}: `{}` isn't a setting of [{}]; the settings are {}",
                e.line, e.key, section.name, keys.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")));
        }
        if let Value::Int(n) = e.value {
            return Err(format!("{file}:{}: `{}` is a string: write `{} = \"{n}\"`", e.line, e.key, e.key));
        }
    }
    Ok(keys.iter().map(|k| section.entries.iter().find(|e| e.key == *k).and_then(|e| match &e.value {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    })).collect())
}

pub(super) fn read_manifest(text: &str, file: &str) -> Result<Manifest, String> {
    let mut dependencies = Vec::new();
    let mut log = LogTable::default();
    let mut databases: Vec<DatabaseTable> = Vec::new();
    let mut named = false;
    let mut entry = None;
    for section in parse(text, file)? {
        match (section.name.as_str(), section.many) {
            ("package", false) => {
                let values = strings(&section, file, &["name", "version", "entry"])?;
                if let Some(e) = section.entries.iter().find(|e| e.key == "entry") {
                    entry = Some(read_entry(values[2].unwrap_or_default(), file, e.line)?);
                }
                let name = values[0].ok_or_else(|| format!("{file}:{}: [package] needs `name = \"…\"`", section.line))?;
                if !valid_name(name) {
                    return Err(format!("{file}:{}: `{name}` can't name a package: use letters, digits and `_`, \
                        starting with a letter, and not a keyword", section.line));
                }
                named = true;
            }
            ("dependencies", false) => {
                for e in &section.entries {
                    dependencies.push(read_dependency(e, file)?);
                }
            }
            ("log", false) => log = read_log(&section, file)?,
            ("database", false) => databases.push(read_database("main", &section, file)?),
            (name, false) if name.starts_with("database.") => databases.push(read_database(&name["database.".len()..], &section, file)?),
            (other, _) => return Err(format!("{file}:{}: fastc.toml has [package], [dependencies], [log] and [database.NAME], not [{other}]", section.line)),
        }
    }
    if !named {
        return Err(format!("{file}: missing [package] with `name = \"…\"`"));
    }
    for (i, d) in databases.iter().enumerate() {
        if databases[..i].iter().any(|e| e.name == d.name) {
            return Err(format!("{file}:{}: database `{}` is named twice: [database] is [database.main]", d.line, d.name));
        }
    }
    Ok(Manifest { entry, dependencies, log, databases })
}

/// `entry = "src/main.fc"`: a `.fc` file inside the project, written as a
/// path from its folder, so it can't name a file elsewhere.
fn read_entry(path: &str, file: &str, line: usize) -> Result<String, String> {
    let inside = !path.is_empty() && Path::new(path).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !inside {
        return Err(format!("{file}:{line}: `entry` is a file inside the project, from its folder, like \"src/main.fc\", not `{path}`"));
    }
    if !path.ends_with(".fc") {
        return Err(format!("{file}:{line}: `entry` names a .fc file, not `{path}`"));
    }
    Ok(path.to_string())
}

const DATABASE_KEYS: [&str; 5] = ["engine", "migrations", "sqlite_minimum", "exclusive", "schema_policy"];

fn read_database(name: &str, section: &Section, file: &str) -> Result<DatabaseTable, String> {
    let mut t = DatabaseTable { name: name.to_string(), engine: "sqlite".into(), migrations: None, sqlite_minimum: None, exclusive: false, line: section.line };
    for e in &section.entries {
        let at = |message: String| format!("{file}:{}: {message}", e.line);
        match (e.key.as_str(), &e.value) {
            ("engine", Value::Str(s)) if s == "sqlite" || s == "postgres" => t.engine = s.clone(),
            ("engine", _) => return Err(at("`engine` is \"sqlite\" or \"postgres\"".into())),
            ("migrations", Value::Str(s)) => t.migrations = Some(relative_dir(s).map_err(|m| at(m.into()))?),
            ("sqlite_minimum", Value::Str(s)) => {
                let n = fastc_data::shape::version_number(s).filter(|n| *n >= 3_000_000)
                    .ok_or_else(|| at(format!("`sqlite_minimum` is a SQLite version, like \"3.37\", not \"{s}\"")))?;
                let compiler = fastc_data::sqlite_schema::version();
                if n > compiler.1 {
                    return Err(at(format!("`sqlite_minimum` is newer than the compiler's SQLite, {}, which checks the SQL", compiler.0)));
                }
                t.sqlite_minimum = Some(n);
            }
            ("exclusive", Value::Bool(b)) => t.exclusive = *b,
            ("exclusive", _) => return Err(at("`exclusive` is true or false".into())),
            ("schema_policy", Value::Str(s)) if s == "exact" => {}
            ("schema_policy", _) => return Err(at("`schema_policy` is \"exact\"; \"compatible\" arrives with ADR 0088".into())),
            (k, _) if DATABASE_KEYS.contains(&k) => return Err(at(format!("`{k}` is a string"))),
            (k, _) => return Err(at(format!("`{k}` isn't a setting of [database.{name}]; the settings are {}",
                DATABASE_KEYS.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")))),
        }
    }
    if t.engine == "postgres" {
        // ADR 0084 PG1: a PostgreSQL schema comes from its catalogue (PG5),
        // not from migrations the compiler runs.
        let refused = [(t.migrations.is_some(), "migrations", "a PostgreSQL database's schema is read from its catalogue (ADR 0084 PG5), not built from migrations; leave `migrations` out"),
            (t.sqlite_minimum.is_some(), "sqlite_minimum", "`sqlite_minimum` is for a SQLite database"),
            (t.exclusive, "exclusive", "`exclusive` compares a schema the migrations make, which a PostgreSQL database doesn't have yet (ADR 0084 PG5)")];
        if let Some((_, key, why)) = refused.iter().find(|r| r.0) {
            let line = section.entries.iter().find(|e| e.key == *key).map_or(section.line, |e| e.line);
            return Err(format!("{file}:{line}: {why}"));
        }
    }
    Ok(t)
}

/// A folder inside the project, written with `/`.
fn relative_dir(s: &str) -> Result<String, &'static str> {
    let p = Path::new(s);
    if s.is_empty() || p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return Err("`migrations` is a folder inside the project, like \"migrations/main\"");
    }
    Ok(s.trim_end_matches('/').to_string())
}

const LOG_KEYS: [&str; 6] = ["level", "format", "max_event", "max_field", "buffer", "remove_below"];

fn read_log(section: &Section, file: &str) -> Result<LogTable, String> {
    let mut t = LogTable::default();
    for e in &section.entries {
        let at = |message: String| format!("{file}:{}: {message}", e.line);
        let levels = super::log_build::LEVELS.join(", ");
        match (e.key.as_str(), &e.value) {
            ("level", Value::Str(s)) => t.level = Some(log_spec(s).map_err(at)?),
            ("format", Value::Str(s)) if ["json", "text", "auto"].contains(&s.as_str()) => t.format = Some(s.clone()),
            ("format", _) => return Err(at("`format` is \"json\", \"text\" or \"auto\" (text on a terminal)".into())),
            ("remove_below", Value::Str(s)) => {
                t.remove_below = Some(super::log_build::level_named(s).ok_or_else(|| at(format!("`remove_below` is a level: {levels}")))?);
            }
            ("max_event", Value::Int(n)) if (512..=8192).contains(n) => t.max_event = Some(*n),
            ("max_event", _) => return Err(at("`max_event` is a number of bytes from 512 to 8192".into())),
            ("max_field", Value::Int(n)) if *n >= 16 => t.max_field = Some(*n),
            ("max_field", _) => return Err(at("`max_field` is a number of bytes, at least 16".into())),
            ("buffer", Value::Int(n)) if *n <= 64 << 20 => t.buffer = Some(*n),
            ("buffer", _) => return Err(at("`buffer` is a number of bytes, at most 67108864 (64 MiB)".into())),
            ("level" | "remove_below", _) => return Err(at(format!("`{}` is a string, like \"warn\"", e.key))),
            (key, _) => return Err(at(format!("`{key}` isn't a setting of [log]; the settings are {}",
                LOG_KEYS.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")))),
        }
    }
    let event = t.max_event.unwrap_or(8192);
    let line = |key: &str| section.entries.iter().find(|e| e.key == key).map_or(section.line, |e| e.line);
    if t.max_field.is_some_and(|n| n > event) {
        return Err(format!("{file}:{}: `max_field` can't be over the largest event, {event} bytes", line("max_field")));
    }
    if t.buffer.is_some_and(|n| n < event) {
        return Err(format!("{file}:{}: `buffer` must hold the largest event, {event} bytes", line("buffer")));
    }
    Ok(t)
}

/// A `level` as `FASTC_LOG` reads it: a level, then `module=level` for
/// each module named, joined by commas.
fn log_spec(spec: &str) -> Result<String, String> {
    let parts: Vec<&str> = spec.split(',').collect();
    let help = "write a level, then `module=level` for each module, like \"warn,billing=debug\"";
    if parts.len() > 33 {
        return Err(format!("`level` names more than 32 modules; {help}"));
    }
    for part in &parts {
        let (module, level) = part.split_once('=').map_or((None, *part), |(m, l)| (Some(m), l));
        let module_ok = module.is_none_or(|m| !m.is_empty() && m.len() < 64
            && m.split('.').all(|w| w.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
                && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')));
        if !module_ok || super::log_build::level_named(level).is_none() {
            return Err(format!("`{part}` in `level`: {help}"));
        }
    }
    Ok(spec.to_string())
}

fn read_dependency(e: &super::manifest::Entry, file: &str) -> Result<Dependency, String> {
    let at = |message: String| format!("{file}:{}: {message}", e.line);
    if !valid_name(&e.key) {
        return Err(at(format!("`{}` can't name a dependency: imports use it, so it must be a module name, and not `std`", e.key)));
    }
    let Value::Table(fields) = &e.value else {
        return Err(at(format!("expected `{} = {{ git = \"…\", rev = \"…\" }}` or `{{ path = \"…\" }}`", e.key)));
    };
    let get = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    let keys: Vec<&str> = fields.iter().map(|(k, _)| k.as_str()).collect();
    let source = match keys.as_slice() {
        ["path"] => Source::Path(get("path").unwrap_or_default()),
        ["git", "rev"] | ["rev", "git"] => Source::Git { url: get("git").unwrap_or_default(), rev: get("rev").unwrap_or_default() },
        ["git"] => return Err(at(format!("`{}` needs a commit to pin: `rev = \"…\"`", e.key))),
        _ => return Err(at(format!("expected `{} = {{ git = \"…\", rev = \"…\" }}` or `{{ path = \"…\" }}`", e.key))),
    };
    if let Source::Git { rev, .. } = &source {
        if rev.len() < 7 || !rev.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(at(format!("`rev` is a commit, at least 7 hex digits; `fastc add {} --git … --rev {rev}` writes it", e.key)));
        }
    }
    Ok(Dependency { name: e.key.clone(), source })
}

pub(super) fn read_lock(text: &str, file: &str) -> Result<Vec<Locked>, String> {
    let mut out = Vec::new();
    for section in parse(text, file)? {
        let at = |m: &str| format!("{file}:{}: {m}; run `fastc sync` to rewrite the lock", section.line);
        if section.name != "package" || !section.many {
            return Err(at("a lock has only [[package]] tables"));
        }
        let values = strings(&section, file, &["name", "source", "rev", "sha256", "dependencies"])?;
        let name = values[0].ok_or_else(|| at("missing `name`"))?.to_string();
        let source = match values[1].ok_or_else(|| at("missing `source`"))? {
            s if s.starts_with("path+") => Source::Path(s["path+".len()..].to_string()),
            s if s.starts_with("git+") => Source::Git { url: s["git+".len()..].to_string(),
                rev: values[2].ok_or_else(|| at("missing `rev`"))?.to_string() },
            _ => return Err(at("`source` starts with path+ or git+")),
        };
        let sha256 = values[3].map(str::to_string);
        if matches!(source, Source::Git { .. }) && sha256.is_none() {
            return Err(at("missing `sha256`"));
        }
        if sha256.as_deref().is_some_and(|s| !super::package_fetch::is_sha256(s)) {
            return Err(at("`sha256` is 64 lowercase hex digits"));
        }
        if let Source::Git { rev, .. } = &source {
            if rev.len() < 40 || !rev.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
                return Err(at("`rev` is a full commit in lowercase hex"));
            }
        }
        let dependencies = match section.entries.iter().find(|e| e.key == "dependencies").map(|e| &e.value) {
            Some(Value::List(items)) => items.clone(),
            None => Vec::new(),
            Some(_) => return Err(at("`dependencies` is a list of names")),
        };
        out.push(Locked { name, source, sha256, dependencies });
    }
    Ok(out)
}

pub(super) fn write_lock(packages: &[Locked]) -> String {
    let mut out = String::from("# Generated by fastc. Do not edit.\n");
    for p in packages {
        out.push_str(&format!("\n[[package]]\nname = {}\n", quote(&p.name)));
        match &p.source {
            Source::Path(path) => out.push_str(&format!("source = {}\n", quote(&format!("path+{path}")))),
            Source::Git { url, rev } => out.push_str(&format!("source = {}\nrev = {}\n", quote(&format!("git+{url}")), quote(rev))),
        }
        if let Some(sha) = &p.sha256 {
            out.push_str(&format!("sha256 = {}\n", quote(sha)));
        }
        if !p.dependencies.is_empty() {
            let names: Vec<String> = p.dependencies.iter().map(|d| quote(d)).collect();
            out.push_str(&format!("dependencies = [{}]\n", names.join(", ")));
        }
    }
    out
}

/// The manifest with dependency `name` set to `line`: the line it had is
/// replaced, or the line added to [dependencies]. Every other line stays.
pub(super) fn set_dependency(text: &str, name: &str, line: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = |l: &str| l.trim_start().starts_with('[');
    let Some(start) = lines.iter().position(|l| l.trim() == "[dependencies]") else {
        let mut out = text.trim_end().to_string();
        out.push_str(&format!("\n\n[dependencies]\n{line}\n"));
        return out;
    };
    let end = lines[start + 1..].iter().position(|l| header(l)).map_or(lines.len(), |i| start + 1 + i);
    let existing = (start + 1..end).find(|&i| lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == name));
    match existing {
        Some(i) => lines[i] = line.to_string(),
        None => {
            let entry = |l: &str| { let t = l.trim(); !t.is_empty() && !t.starts_with('#') };
            let last = (start + 1..end).rev().find(|&i| entry(&lines[i])).unwrap_or(start);
            lines.insert(last + 1, line.to_string());
        }
    }
    lines.join("\n") + "\n"
}

pub(super) fn dependency_line(name: &str, source: &Source, note: Option<&str>) -> String {
    let body = match source {
        Source::Path(p) => format!("{{ path = {} }}", quote(p)),
        Source::Git { url, rev } => format!("{{ git = {}, rev = {} }}", quote(url), quote(rev)),
    };
    match note {
        Some(n) => format!("{name} = {body} # {n}"),
        None => format!("{name} = {body}"),
    }
}

/// `base` joined with `relative`, with `.` and `..` worked out without
/// touching the filesystem: how a path dependency's own path dependencies
/// are recorded relative to the project.
pub(super) fn join_lexically(base: &str, relative: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in Path::new(base).join(relative).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if parts.last().is_some_and(|p| p != "..") => { parts.pop(); }
            other => parts.push(other.as_os_str().to_string_lossy().into_owned()),
        }
    }
    if parts.is_empty() { ".".into() } else { parts.iter().collect::<PathBuf>().to_string_lossy().into_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_and_locks_round_trip() {
        let m = read_manifest("[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n\
            json = { git = \"https://x/json\", rev = \"3f2a9c1\" }\nshared = { path = \"../shared\" }\n", "fastc.toml").unwrap();
        assert_eq!(m.dependencies[0].source, Source::Git { url: "https://x/json".into(), rev: "3f2a9c1".into() });
        assert_eq!(m.dependencies[1].source, Source::Path("../shared".into()));
        let lock = vec![Locked { name: "json".into(), source: Source::Git { url: "https://x/json".into(),
            rev: "3f2a9c1e0b7d4a5f9e8c2b1a0d9f8e7c6b5a4d3c".into() }, sha256: Some("ab".repeat(32)),
            dependencies: vec!["text".into()] }];
        assert_eq!(read_lock(&write_lock(&lock), "fastc.lock").unwrap(), lock);
        assert!(lock[0].source.satisfies(&m.dependencies[0].source));
    }

    #[test]
    fn manifest_errors_name_the_line() {
        let error = |deps: &str| read_manifest(&format!("[package]\nname = \"app\"\n[dependencies]\n{deps}\n"), "fastc.toml").err().unwrap();
        assert_eq!(error("json = { git = \"u\" }"), "fastc.toml:4: `json` needs a commit to pin: `rev = \"…\"`");
        assert_eq!(error("std = { path = \"x\" }"),
            "fastc.toml:4: `std` can't name a dependency: imports use it, so it must be a module name, and not `std`");
        assert!(error("json = { git = \"u\", rev = \"main\" }").starts_with("fastc.toml:4: `rev` is a commit"));
        assert!(read_manifest("[package]\nname = \"app\"\nedition = \"1\"\n", "f").err().unwrap()
            .contains("`edition` isn't a setting of [package]"));
        assert_eq!(read_manifest("[package]\nname = \"app\"\nversion = 1\n", "f").err().unwrap(), "f:3: `version` is a string: write `version = \"1\"`");
    }

    #[test]
    fn the_entry_is_a_fc_file_inside_the_project() {
        let entry = |value: &str| read_manifest(&format!("[package]\nname = \"app\"\nentry = {value}\n"), "f").map(|m| m.entry);
        assert_eq!(read_manifest("[package]\nname = \"app\"\n", "f").unwrap().entry, None);
        assert_eq!(entry("\"src/main.fc\""), Ok(Some("src/main.fc".into())));
        assert_eq!(entry("\"./app.fc\""), Ok(Some("./app.fc".into())));
        for outside in ["../main.fc", "/etc/main.fc", "src/../../main.fc", ""] {
            assert_eq!(entry(&format!("\"{outside}\"")).err().unwrap(),
                format!("f:3: `entry` is a file inside the project, from its folder, like \"src/main.fc\", not `{outside}`"));
        }
        assert_eq!(entry("\"src/main.rs\"").err().unwrap(), "f:3: `entry` names a .fc file, not `src/main.rs`");
        assert_eq!(entry("1").err().unwrap(), "f:3: `entry` is a string: write `entry = \"1\"`");
    }

    #[test]
    fn the_log_table_is_checked_when_read() {
        let log = |body: &str| read_manifest(&format!("[package]\nname = \"app\"\n[log]\n{body}\n"), "fastc.toml").map(|m| m.log);
        let t = log("level = \"warn,billing.charge=debug\"\nformat = \"text\"\nmax_event = 4096\nmax_field = 1_024\nbuffer = 16384\nremove_below = \"info\"").unwrap();
        assert_eq!(t, LogTable { level: Some("warn,billing.charge=debug".into()), format: Some("text".into()), max_event: Some(4096),
            max_field: Some(1024), buffer: Some(16384), remove_below: Some(1) });
        assert_eq!(log("").unwrap(), LogTable::default());
        let error = |body: &str| log(body).err().unwrap();
        assert!(error("level = \"loud\"").starts_with("fastc.toml:4: `loud` in `level`"));
        assert!(error("level = \"warn,Billing=debug\"").contains("`Billing=debug` in `level`"));
        assert!(error("level = \"warn,=debug\"").contains("`=debug` in `level`"));
        assert_eq!(error("remove_below = \"verbose\""), "fastc.toml:4: `remove_below` is a level: debug, info, warn, error, off");
        assert!(error("max_event = 100").contains("from 512 to 8192"));
        assert!(error("max_event = \"4096\"").contains("from 512 to 8192"));
        assert!(error("max_field = 9000").contains("can't be over the largest event, 8192 bytes"));
        assert!(error("max_event = 1024\nbuffer = 1000").contains("must hold the largest event, 1024 bytes"));
        assert!(error("format = \"xml\"").contains("\"json\", \"text\" or \"auto\""));
        assert!(error("sink = \"file\"").contains("`sink` isn't a setting of [log]"));
        assert!(error("max_event = 4_").contains("expected a whole number"));
    }

    #[test]
    fn adding_a_dependency_keeps_every_other_line() {
        let text = "# mine\n[package]\nname = \"app\"\n\n[dependencies]\njson = { path = \"a\" } # old\n\n# after\n";
        assert_eq!(set_dependency(text, "json", "json = { path = \"b\" }"),
            "# mine\n[package]\nname = \"app\"\n\n[dependencies]\njson = { path = \"b\" }\n\n# after\n");
        assert_eq!(set_dependency(text, "util", "util = { path = \"u\" }"),
            "# mine\n[package]\nname = \"app\"\n\n[dependencies]\njson = { path = \"a\" } # old\nutil = { path = \"u\" }\n\n# after\n");
        assert_eq!(set_dependency("[package]\nname = \"app\"\n", "u", "u = { path = \"u\" }"),
            "[package]\nname = \"app\"\n\n[dependencies]\nu = { path = \"u\" }\n");
    }

    #[test]
    fn path_dependencies_join_lexically() {
        assert_eq!(join_lexically("../shared", "../util"), "../util");
        assert_eq!(join_lexically(".", "./lib/x"), "lib/x");
        assert_eq!(join_lexically("..", "../a"), "../../a");
    }
}
