//! The Fastc side of a value crossing the database boundary.
//!
//! The checker's own types are richer; it lowers each bound value's and
//! each decoding target's type to a [`DataType`] before asking an engine.
//! Types the language doesn't have yet (`decimal`, ADR 0086; the time
//! types, the standard-library roadmap's SL6) are here so the engines'
//! tables are complete from DB0, as ADR 0083 section 1 requires. `Uuid`
//! is std.uuid's (ADR 0100).

/// A Fastc type as an engine sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataType {
    /// `int` is `Int { bits: 64, signed: true }`.
    Int { bits: u8, signed: bool },
    /// `float` is 64 bits; `f32` (ADR 0064) is 32.
    Float { bits: u8 },
    Bool,
    Str,
    Bytes,
    /// `decimal[P, S]` (ADR 0086).
    Decimal { precision: u8, scale: u8 },
    Uuid,
    Date,
    /// `timestamp`: an instant (PostgreSQL `timestamptz`).
    Timestamp,
    /// `datetime`: a wall-clock time with no zone (PostgreSQL `timestamp`).
    DateTime,
    Interval,
    /// A JSON value decoded to or encoded from a data type (ADR 0056).
    Json(Box<DataType>),
    Array(Box<DataType>),
    Optional(Box<DataType>),
    /// A fieldless sum type, as a database enum.
    Enum { name: String, labels: Vec<String> },
    /// A record, as a composite type or a whole row.
    Record { name: String, fields: Vec<(String, DataType)> },
    /// `Secret[T]`: never bound without `.reveal()` (ADR 0083 section 6).
    Secret(Box<DataType>),
}

impl DataType {
    pub const INT: DataType = DataType::Int { bits: 64, signed: true };
    pub const FLOAT: DataType = DataType::Float { bits: 64 };

    pub fn optional(t: DataType) -> DataType {
        DataType::Optional(Box::new(t))
    }

    /// The Fastc spelling, for diagnostics.
    pub fn name(&self) -> String {
        match self {
            // As Fastc writes them: `byte`, not `u8`.
            DataType::Int { bits: 64, signed: true } => "int".into(),
            DataType::Int { bits: 8, signed: false } => "byte".into(),
            DataType::Int { bits, signed } => format!("{}{bits}", if *signed { 'i' } else { 'u' }),
            DataType::Float { bits: 64 } => "float".into(),
            // ADR 0064's narrow float, which Fastc doesn't spell yet.
            DataType::Float { bits } => format!("a {bits}-bit float"),
            DataType::Bool => "bool".into(),
            DataType::Str => "str".into(),
            DataType::Bytes => "[byte]".into(),
            DataType::Decimal { precision, scale } => format!("decimal[{precision}, {scale}]"),
            DataType::Uuid => "Uuid".into(),
            DataType::Date => "date".into(),
            DataType::Timestamp => "timestamp".into(),
            DataType::DateTime => "datetime".into(),
            DataType::Interval => "interval".into(),
            DataType::Json(t) => format!("json of {}", t.name()),
            DataType::Array(t) => format!("[{}]", t.name()),
            DataType::Optional(t) => format!("{}?", t.name()),
            DataType::Enum { name, .. } | DataType::Record { name, .. } => name.clone(),
            DataType::Secret(t) => format!("Secret[{}]", t.name()),
        }
    }
}
