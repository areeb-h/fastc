//! SQLite's answers (ADR 0083 sections 3, 4, 6 and 8).

use crate::engine::*;
use crate::project::{LoadError, Migration};
use crate::sqlite_schema::{fingerprint, fingerprint_sql, MigrationError, SchemaDb};
use crate::types::DataType;

pub struct Sqlite;

fn refuse(message: impl Into<String>, help: impl Into<String>) -> Refusal {
    Refusal { message: message.into(), help: help.into() }
}

impl Engine for Sqlite {
    fn kind(&self) -> EngineKind {
        EngineKind::Sqlite
    }

    fn name(&self) -> &'static str {
        "sqlite"
    }

    fn title(&self) -> &'static str {
        "SQLite"
    }

    fn quoting(&self) -> Quoting {
        Quoting {
            double_quoted_identifiers: true,
            backtick_and_bracket_identifiers: true,
            escape_strings: false,
            dollar_quoting: false,
            nested_block_comments: false,
        }
    }

    fn parameter(&self, n: u32) -> String {
        format!("?{n}")
    }

    fn native_parameters(&self) -> &'static [NativeParameter] {
        &[NativeParameter::Question, NativeParameter::NumberedQuestion, NativeParameter::Colon, NativeParameter::At]
    }

    fn bind(&self, t: &DataType) -> Result<(EngineType, BindCheck), Refusal> {
        let ty = |s: &str| EngineType(s.into());
        match t {
            DataType::Int { bits: 64, signed: false } => Ok((ty("INTEGER"), BindCheck::SignedRange)),
            DataType::Int { .. } => Ok((ty("INTEGER"), BindCheck::None)),
            DataType::Bool => Ok((ty("INTEGER"), BindCheck::None)),
            DataType::Float { .. } => Ok((ty("REAL"), BindCheck::NotNan)),
            DataType::Str => Ok((ty("TEXT"), BindCheck::None)),
            DataType::Bytes => Ok((ty("BLOB"), BindCheck::None)),
            // 10^scale units in an INTEGER (ADR 0086 section 5).
            DataType::Decimal { precision, .. } if *precision <= 18 => Ok((ty("INTEGER"), BindCheck::None)),
            DataType::Decimal { .. } => Err(refuse(
                format!("{} has more digits than SQLite's 64-bit integers hold", t.name()),
                "store at most 18 digits in SQLite (ADR 0086 section 5), or use PostgreSQL's numeric",
            )),
            DataType::Optional(inner) => self.bind(inner),
            DataType::Secret(inner) => Err(refuse(
                format!("a Secret[{}] isn't bound without being revealed", inner.name()),
                "write `$(x.reveal())`, so storing the secret shows in the code",
            )),
            DataType::Json(_) => Ok((ty("TEXT"), BindCheck::None)),
            // Its 16 bytes, so keys stay 16 bytes and sort as the UUIDs do
            // (ADR 0100 section 6); a TEXT column of canonical text is read too.
            DataType::Uuid => Ok((ty("BLOB"), BindCheck::None)),
            DataType::Date | DataType::Timestamp | DataType::DateTime | DataType::Interval => Err(refuse(
                format!("SQLite has no {} type", t.name()),
                "bind its text or number form explicitly; the time mappings for SQLite are decided with their std modules",
            )),
            DataType::Array(_) => Err(refuse(
                "SQLite can't bind an array",
                "use `IN (SELECT value FROM json_each($(json.encode(ids))))` (ADR 0083 open question 1)",
            )),
            DataType::Record { .. } | DataType::Enum { .. } => Err(refuse(
                format!("{} can't be bound as one value", t.name()),
                "bind its fields, or `$(json.encode(x))`",
            )),
        }
    }

    fn refused_statement(&self, leading: &[&str]) -> Option<Refusal> {
        let first = leading.first().copied().unwrap_or("");
        let second = leading.get(1).copied().unwrap_or("");
        match first {
            "BEGIN" | "COMMIT" | "END" | "ROLLBACK" | "SAVEPOINT" | "RELEASE" => Some(refuse(
                format!("`{first}` controls the transaction, which a `transaction` block does"),
                "write `transaction db as tx { … }`: its writes are kept when the block ends and undone when it fails",
            )),
            "ATTACH" | "DETACH" => Some(refuse(format!("`{first}` reaches another database file"), "open it as its own database")),
            // `VACUUM schema INTO file` too: INTO in either place.
            "VACUUM" if second == "INTO" || leading.get(2).copied() == Some("INTO") =>
                Some(refuse("`VACUUM INTO` writes another file", "copy the database file instead; a connection refuses it when running too")),
            _ => None,
        }
    }

    fn transaction(&self, kind: TransactionKind) -> TransactionStatements {
        let (begin, commit, rollback): (Vec<&str>, Vec<&str>, Vec<&str>) = match kind {
            // One writer at a time: every write form is serializable here.
            TransactionKind::Write | TransactionKind::Serializable | TransactionKind::Snapshot => (vec!["BEGIN IMMEDIATE"], vec!["COMMIT"], vec!["ROLLBACK"]),
            TransactionKind::Read | TransactionKind::ReadSerializable => (
                vec!["BEGIN DEFERRED", "PRAGMA query_only = 1"],
                vec!["PRAGMA query_only = 0", "COMMIT"],
                vec!["PRAGMA query_only = 0", "ROLLBACK"],
            ),
        };
        let own = |v: Vec<&str>| v.into_iter().map(String::from).collect();
        TransactionStatements { begin: own(begin), commit: own(commit), rollback: own(rollback) }
    }

    fn savepoint(&self, depth: u32) -> TransactionStatements {
        TransactionStatements {
            begin: vec![format!("SAVEPOINT fastc_{depth}")],
            commit: vec![format!("RELEASE fastc_{depth}")],
            rollback: vec![format!("ROLLBACK TO fastc_{depth}"), format!("RELEASE fastc_{depth}")],
        }
    }

    fn classify(&self, code: &str) -> FailureKind {
        match code {
            "SQLITE_BUSY" | "SQLITE_BUSY_SNAPSHOT" | "SQLITE_BUSY_TIMEOUT" | "SQLITE_LOCKED" => FailureKind::Busy,
            c if c.starts_with("SQLITE_CONSTRAINT") => FailureKind::Constraint,
            _ => FailureKind::Other,
        }
    }

    fn library_version(&self) -> Option<String> {
        Some(crate::sqlite_schema::version().0)
    }

    fn describe(&self, text: &str) -> Described {
        // Without a schema, prepared on an empty schema database: SQLite
        // still refuses its syntax, and every name is unresolved.
        match SchemaDb::open() {
            Ok(empty) => empty.describe(text),
            Err(_) => Described::NotAvailable,
        }
    }

    fn features(&self, text: &str) -> Vec<(String, i32)> {
        crate::shape::sqlite_features(&crate::shape::tokens(text, &self.quoting()))
    }

    fn build_schema(&self, migrations: &[Migration], minimum: i32) -> Result<Option<BuiltSchema>, LoadError> {
        if migrations.is_empty() {
            return Ok(None);
        }
        let mut db = SchemaDb::open().map_err(|m| LoadError { file: String::new(), message: m })?;
        for m in migrations {
            db.migrate(&m.text).map_err(|e| LoadError { file: m.file.clone(), message: match e {
                MigrationError::Sql(s) => s,
                other => other.to_string(),
            } })?;
        }
        // `pragma_table_list`, which tells STRICT and WITHOUT ROWID
        // tables, is in SQLite 3.37 and newer.
        let modern = minimum >= 3_037_000;
        let fingerprint = fingerprint(&db, modern).map_err(|m| LoadError { file: String::new(), message: m })?;
        Ok(Some(BuiltSchema { schema: Box::new(db), fingerprint, fingerprint_sql: fingerprint_sql(modern) }))
    }
}
