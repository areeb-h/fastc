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
    pub target: DataType,
    pub level: Level,
    pub not_null: Level,
}

/// What a statement relies on in the schema (ADR 0088), filled by DB3.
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
    /// The engine version the text needs, when it uses a feature newer
    /// than the database's minimum (ADR 0083 section 7).
    pub needs: Option<String>,
    pub parameters: Vec<Parameter>,
    pub result: Vec<ResultColumn>,
    pub cardinality: Cardinality,
    pub effect: Effect,
    pub transaction: Option<TransactionKind>,
    pub ownership: Ownership,
    pub contract: Contract,
    pub site: Site,
}
