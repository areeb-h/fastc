//! PostgreSQL's answers (ADR 0084). A stub for DB0: its tables are
//! complete so the language layer is written against two engines from
//! the start; describing statements arrives with the catalogue (PG5).

use crate::engine::*;
use crate::types::DataType;

pub struct Postgres;

fn refuse(message: impl Into<String>, help: impl Into<String>) -> Refusal {
    Refusal { message: message.into(), help: help.into() }
}

impl Engine for Postgres {
    fn kind(&self) -> EngineKind {
        EngineKind::Postgres
    }

    fn name(&self) -> &'static str {
        "postgres"
    }

    fn title(&self) -> &'static str {
        "PostgreSQL"
    }

    fn quoting(&self) -> Quoting {
        Quoting {
            double_quoted_identifiers: true,
            backtick_and_bracket_identifiers: false,
            escape_strings: true,
            dollar_quoting: true,
            nested_block_comments: true,
        }
    }

    fn parameter(&self, n: u32) -> String {
        format!("${n}")
    }

    fn native_parameters(&self) -> &'static [NativeParameter] {
        &[NativeParameter::DollarNumber]
    }

    fn bind(&self, t: &DataType) -> Result<(EngineType, BindCheck), Refusal> {
        let ty = |s: &str| EngineType(s.into());
        Ok(match t {
            DataType::Int { bits: 8 | 16, signed: true } | DataType::Int { bits: 8, signed: false } => (ty("smallint"), BindCheck::None),
            DataType::Int { bits: 32, signed: true } | DataType::Int { bits: 16, signed: false } => (ty("integer"), BindCheck::None),
            DataType::Int { bits: 64, signed: false } => (ty("bigint"), BindCheck::SignedRange),
            DataType::Int { .. } => (ty("bigint"), BindCheck::None),
            DataType::Float { bits: 32 } => (ty("real"), BindCheck::None),
            DataType::Float { .. } => (ty("double precision"), BindCheck::None),
            DataType::Bool => (ty("boolean"), BindCheck::None),
            DataType::Str => (ty("text"), BindCheck::None),
            DataType::Bytes => (ty("bytea"), BindCheck::None),
            DataType::Decimal { precision, scale } => (ty(&format!("numeric({precision}, {scale})")), BindCheck::None),
            DataType::Uuid => (ty("uuid"), BindCheck::None),
            DataType::Date => (ty("date"), BindCheck::None),
            DataType::Timestamp => (ty("timestamptz"), BindCheck::None),
            DataType::DateTime => (ty("timestamp"), BindCheck::None),
            DataType::Interval => (ty("interval"), BindCheck::None),
            DataType::Json(_) => (ty("jsonb"), BindCheck::None),
            DataType::Optional(inner) => return self.bind(inner),
            DataType::Array(inner) => {
                if let DataType::Array(_) = **inner {
                    return Err(refuse("arrays of arrays aren't bound", "bind one dimension, or `$(json.encode(x))`"));
                }
                let (e, check) = self.bind(inner)?;
                (EngineType(format!("{}[]", e.0)), check)
            }
            DataType::Enum { name, .. } => (ty(&name.to_lowercase()), BindCheck::None),
            DataType::Record { name, .. } => (ty(&name.to_lowercase()), BindCheck::None),
            DataType::Secret(inner) => {
                return Err(refuse(
                    format!("a Secret[{}] isn't bound without being revealed", inner.name()),
                    "write `$(x.reveal())`, so storing the secret shows in the code",
                ))
            }
        })
    }

    fn refused_statement(&self, leading: &[&str]) -> Option<Refusal> {
        let first = leading.first().copied().unwrap_or("");
        let second = leading.get(1).copied().unwrap_or("");
        match (first, second) {
            ("BEGIN" | "START" | "COMMIT" | "END" | "ROLLBACK" | "ABORT" | "SAVEPOINT" | "RELEASE", _) | ("SET", "TRANSACTION") => Some(refuse(
                format!("`{first}` controls the transaction, which a `transaction` block does"),
                "write `transaction db as tx { … }`",
            )),
            ("SET", "SESSION") | ("RESET", "SESSION") => Some(refuse(
                "session settings outlive the statement and leak to the pool's next user",
                "use `security.set_context(tx, …)`, which lasts for the transaction (ADR 0084 section 8)",
            )),
            ("COPY", _) => Some(refuse(
                "`COPY` in a block would reach the server's files",
                "use the `COPY … FROM STDIN` and `TO STDOUT` streams (ADR 0084 section 3)",
            )),
            _ => None,
        }
    }

    fn transaction(&self, kind: TransactionKind) -> TransactionStatements {
        let begin = match kind {
            TransactionKind::Write => "BEGIN ISOLATION LEVEL READ COMMITTED",
            TransactionKind::Read => "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY",
            TransactionKind::Serializable => "BEGIN ISOLATION LEVEL SERIALIZABLE",
            TransactionKind::Snapshot => "BEGIN ISOLATION LEVEL REPEATABLE READ",
            TransactionKind::ReadSerializable => "BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY DEFERRABLE",
        };
        TransactionStatements { begin: vec![begin.into()], commit: vec!["COMMIT".into()], rollback: vec!["ROLLBACK".into()] }
    }

    fn savepoint(&self, depth: u32) -> TransactionStatements {
        TransactionStatements {
            begin: vec![format!("SAVEPOINT fastc_{depth}")],
            commit: vec![format!("RELEASE SAVEPOINT fastc_{depth}")],
            rollback: vec![format!("ROLLBACK TO SAVEPOINT fastc_{depth}"), format!("RELEASE SAVEPOINT fastc_{depth}")],
        }
    }

    fn classify(&self, code: &str) -> FailureKind {
        match code {
            "40001" | "40P01" => FailureKind::Retryable,
            "25P02" => FailureKind::Aborted,
            c if c.starts_with("23") => FailureKind::Constraint,
            _ => FailureKind::Other,
        }
    }

    fn library_version(&self) -> Option<String> {
        None
    }

    fn describe(&self, _text: &str) -> Described {
        // PG5: from the catalogue lock (ADR 0084 section 5).
        Described::NotAvailable
    }

    fn features(&self, _text: &str) -> Vec<(String, i32)> {
        // PG2: the server's version is checked at `connect` (ADR 0084).
        Vec::new()
    }

    fn build_schema(&self, _migrations: &[crate::project::Migration], _minimum: i32)
        -> Result<Option<BuiltSchema>, crate::project::LoadError> {
        // PG5: the schema comes from the catalogue lock, not the migrations.
        Ok(None)
    }
}
