//! Native data (ADR 0083): the database-neutral description of a
//! statement (the Native Data IR, section 1a) and the interface each
//! database engine fills (section 1).
//!
//! This is DB0's interface: it has no dependency on the checker, so the
//! checker (DB1 onwards), the tools and every engine depend on it, not
//! on each other. It talks to no application database: a SQLite
//! statement is described by preparing it on the closed-off schema
//! database its migrations build inside the compiler
//! ([`project::Database::describe`], DB3). [`Engine::describe`], which
//! has no schema in hand, answers [`Described::NotAvailable`], as
//! PostgreSQL's will until its catalogue (ADR 0084, PG5); the checker
//! treats that as "every column unknown", as ADR 0083 section 7 requires.

pub mod engine;
pub mod ir;
pub mod levels;
pub mod postgres;
pub mod project;
pub mod scan;
pub mod sha256;
pub mod shape;
pub mod sqlite;
pub mod sqlite_schema;
pub mod types;

pub use engine::{Engine, EngineKind};
pub use ir::Statement;
pub use types::DataType;

/// The engine for a database's `engine = "…"` setting in `fastc.toml`.
pub fn engine(name: &str) -> Option<&'static dyn Engine> {
    match name {
        "sqlite" => Some(&sqlite::Sqlite),
        "postgres" => Some(&postgres::Postgres),
        _ => None,
    }
}
