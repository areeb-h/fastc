//! The Native Data IR (ADR 0083 section 1a): one node per database
//! operation, fixed when compiling, read by tools, effects (ADR 0085),
//! contracts (ADR 0088) and the emitter. Companion ADRs add fields here;
//! none adds a second representation.

use crate::engine::{EngineKind, EngineType, TransactionKind};
use crate::types::DataType;

/// How much the compiler knows about a column (ADR 0083 section 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Level {
    Proven,
    Incompatible { reason: String },
    /// Checked on every row when decoding.
    Unknown { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Maybe,
    All,
    /// A `for` over `rows` (ADR 0083 section 10).
    Rows,
    /// `run`: a count of changed rows.
    Count,
    /// `columns` (ADR 0089).
    Columns,
    Key(KeyOperation),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOperation {
    Get,
    Require,
    Insert,
    Update,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Read,
    Write,
    /// DDL.
    Schema,
    Unknown,
}

/// Whether a `Sql` value is made (ADR 0083 section 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    /// Written as the argument of a run method: bound straight from
    /// temporaries, no value made.
    Direct,
    /// An `Sql` value owning its bound values.
    Value,
}

/// A source position, as the checker's spans are: a byte range in a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub file: u32,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    /// The slot, from 1. A predicate parameter used twice is one slot.
    pub slot: u32,
    pub fastc: DataType,
    pub engine: EngineType,
    pub source: Site,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultColumn {
    pub name: String,
    /// The field it decodes into (`None` for a one-column scalar result).
    pub field: Option<String>,
    pub target: Option<DataType>,
    pub level: Level,
    pub not_null: Level,
}

/// What a statement relies on in the schema (ADR 0088); empty until
/// ADR 0088's slices fill it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contract {
    pub reads: Vec<(String, String)>,
    pub writes: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub database: String,
    pub engine: EngineKind,
    /// Numbered per database, in the order statements are first met.
    pub number: u32,
    /// The final SQL, with the engine's parameters in its slots.
    pub text: String,
    /// Features the text uses that some supported engine version lacks,
    /// with the version each needs (ADR 0083 section 7):
    /// `("RETURNING", "3.35.0")`. The newest raises the database's minimum.
    pub features: Vec<(String, String)>,
    /// How far the statement was checked: against the schema, or without
    /// one and up to the first name that couldn't be resolved.
    pub checked: String,
    pub parameters: Vec<Parameter>,
    pub result: Vec<ResultColumn>,
    /// How it is run, when it is written straight into a run call.
    pub cardinality: Option<Cardinality>,
    pub effect: Effect,
    pub transaction: Option<TransactionKind>,
    /// How deep that block is nested on its connection: 0 begins the
    /// transaction, more is a savepoint in it.
    pub savepoint: u32,
    /// The row locks it takes (ADR 0084 Revision 2), as written.
    pub locks: Vec<crate::shape::Lock>,
    /// The `lock_timeout` and `statement_timeout` its `transaction`
    /// blocks set as written, in milliseconds (ADR 0084 PG3c).
    pub lock_timeout_ms: Option<u32>,
    pub statement_timeout_ms: Option<u32>,
    pub ownership: Ownership,
    pub contract: Contract,
    pub site: Site,
}

/// What a program needs at run time about one database (ADR 0083
/// sections 2, 7 and 12): the compiler writes it into the program, and
/// `open`, `migrate` and `require_schema` read it.
#[derive(Clone, Debug, Default)]
pub struct DatabaseFacts {
    pub name: String,
    pub engine: crate::engine::EngineKind,
    /// The oldest library `open` accepts, as SQLite numbers it: the
    /// newest feature the migrations and the program's statements use.
    pub minimum: i32,
    /// Why: the feature and where it is, `None` for std.sqlite's own.
    pub minimum_reason: Option<(String, String)>,
    pub exclusive: bool,
    pub migrations: Vec<MigrationFacts>,
    /// One `table<TAB>line` per line, and the query that reads it.
    pub fingerprint: String,
    pub fingerprint_sql: String,
}

#[derive(Clone, Debug, Default)]
pub struct MigrationFacts {
    pub version: i64,
    pub name: String,
    pub sha256: String,
    pub text: String,
}

