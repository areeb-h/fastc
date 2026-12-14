//! SQLite's answers (ADR 0083 sections 3, 4, 6 and 8).

use crate::engine::*;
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
            DataType::Uuid | DataType::Date | DataType::Timestamp | DataType::DateTime | DataType::Interval => Err(refuse(
                format!("SQLite has no {} type", t.name()),
                "bind its text or number form explicitly; the time and UUID mappings for SQLite are decided with their std modules",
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
                format!("`{first}` controls the transaction, which std.sqlite's `transaction` does"),
                "run the statements in `transaction(db, d => …)`: its writes are kept when the body returns and undone when it fails",
            )),
            "ATTACH" | "DETACH" => Some(refuse(format!("`{first}` reaches another database file"), "open it as its own database")),
            "VACUUM" if second == "INTO" => Some(refuse("`VACUUM INTO` writes another file", "run it from `exec` with `trusted`")),
            _ => None,
        }
    }

    fn transaction(&self, kind: TransactionKind) -> TransactionStatements {
        let (begin, commit, rollback): (Vec<&str>, Vec<&str>, Vec<&str>) = match kind {
            TransactionKind::Write | TransactionKind::Serializable => (vec!["BEGIN IMMEDIATE"], vec!["COMMIT"], vec!["ROLLBACK"]),
            TransactionKind::Read => (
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

    fn describe(&self, _text: &str) -> Described {
        // A statement is described on its database's schema database
        // (`project::Database::describe`), which this has no handle to.
        Described::NotAvailable
    }
}
