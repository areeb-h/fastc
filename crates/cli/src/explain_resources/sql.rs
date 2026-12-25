//! `fastc explain sql` (ADR 0083 section 13, DB3, experimental): each
//! `sql` block's statement as the checker fixed it: its database and
//! number, its text with numbered parameters and their sources, how far
//! it was checked, its result columns with the level of what is known
//! about each and why, and the versioned features it uses; and each
//! database's engine and, for SQLite, the oldest version accepted with the feature that
//! sets it; in JSON, each statement's engine, effect and transaction.
//! A statement in a `transaction` block shows the statement that begins
//! it on its engine (`isolation` in JSON, ADR 0084 Revision 2), and
//! the row locks it takes (`locks`: strength, `OF` tables, wait), and
//! the `lock_timeout` and `statement_timeout` its blocks set, as written
//! (`lock_timeout_ms` and `statement_timeout_ms`, ADR 0084 PG3c).
//! Sources, never values.
use crate::symbols_cli::quote;
use fastc_data::engine::TransactionKind;
use fastc_data::ir::{Cardinality, DatabaseFacts, Effect, KeyOperation, Level, Statement};
use fastc_syntax::SourceFile;
use std::fmt::Write;

const USAGE: &str = "usage: fastc explain sql <file.fc> [--json]";

pub(super) fn run(args: &[String]) -> i32 {
    let json = args.iter().any(|a| a == "--json");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--json").collect();
    let [file] = rest.as_slice() else {
        eprintln!("{USAGE}");
        return 2;
    };
    let (path, src, prog, _, _) = match super::checked(file) {
        Ok(x) => x,
        Err(code) => return code,
    };
    let sf = SourceFile::new(path.clone(), src);
    print!("{}", if json { to_json(&path, &sf, &prog.statements, &prog.databases) } else { to_text(&sf, &prog.statements, &prog.databases) });
    0
}

/// `line 12` for an offset in the entry file; other modules' statements
/// give their byte offset.
fn place(sf: &SourceFile, file: u32, at: u32) -> (Option<usize>, u32) {
    if file == 0 { (Some(sf.line_of(at)), at) } else { (None, at) }
}

fn level_text(l: &Level) -> String {
    match l {
        Level::Proven => "proven".into(),
        Level::Incompatible { reason } => format!("incompatible: {reason}"),
        Level::Unknown { reason } => format!("unknown, checked on every row: {reason}"),
    }
}

fn level_json(l: &Level) -> String {
    match l {
        Level::Proven => "{\"level\":\"proven\"}".into(),
        Level::Incompatible { reason } => format!("{{\"level\":\"incompatible\",\"reason\":{}}}", quote(reason)),
        Level::Unknown { reason } => format!("{{\"level\":\"unknown\",\"reason\":{}}}", quote(reason)),
    }
}

fn cardinality(c: Option<Cardinality>) -> &'static str {
    match c {
        Some(Cardinality::One) => "one",
        Some(Cardinality::Maybe) => "maybe",
        Some(Cardinality::All) => "all",
        Some(Cardinality::Rows) => "rows",
        Some(Cardinality::Count) => "run",
        Some(Cardinality::Columns) => "columns",
        Some(Cardinality::Key(KeyOperation::Get)) => "get",
        Some(Cardinality::Key(KeyOperation::Require)) => "require",
        Some(Cardinality::Key(KeyOperation::Insert)) => "insert",
        Some(Cardinality::Key(KeyOperation::Update)) => "update",
        Some(Cardinality::Key(KeyOperation::Delete)) => "delete",
        None => "an Sql value",
    }
}

fn effect(e: &Effect) -> &'static str {
    match e {
        Effect::Read => "read",
        Effect::Write => "write",
        Effect::Schema => "schema",
        Effect::Unknown => "unknown",
    }
}

/// The block a statement runs in: `transaction` ("write"), `transaction
/// read`, `serializable`, `snapshot` or `read serializable`.
fn transaction(t: TransactionKind) -> &'static str {
    match t {
        TransactionKind::Write => "write",
        TransactionKind::Read => "read",
        TransactionKind::Serializable => "serializable",
        TransactionKind::Snapshot => "snapshot",
        TransactionKind::ReadSerializable => "read serializable",
    }
}

/// What the engine runs to begin the block a statement is in, which may
/// be weaker-sounding than the word written: SQLite runs every write form
/// as `BEGIN IMMEDIATE` (ADR 0084 Revision 2). A nested block is a
/// savepoint, at `depth` in its transaction.
fn isolation(engine: fastc_data::engine::EngineKind, t: TransactionKind, depth: u32) -> String {
    fastc_data::engine(engine.name()).map_or(String::new(), |e| if depth > 0 { e.savepoint(depth) } else { e.transaction(t) }.begin.join("; "))
}

/// A row lock as written: `FOR UPDATE OF a, b SKIP LOCKED`.
fn lock_text(l: &fastc_data::shape::Lock) -> String {
    let mut t = format!("FOR {}", l.strength);
    if !l.of.is_empty() {
        t.push_str(&format!(" OF {}", l.of.join(", ")));
    }
    if !l.wait.is_empty() {
        t.push(' ');
        t.push_str(&l.wait);
    }
    t
}

/// `SQLite 3.35.0 or newer (RETURNING, main #2)`, or the engine's name
/// for a database that isn't SQLite: the oldest SQLite says nothing there.
fn minimum_text(d: &DatabaseFacts) -> String {
    if d.engine != fastc_data::engine::EngineKind::Sqlite {
        return "PostgreSQL (std.postgres)".to_string();
    }
    let why = d.minimum_reason.as_ref().map_or("what std.sqlite calls".to_string(), |(f, at)| format!("{f}, {at}"));
    format!("SQLite {} or newer ({why})", fastc_data::shape::version_text(d.minimum))
}

fn to_text(sf: &SourceFile, statements: &[Statement], databases: &[DatabaseFacts]) -> String {
    let mut out = String::new();
    for d in databases {
        let _ = writeln!(out, "database {}: {}, {} migration{}", d.name, minimum_text(d), d.migrations.len(),
            if d.migrations.len() == 1 { "" } else { "s" });
    }
    if statements.is_empty() {
        out.push_str("no sql blocks\n");
    }
    for s in statements {
        let (line, at) = place(sf, s.site.file, s.site.start);
        let place = line.map_or(format!("offset {at}"), |l| format!("line {l}"));
        let _ = writeln!(out, "{} #{} ({place}), run as {}", s.database, s.number, cardinality(s.cardinality));
        // On one line, unless a `--` comment would then hide what follows it.
        let lines: Vec<String> = s.text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect();
        if lines.iter().any(|l| l.contains("--")) {
            for line in &lines {
                let _ = writeln!(out, "  {line}");
            }
        } else {
            let _ = writeln!(out, "  {}", lines.join(" "));
        }
        let _ = writeln!(out, "  checked: {}", s.checked);
        if let Some(t) = s.transaction {
            let words = if t.words().is_empty() { String::new() } else { format!(" {}", t.words()) };
            let _ = writeln!(out, "  in a `transaction{words}` block, begun with {}", isolation(s.engine, t, s.savepoint));
        }
        if s.lock_timeout_ms.is_some() || s.statement_timeout_ms.is_some() {
            let set: Vec<String> = [("lock_timeout", s.lock_timeout_ms), ("statement_timeout", s.statement_timeout_ms)].iter()
                .filter_map(|(w, ms)| ms.map(|ms| format!("{w} {ms}ms"))).collect();
            let _ = writeln!(out, "  limits: {} (until the block ends)", set.join(", "));
        }
        for l in &s.locks {
            let rows = if l.of.is_empty() { "of every table it reads" } else { "of the tables named" };
            let _ = writeln!(out, "  locks rows: {} ({rows}, until the block ends)", lock_text(l));
        }
        for p in &s.parameters {
            let (line, _) = self::place(sf, p.source.file, p.source.start);
            let source = &sf.text.get(p.source.start as usize..p.source.end as usize).filter(|_| p.source.file == 0).unwrap_or("…");
            let _ = writeln!(out, "  ?{} = {source} ({}, bound as {}){}", p.slot, p.fastc.name(), p.engine.0,
                line.map_or(String::new(), |l| format!(", line {l}")));
        }
        for c in &s.result {
            let into = match (&c.field, &c.target) {
                (Some(f), Some(t)) => format!(" -> {f}: {}", t.name()),
                (None, Some(t)) => format!(" -> {}", t.name()),
                _ => String::new(),
            };
            let null = match &c.target {
                Some(fastc_data::DataType::Optional(_)) => "NULL read as none".to_string(),
                _ => format!("not null {}", level_text(&c.not_null)),
            };
            let _ = writeln!(out, "  column {}{into}: type {}; {null}", c.name, level_text(&c.level));
        }
        if !s.features.is_empty() {
            let list: Vec<String> = s.features.iter().map(|(f, v)| format!("{f} (SQLite {v})")).collect();
            let _ = writeln!(out, "  uses: {}", list.join(", "));
        }
    }
    out
}

fn to_json(path: &str, sf: &SourceFile, statements: &[Statement], databases: &[DatabaseFacts]) -> String {
    let dbs: Vec<String> = databases.iter().map(|d| {
        let reason = d.minimum_reason.as_ref().map_or("null".into(), |(f, at)| format!("{{\"feature\":{},\"at\":{}}}", quote(f), quote(at)));
        format!("{{\"name\":{},\"engine\":{},\"minimum\":{},\"minimum_reason\":{reason},\"migrations\":{},\"exclusive\":{}}}",
            quote(&d.name), quote(d.engine.name()), quote(&fastc_data::shape::version_text(d.minimum)), d.migrations.len(), d.exclusive)
    }).collect();
    let items: Vec<String> = statements.iter().map(|s| {
        let (line, _) = place(sf, s.site.file, s.site.start);
        let params: Vec<String> = s.parameters.iter().map(|p| {
            let source = sf.text.get(p.source.start as usize..p.source.end as usize).filter(|_| p.source.file == 0).unwrap_or("");
            format!("{{\"slot\":{},\"source\":{},\"type\":{},\"engine_type\":{}}}", p.slot, quote(source), quote(&p.fastc.name()), quote(&p.engine.0))
        }).collect();
        let result: Vec<String> = s.result.iter().map(|c| format!("{{\"name\":{},\"field\":{},\"target\":{},\"type\":{},\"not_null\":{}}}",
            quote(&c.name), c.field.as_deref().map_or("null".into(), quote), c.target.as_ref().map_or("null".into(), |t| quote(&t.name())),
            level_json(&c.level), level_json(&c.not_null))).collect();
        let features: Vec<String> = s.features.iter().map(|(f, v)| format!("{{\"feature\":{},\"needs\":{}}}", quote(f), quote(v))).collect();
        format!("{{\"database\":{},\"engine\":{},\"number\":{},\"line\":{},\"run_as\":{},\"effect\":{},\"transaction\":{},\"isolation\":{},\"locks\":[{}],\"lock_timeout_ms\":{},\"statement_timeout_ms\":{},\"text\":{},\"checked\":{},\"parameters\":[{}],\"result\":[{}],\"features\":[{}]}}",
            quote(&s.database), quote(s.engine.name()), s.number, line.map_or("null".into(), |l| l.to_string()), quote(cardinality(s.cardinality)),
            quote(effect(&s.effect)), s.transaction.map_or("null".into(), |t| quote(transaction(t))),
            s.transaction.map_or("null".into(), |t| quote(&isolation(s.engine, t, s.savepoint))),
            s.locks.iter().map(|l| format!("{{\"strength\":{},\"of\":[{}],\"wait\":{}}}", quote(&l.strength),
                l.of.iter().map(|t| quote(t)).collect::<Vec<_>>().join(","), quote(&l.wait))).collect::<Vec<_>>().join(","),
            s.lock_timeout_ms.map_or("null".into(), |ms| ms.to_string()), s.statement_timeout_ms.map_or("null".into(), |ms| ms.to_string()),
            quote(&s.text),
            quote(&s.checked), params.join(","), result.join(","), features.join(","))
    }).collect();
    format!("{{\"schema\":\"fastc.explain.sql.v1\",\"file\":{},\"databases\":[{}],\"statements\":[{}]}}\n", quote(path), dbs.join(","), items.join(","))
}
