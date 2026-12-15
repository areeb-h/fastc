//! What each database engine provides (ADR 0083 section 1): its SQL
//! dialect, parameter syntax, type table, statement description and
//! transaction behaviour. The language layer asks; it never assumes one
//! engine's answer for another's.

use crate::types::DataType;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EngineKind {
    #[default]
    Sqlite,
    Postgres,
}

impl EngineKind {
    /// The name used in `fastc.toml` (`engine = "…"`).
    pub fn name(self) -> &'static str {
        match self {
            EngineKind::Sqlite => "sqlite",
            EngineKind::Postgres => "postgres",
        }
    }
}

/// How the SQL-mode lexer (ADR 0083 section 3) reads an engine's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoting {
    /// `"…"` quotes identifiers (both engines).
    pub double_quoted_identifiers: bool,
    /// `` `…` `` and `[…]` quote identifiers (SQLite).
    pub backtick_and_bracket_identifiers: bool,
    /// `E'…'` strings with backslash escapes (PostgreSQL).
    pub escape_strings: bool,
    /// `$tag$…$tag$` dollar quoting (PostgreSQL).
    pub dollar_quoting: bool,
    /// `/* … */` comments nest (PostgreSQL) or don't (SQLite).
    pub nested_block_comments: bool,
}

/// An engine's own way of writing a parameter, refused in a block with
/// help naming `$x` (ADR 0083 section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeParameter {
    /// `?`
    Question,
    /// `?NNN`
    NumberedQuestion,
    /// `:name`
    Colon,
    /// `@name`
    At,
    /// `$NNN` (PostgreSQL's own form; `$name` is Fastc's in a block).
    DollarNumber,
}

/// The engine-side type a bound value or column has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineType(pub String);

/// Why a value can't be bound, with the help to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub message: String,
    pub help: String,
}

/// Run-time checks a binding needs beyond its type: ADR 0083 section 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindCheck {
    None,
    /// `u64` above 2⁶³−1 fails with `Range`.
    SignedRange,
    /// NaN fails with `Range` (SQLite stores it as `NULL`).
    NotNan,
}

/// The kind of a `transaction` block (ADR 0083 section 8; ADR 0084
/// Revision 2 adds `snapshot` and `read serializable`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionKind {
    Write,
    Read,
    Serializable,
    Snapshot,
    ReadSerializable,
}

impl TransactionKind {
    /// Every kind, in the order the runtime numbers them (`tx_begin`'s
    /// `kind`).
    pub const ALL: [TransactionKind; 5] = [Self::Write, Self::Read, Self::Serializable, Self::Snapshot, Self::ReadSerializable];

    /// Whether the block may only read.
    pub fn read_only(self) -> bool {
        matches!(self, Self::Read | Self::ReadSerializable)
    }

    /// The words after `transaction`: "", "read", "serializable",
    /// "snapshot" or "read serializable".
    pub fn words(self) -> &'static str {
        match self {
            Self::Write => "",
            Self::Read => "read",
            Self::Serializable => "serializable",
            Self::Snapshot => "snapshot",
            Self::ReadSerializable => "read serializable",
        }
    }

    /// The number `tx_begin` is given for this kind.
    pub fn code(self) -> i64 {
        Self::ALL.iter().position(|k| *k == self).expect("every kind is listed") as i64
    }
}

/// The statements an engine runs around a transaction block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransactionStatements {
    pub begin: Vec<String>,
    pub commit: Vec<String>,
    pub rollback: Vec<String>,
}

/// How an engine's failure is classified for the language's typed errors
/// (ADR 0083 section 8; ADR 0084 section 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The transaction did nothing and may be run again.
    Retryable,
    /// A statement after a failure in the same transaction.
    Aborted,
    /// A constraint refused the write.
    Constraint,
    /// SQLite's lock was held past its timeout.
    Busy,
    Other,
}

/// What preparing or describing a statement told the checker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Described {
    /// No schema, or the engine's description step isn't built yet:
    /// every column is unknown (ADR 0083 section 7).
    NotAvailable,
    Ok(Description),
    /// SQL syntax the engine refused, at a byte offset into the text.
    SyntaxError { offset: Option<usize>, message: String },
    /// A name the engine couldn't resolve without (or against) the
    /// schema; without a schema this is not an error (ADR 0083 section 7).
    Unresolved { name: String, message: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    pub columns: Vec<ColumnDescription>,
    pub parameters: Vec<Option<EngineType>>,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnDescription {
    pub name: String,
    /// The table and column it comes from, when the engine reports one.
    pub origin: Option<(String, String)>,
    pub declared: Option<EngineType>,
    /// Declared `NOT NULL` or a primary key, at its origin.
    pub not_null_at_origin: bool,
    /// The column's type is enforced (`STRICT` in SQLite; every column
    /// in PostgreSQL).
    pub enforced: bool,
}

/// A table as the schema describes it, for a `table` record and its key
/// operations (ADR 0083 section 10). Each engine fills it from its own
/// catalogue: SQLite's `pragma_table_xinfo`, PostgreSQL's `pg_attribute`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableDescription {
    pub name: String,
    pub columns: Vec<TableColumn>,
    /// Every column's type is enforced (`STRICT` in SQLite).
    pub enforced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    pub declared: EngineType,
    /// It can't hold `NULL`: declared `NOT NULL`, or a primary key the
    /// engine keeps from being `NULL`.
    pub not_null: bool,
    /// Its place in the primary key, from 1; 0 outside it.
    pub key: u32,
    /// It has a `DEFAULT`, so an insert may leave it out.
    pub default: bool,
    /// Computed by the engine (`GENERATED ALWAYS AS`): never written.
    pub generated: bool,
    /// The engine gives it a value when an insert leaves it out: SQLite's
    /// `INTEGER PRIMARY KEY` (the rowid), PostgreSQL's identity columns.
    pub assigned: bool,
}

impl TableDescription {
    /// The primary key's columns, in key order.
    pub fn key(&self) -> Vec<&TableColumn> {
        let mut key: Vec<&TableColumn> = self.columns.iter().filter(|c| c.key > 0).collect();
        key.sort_by_key(|c| c.key);
        key
    }

    pub fn column(&self, name: &str) -> Option<&TableColumn> {
        self.columns.iter().find(|c| c.name == name)
    }
}

/// A database's schema as its engine knows it when compiling: SQLite's
/// closed-off schema database built from the migrations (DB3), and
/// PostgreSQL's catalogue file (ADR 0084, PG5). The checker asks it, never
/// an engine's own database type.
pub trait Schema: Send {
    /// Describes a statement against the schema (ADR 0083 section 7).
    fn describe(&self, text: &str) -> Described;
    /// A table, or None when no table (a view, say) has that name.
    fn table(&self, name: &str) -> Option<TableDescription>;
    /// A table column's type as its declaration writes it, whether it
    /// can't be NULL, and whether its table enforces column types.
    fn column(&self, table: &str, column: &str) -> Option<(String, bool, bool)>;
}

/// What building a database's schema from its migrations gives.
pub struct BuiltSchema {
    pub schema: Box<dyn Schema>,
    /// The normalized schema (section 12), one `table<TAB>line` per line,
    /// and the query that reads the same from the live database.
    pub fingerprint: String,
    pub fingerprint_sql: String,
}

/// Every engine's answers. Each method is pure: the same question gives
/// the same answer, so the checker can cache them.
pub trait Engine: Sync {
    fn kind(&self) -> EngineKind;
    /// The name used in `fastc.toml` (`engine = "…"`).
    fn name(&self) -> &'static str;
    /// The engine's own name, for messages.
    fn title(&self) -> &'static str;
    fn quoting(&self) -> Quoting;
    /// The engine's parameter for slot `n` (from 1) in generated SQL.
    fn parameter(&self, n: u32) -> String;
    fn native_parameters(&self) -> &'static [NativeParameter];
    /// How a Fastc value of type `t` is bound, or why it can't be.
    fn bind(&self, t: &DataType) -> Result<(EngineType, BindCheck), Refusal>;
    /// Whether a statement starting with these keywords (upper case,
    /// at most three) controls transactions or reaches outside the
    /// database, so is refused in a block (ADR 0083 section 3).
    fn refused_statement(&self, leading: &[&str]) -> Option<Refusal>;
    fn transaction(&self, kind: TransactionKind) -> TransactionStatements;
    /// The statements for a nested transaction at `depth` (from 1).
    fn savepoint(&self, depth: u32) -> TransactionStatements;
    /// Classify an engine error code: SQLite's extended result code as
    /// text (`"SQLITE_BUSY"`), PostgreSQL's SQLSTATE (`"40001"`).
    fn classify(&self, code: &str) -> FailureKind;
    /// The engine library the compiler checks statements with, for
    /// messages; None when it checks without one.
    fn library_version(&self) -> Option<String>;
    /// Describe a statement without a schema: its syntax only, every
    /// name unresolved, or not at all (ADR 0083 section 7).
    fn describe(&self, text: &str) -> Described;
    /// The features a statement or migration uses that only newer
    /// versions of the engine have, each with the version it needs, as
    /// the engine numbers its versions (ADR 0083 section 7).
    fn features(&self, text: &str) -> Vec<(String, i32)>;
    /// Builds the schema a database's migrations make, when compiling,
    /// running each migration within the engine's limits; `minimum` is
    /// the oldest engine version the program accepts. None for an engine
    /// whose schema comes from elsewhere (PostgreSQL's catalogue).
    fn build_schema(&self, migrations: &[crate::project::Migration], minimum: i32)
        -> Result<Option<BuiltSchema>, crate::project::LoadError>;
}
