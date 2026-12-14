//! Native data (ADR 0083): the database-neutral description of a
//! statement (the Native Data IR, section 1a) and the interface each
//! database engine fills (section 1).
//!
//! This is DB0's interface: it has no dependency on the checker, so the
//! checker (DB1 onwards), the tools and every engine depend on it, not
//! on each other. Nothing here talks to a database. SQLite's
//! description step (preparing on the schema database) arrives with DB3,
//! and PostgreSQL's (the catalogue, ADR 0084) with PG5; until then,
//! [`Engine::describe`] answers [`Described::NotAvailable`], which the
//! checker treats as "every column unknown", as ADR 0083 section 7
//! requires.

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
