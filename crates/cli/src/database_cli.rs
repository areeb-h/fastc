//! A project's databases (ADR 0083 section 2, DB3): `[database.NAME]` in
//! `fastc.toml`, each database's migrations run on a closed-off schema
//! database before checking, so its `sql` blocks are described against
//! the schema they make.
use super::project::read_manifest;
use fastc_data::project::{self, Databases};

/// Reads the databases of the project's `fastc.toml` (the entry file's
/// project, else the current folder's), builds their schemas, and gives
/// them to the checker. Without a manifest, or with one naming no
/// database, the program has the implicit `main`.
pub(super) fn load() -> Result<(), String> {
    let project = super::package_cli::project_dir();
    let path = project.join(super::package_cli::MANIFEST);
    if !path.is_file() {
        return Ok(());
    }
    let name = super::package_cli::project_file(super::package_cli::MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("can't read {name}: {e}"))?;
    let manifest = read_manifest(&text, &name)?;
    if manifest.databases.is_empty() {
        return Ok(());
    }
    let mut list = Vec::new();
    for t in &manifest.databases {
        let engine = fastc_data::engine(&t.engine).expect("checked by the manifest");
        let migrations = match &t.migrations {
            None => Vec::new(),
            Some(dir) => {
                let entries = std::fs::read_dir(project.join(dir))
                    .map_err(|e| format!("{name}:{}: database `{}`'s migrations folder {dir}: {e}", t.line, t.name))?;
                let mut files = Vec::new();
                for entry in entries {
                    let entry = entry.map_err(|e| format!("{dir}: {e}"))?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.ends_with(".sql") {
                        continue;
                    }
                    let text = std::fs::read_to_string(entry.path()).map_err(|e| format!("{dir}/{name}: {e}"))?;
                    files.push((name, text));
                }
                project::migrations(dir, files).map_err(|e| e.to_string())?
            }
        };
        let db = project::build(&t.name, engine, migrations, t.sqlite_minimum, t.exclusive)
            .map_err(|e| format!("{e} (when building database `{}`'s schema)", t.name))?;
        list.push(db);
    }
    project::set(Databases { list, declared: true });
    Ok(())
}

const USAGE: &str = "usage:
  fastc db validate                   build every database's schema from its migrations
  fastc db schema DATABASE            the schema DATABASE's migrations make, as require_schema compares it
  fastc db status DATABASE TARGET     the migrations TARGET has applied, those pending, and any drift
  fastc db migrate DATABASE TARGET    apply the pending migrations to TARGET, then check its schema";

/// `fastc db` (ADR 0083 section 12, DB3, experimental). `status` and
/// `migrate` open TARGET (a database file) through a small program built
/// with std.sqlite, so they run the application's own code on the
/// library it links, not the compiler's closed-off SQLite.
pub(super) fn run(args: &[String]) -> i32 {
    let databases = project::get();
    let named = |name: &str| -> Result<&project::Database, i32> {
        databases.named(name).ok_or_else(|| {
            eprintln!("error: there is no database `{name}`\nhelp: the databases are {}", databases.names().join(", "));
            2
        })
    };
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["validate"] => {
            for d in &databases.list {
                println!("database {}: {} migration{}, {} schema line{}, SQLite {} or newer", d.name, d.migrations.len(),
                    if d.migrations.len() == 1 { "" } else { "s" }, d.fingerprint.lines().count(),
                    if d.fingerprint.lines().count() == 1 { "" } else { "s" }, fastc_data::shape::version_text(d.minimum));
            }
            0
        }
        ["schema", name] => match named(name) {
            Ok(d) => {
                for line in d.fingerprint.lines() {
                    println!("{}", line.split_once('\t').map_or(line, |(_, l)| l));
                }
                0
            }
            Err(code) => code,
        },
        [verb @ ("status" | "migrate"), name, target] => match named(name) {
            Ok(d) => against(d, verb == &"migrate", target),
            Err(code) => code,
        },
        _ => {
            eprintln!("{USAGE}");
            2
        }
    }
}

/// The program `status` and `migrate` run: it opens the file named by
/// its argument as `database`, migrates it if asked, and prints what it
/// has applied and what `require_schema` finds, one tagged line each.
fn program(database: &str, migrate: bool) -> String {
    format!(r#"import std.sqlite.{{open, one, all, migrate, require_schema}}
import std.sql.{{SqlError}}
import std.process.{{args}}

type Applied(version: int, name: str, sha256: str)

fn go(path: str) fails SqlError {{
    db = open(path, database: "{database}")?
    {}
    found: int = one(db, "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'fastc_migrations'")?
    if found > 0 {{
        done: [Applied] = all(db, "SELECT version, name, sha256 FROM fastc_migrations ORDER BY version")?
        for a in done {{
            print("applied\t{{a.version}}\t{{a.name}}\t{{a.sha256}}")
        }}
    }}
    require_schema(db) catch e {{
        match e {{
            SchemaDrift(differences) => {{
                for d in differences {{
                    print("drift\t{{d}}")
                }}
            }}
            other => fail other
        }}
    }}
}}

fn main() {{
    a: [str] = args() catch []
    go(a[0]) catch e {{
        print("error\t{{e}}")
    }}
}}
"#, if migrate { "migrate(db)?" } else { "" })
}

fn against(d: &project::Database, migrate: bool, target: &str) -> i32 {
    let source = program(&d.name, migrate);
    // A path in the project folder, which need not exist: imports are std's.
    let path = std::env::current_dir().map(|p| p.join("fastc-db.fc").to_string_lossy().into_owned()).unwrap_or_else(|_| "fastc-db.fc".into());
    let parsed = fastc_syntax::parser::parse_module(&source);
    let c = match super::module_cli::automatic_cached(&path, &source, parsed).expect("the program imports std.sqlite") {
        Ok(c) => c,
        Err(code) => return code,
    };
    let bin = match super::executable_cache::get_or_build(&c, super::Mode::Release) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let out = match std::process::Command::new(&bin).arg(target).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: can't run the database program: {e}");
            return 1;
        }
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut applied = Vec::new();
    let mut drift = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["applied", version, name, sha] => applied.push((version.parse::<i64>().unwrap_or(-1), name.to_string(), sha.to_string())),
            ["drift", what] => drift.push(what.to_string()),
            ["error", message] => {
                eprintln!("error: {message}");
                return 1;
            }
            _ => {
                eprintln!("error: unexpected output from the database program: {line}");
                return 1;
            }
        }
    }
    if !out.status.success() {
        eprint!("{}", String::from_utf8_lossy(&out.stderr));
        return 1;
    }
    println!("database {}, at {target}", d.name);
    for m in &d.migrations {
        let file = &m.file;
        match applied.iter().find(|a| a.0 == i64::from(m.version)) {
            Some((_, _, sha)) if *sha == m.sha256 => println!("applied  {file}"),
            Some(_) => println!("changed  {file} (applied with another checksum)"),
            None => println!("pending  {file}"),
        }
    }
    for (version, name, _) in applied.iter().filter(|a| !d.migrations.iter().any(|m| i64::from(m.version) == a.0)) {
        println!("unknown  {version:04}_{name} (applied, but not in this project)");
    }
    let drift: Vec<&String> = drift.iter().filter(|w| !w.starts_with("migration ")).collect();
    for w in &drift {
        println!("drift    {w}");
    }
    let pending = d.migrations.iter().any(|m| !applied.iter().any(|a| a.0 == i64::from(m.version)));
    if drift.is_empty() && !pending && applied.len() == d.migrations.len() {
        println!("up to date");
        0
    } else {
        1
    }
}
