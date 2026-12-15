//! DB0: both engines answer every question the language layer asks.

use fastc_data::engine::*;
use fastc_data::{engine, DataType};

fn both() -> [&'static dyn Engine; 2] {
    [engine("sqlite").unwrap(), engine("postgres").unwrap()]
}

#[test]
fn engines_are_found_by_their_fastc_toml_name() {
    for e in both() {
        assert_eq!(engine(e.name()).unwrap().kind(), e.kind());
    }
    assert!(engine("mysql").is_none());
}

#[test]
fn parameters_use_each_engines_syntax() {
    assert_eq!(engine("sqlite").unwrap().parameter(3), "?3");
    assert_eq!(engine("postgres").unwrap().parameter(3), "$3");
}

#[test]
fn every_scalar_type_has_an_answer_from_every_engine() {
    let scalars = [
        DataType::INT,
        DataType::Int { bits: 64, signed: false },
        DataType::Int { bits: 8, signed: false },
        DataType::FLOAT,
        DataType::Bool,
        DataType::Str,
        DataType::Bytes,
        DataType::Decimal { precision: 12, scale: 2 },
        DataType::Decimal { precision: 30, scale: 4 },
        DataType::Uuid,
        DataType::Date,
        DataType::Timestamp,
        DataType::DateTime,
        DataType::Interval,
        DataType::Json(Box::new(DataType::Str)),
        DataType::Array(Box::new(DataType::INT)),
    ];
    for e in both() {
        for t in &scalars {
            match e.bind(t) {
                Ok((engine_type, _)) => assert!(!engine_type.0.is_empty()),
                Err(r) => assert!(!r.message.is_empty() && !r.help.is_empty(), "{} {}", e.name(), t.name()),
            }
        }
    }
}

#[test]
fn secrets_are_never_bound_without_reveal() {
    for e in both() {
        let r = e.bind(&DataType::Secret(Box::new(DataType::Str))).unwrap_err();
        assert!(r.help.contains(".reveal()"));
        let r = e.bind(&DataType::optional(DataType::Secret(Box::new(DataType::Str)))).unwrap_err();
        assert!(r.help.contains(".reveal()"));
    }
}

#[test]
fn unsigned_64_is_range_checked_and_sqlite_refuses_nan() {
    for e in both() {
        assert_eq!(e.bind(&DataType::Int { bits: 64, signed: false }).unwrap().1, BindCheck::SignedRange);
    }
    assert_eq!(engine("sqlite").unwrap().bind(&DataType::FLOAT).unwrap().1, BindCheck::NotNan);
    assert_eq!(engine("postgres").unwrap().bind(&DataType::FLOAT).unwrap().1, BindCheck::None);
}

#[test]
fn decimals_follow_adr_0086() {
    let s = engine("sqlite").unwrap();
    assert_eq!(s.bind(&DataType::Decimal { precision: 18, scale: 2 }).unwrap().0 .0, "INTEGER");
    assert!(s.bind(&DataType::Decimal { precision: 19, scale: 2 }).is_err());
    let p = engine("postgres").unwrap();
    assert_eq!(p.bind(&DataType::Decimal { precision: 76, scale: 10 }).unwrap().0 .0, "numeric(76, 10)");
}

#[test]
fn arrays_bind_in_postgres_and_are_refused_in_sqlite_with_help() {
    let a = DataType::Array(Box::new(DataType::INT));
    assert_eq!(engine("postgres").unwrap().bind(&a).unwrap().0 .0, "bigint[]");
    assert!(engine("sqlite").unwrap().bind(&a).unwrap_err().help.contains("json_each"));
}

#[test]
fn transaction_control_is_refused_in_blocks() {
    for e in both() {
        for lead in [&["BEGIN"][..], &["COMMIT"], &["ROLLBACK"], &["SAVEPOINT", "X"], &["RELEASE"]] {
            assert!(e.refused_statement(lead).is_some(), "{} {:?}", e.name(), lead);
        }
        assert!(e.refused_statement(&["SELECT"]).is_none());
        assert!(e.refused_statement(&["INSERT", "INTO"]).is_none());
    }
    assert!(engine("sqlite").unwrap().refused_statement(&["ATTACH"]).is_some());
    assert!(engine("postgres").unwrap().refused_statement(&["SET", "TRANSACTION"]).is_some());
    assert!(engine("postgres").unwrap().refused_statement(&["SET", "SESSION"]).is_some());
}

#[test]
fn read_transactions_are_enforced_by_the_engine() {
    let s = engine("sqlite").unwrap().transaction(TransactionKind::Read);
    assert!(s.begin.iter().any(|x| x == "PRAGMA query_only = 1"));
    assert!(s.commit.iter().any(|x| x == "PRAGMA query_only = 0"));
    assert!(s.rollback.iter().any(|x| x == "PRAGMA query_only = 0"));
    let p = engine("postgres").unwrap().transaction(TransactionKind::Read);
    assert!(p.begin[0].ends_with("READ ONLY"));
    assert_eq!(engine("sqlite").unwrap().transaction(TransactionKind::Write).begin, ["BEGIN IMMEDIATE"]);
    assert!(engine("postgres").unwrap().transaction(TransactionKind::Serializable).begin[0].contains("SERIALIZABLE"));
}

#[test]
fn savepoints_roll_back_then_release() {
    for e in both() {
        let s = e.savepoint(2);
        assert!(s.begin[0].contains("fastc_2"));
        assert_eq!(s.rollback.len(), 2);
    }
}

#[test]
fn failures_are_classified() {
    let p = engine("postgres").unwrap();
    assert_eq!(p.classify("40001"), FailureKind::Retryable);
    assert_eq!(p.classify("40P01"), FailureKind::Retryable);
    assert_eq!(p.classify("25P02"), FailureKind::Aborted);
    assert_eq!(p.classify("23505"), FailureKind::Constraint);
    assert_eq!(p.classify("42601"), FailureKind::Other);
    let s = engine("sqlite").unwrap();
    assert_eq!(s.classify("SQLITE_BUSY"), FailureKind::Busy);
    assert_eq!(s.classify("SQLITE_CONSTRAINT_UNIQUE"), FailureKind::Constraint);
}

#[test]
fn describing_without_a_schema_is_the_engines_own() {
    // SQLite prepares on an empty database: syntax is still checked, and
    // a table is unresolved rather than an error.
    let s = engine("sqlite").unwrap();
    assert!(matches!(s.describe("SELECT 1"), Described::Ok(_)));
    assert!(matches!(s.describe("SELEC 1"), Described::SyntaxError { .. }));
    assert!(matches!(s.describe("SELECT title FROM books"), Described::Unresolved { .. }));
    // PostgreSQL describes from the catalogue lock (PG5), not yet built.
    assert_eq!(engine("postgres").unwrap().describe("SELECT 1"), Described::NotAvailable);
}

#[test]
fn schemas_are_built_by_their_engine() {
    use fastc_data::project::Migration;
    let m = Migration { version: 1, name: "books".into(), file: "migrations/main/0001_books.sql".into(),
        text: "CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT NOT NULL) STRICT;".into(),
        sha256: String::new(), destructive: None };
    let built = engine("sqlite").unwrap().build_schema(std::slice::from_ref(&m), 3_037_000).unwrap().unwrap();
    assert!(built.fingerprint.contains("books"));
    assert_eq!(built.schema.column("books", "title"), Some(("TEXT".into(), true, true)));
    assert_eq!(built.schema.table("books").unwrap().key().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["id"]);
    assert!(engine("sqlite").unwrap().build_schema(&[], 3_037_000).unwrap().is_none());
    // A PostgreSQL schema comes from its catalogue lock (PG5).
    assert!(engine("postgres").unwrap().build_schema(&[m], 0).unwrap().is_none());
    assert!(engine("postgres").unwrap().features("SELECT 1 RETURNING x").is_empty());
}

#[test]
fn quoting_differs_where_the_engines_do() {
    let s = engine("sqlite").unwrap().quoting();
    let p = engine("postgres").unwrap().quoting();
    assert!(s.backtick_and_bracket_identifiers && !p.backtick_and_bracket_identifiers);
    assert!(p.dollar_quoting && !s.dollar_quoting);
    assert!(p.nested_block_comments && !s.nested_block_comments);
    assert!(engine("postgres").unwrap().native_parameters().contains(&NativeParameter::DollarNumber));
    assert!(engine("sqlite").unwrap().native_parameters().contains(&NativeParameter::Colon));
}

#[test]
fn std_sqlite_runs_the_engines_transaction_statements() {
    // std/sqlite.c writes the statements in C; each must be the engine's
    // (ADR 0083 section 8), or a block would run what the checker didn't.
    let c = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../std/sqlite.c")).unwrap();
    let literal = |s: &str| format!("\"{s}\"");
    let s = engine("sqlite").unwrap();
    for kind in TransactionKind::ALL {
        let t = s.transaction(kind);
        for statement in t.begin.iter().chain(&t.commit).chain(&t.rollback) {
            assert!(c.contains(&literal(statement)), "std/sqlite.c doesn't run `{statement}` ({kind:?})");
        }
    }
    // A savepoint's depth is printed with `%d`; its rollback is one call.
    let p = s.savepoint(7);
    let numbered = |v: &[String]| v.join("; ").replace('7', "%d");
    for statements in [&p.begin, &p.commit, &p.rollback] {
        let text = numbered(statements);
        assert!(c.contains(&literal(&text)), "std/sqlite.c doesn't run `{text}`");
    }
}

#[test]
fn types_are_named_as_fastc_writes_them() {
    assert_eq!(DataType::Int { bits: 8, signed: false }.name(), "byte");
    assert_eq!(DataType::Int { bits: 16, signed: false }.name(), "u16");
    assert_eq!(DataType::INT.name(), "int");
    assert_eq!(DataType::FLOAT.name(), "float");
    assert_eq!(DataType::optional(DataType::Bytes).name(), "[byte]?");
}

#[test]
fn std_postgres_runs_the_engines_transaction_statements() {
    // std/postgres.c writes the statements in C; each must be the engine's
    // (ADR 0084 section 7 and Revision 2), in tx_begin's numbering.
    let c = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../std/postgres.c")).unwrap();
    let p = engine("postgres").unwrap();
    for kind in TransactionKind::ALL {
        let t = p.transaction(kind);
        assert_eq!(t.begin.len(), 1, "{kind:?}");
        let case = if kind == TransactionKind::Write { "default".to_string() } else { format!("case {}", kind.code()) };
        let line = format!("{case}: return \"{}\";", t.begin[0]);
        assert!(c.contains(&line), "std/postgres.c doesn't begin {kind:?} with `{line}`");
        assert_eq!((t.commit.as_slice(), t.rollback.as_slice()), (&["COMMIT".to_string()][..], &["ROLLBACK".to_string()][..]));
    }
    assert!(c.contains("\"COMMIT\"") && c.contains("\"ROLLBACK\""));
    let numbered = |v: &[String]| v.join("; ").replace('7', "%d");
    let s = p.savepoint(7);
    for statements in [&s.begin, &s.commit, &s.rollback] {
        let text = numbered(statements);
        assert!(c.contains(&format!("\"{text}\"")), "std/postgres.c doesn't run `{text}`");
    }
}

#[test]
fn the_revision_2_forms_run_what_each_engine_has() {
    let (s, p) = (engine("sqlite").unwrap(), engine("postgres").unwrap());
    let begin = |e: &dyn Engine, k| e.transaction(k).begin.join("; ");
    assert_eq!(begin(p, TransactionKind::Snapshot), "BEGIN ISOLATION LEVEL REPEATABLE READ");
    assert_eq!(begin(p, TransactionKind::ReadSerializable), "BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY DEFERRABLE");
    assert_eq!(begin(s, TransactionKind::Snapshot), begin(s, TransactionKind::Write));
    assert_eq!(begin(s, TransactionKind::ReadSerializable), begin(s, TransactionKind::Read));
    assert!(TransactionKind::ReadSerializable.read_only() && !TransactionKind::Snapshot.read_only());
}
