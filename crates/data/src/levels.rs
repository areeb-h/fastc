//! The three levels (ADR 0083 section 7): for each result column, what
//! the engine's description and the shape analysis prove about its type
//! and whether it can be NULL, and whether a Fastc target can hold it.

use crate::engine::Description;
use crate::ir::Level;
use crate::project::Database;
use crate::shape::{Item, Literal, Shape};
use crate::types::DataType;

/// A SQLite storage class a column is proven to hold (with NULL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Integer,
    Real,
    Text,
    Blob,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Integer => "INTEGER",
            Class::Real => "REAL",
            Class::Text => "TEXT",
            Class::Blob => "BLOB",
        }
    }
}

/// The class a STRICT column's declared type enforces; None for `ANY`.
pub fn strict_class(declared: &str) -> Option<Class> {
    match declared.to_ascii_uppercase().as_str() {
        "INT" | "INTEGER" => Some(Class::Integer),
        "REAL" => Some(Class::Real),
        "TEXT" => Some(Class::Text),
        "BLOB" => Some(Class::Blob),
        _ => None,
    }
}

/// The class `CAST(x AS type)` gives a value that isn't NULL, by SQLite's
/// affinity rules.
fn cast_class(ty: &str) -> Option<Class> {
    let t = ty.to_ascii_uppercase();
    if t.contains("INT") {
        Some(Class::Integer)
    } else if t.contains("CHAR") || t.contains("CLOB") || t.contains("TEXT") {
        Some(Class::Text)
    } else if t.contains("BLOB") || t.is_empty() {
        Some(Class::Blob)
    } else if t.contains("REAL") || t.contains("FLOA") || t.contains("DOUB") {
        Some(Class::Real)
    } else {
        // NUMERIC affinity: INTEGER or REAL, depending on the value.
        None
    }
}

/// What is known about one result column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnFacts {
    pub name: String,
    /// The class it holds, or why that's unknown.
    pub class: Result<Class, String>,
    /// Proven never NULL, or why it may be.
    pub not_null: Result<(), String>,
}

/// The facts for each column of a described statement.
pub fn columns(db: &Database, desc: &Description, shape: &Shape) -> Vec<ColumnFacts> {
    // Items in result order, a `*` standing for the columns it gives.
    let stars = shape.items.iter().filter(|i| matches!(i, Item::Star { .. })).count();
    let mapped: Option<Vec<Option<&Item>>> = if shape.columns_unknown() {
        None
    } else if stars == 0 && shape.items.len() == desc.columns.len() {
        Some(shape.items.iter().map(Some).collect())
    } else if stars == 1 && desc.columns.len() + 1 >= shape.items.len() {
        let spread = desc.columns.len() + 1 - shape.items.len();
        let mut out = Vec::new();
        for item in &shape.items {
            if matches!(item, Item::Star { .. }) {
                out.extend(std::iter::repeat_n(None, spread));
            } else {
                out.push(Some(item));
            }
        }
        Some(out)
    } else {
        None
    };
    desc.columns.iter().enumerate().map(|(i, c)| {
        let reason_shape = if shape.compound {
            "the statement is a compound (UNION, INTERSECT or EXCEPT)"
        } else if shape.from_subquery {
            "it comes from a subquery or a function in FROM"
        } else if shape.with {
            "the statement starts with WITH"
        } else {
            "the select list couldn't be read"
        };
        let item = match &mapped {
            None => return ColumnFacts { name: c.name.clone(), class: Err(reason_shape.into()), not_null: Err(reason_shape.into()) },
            Some(m) => m.get(i).copied().flatten(),
        };
        // A plain reference: the item is a column, or a `*` gave it.
        let plain = match item {
            None | Some(Item::Column { .. }) => c.origin.is_some(),
            _ => false,
        };
        let class = if plain {
            match (&c.declared, c.enforced) {
                (Some(d), true) => strict_class(&d.0).ok_or_else(|| format!("its column is declared {}, which holds any class", d.0)),
                (Some(d), false) => Err(format!("its table isn't STRICT, so its declared type {} isn't enforced", d.0)),
                (None, _) => Err("its column has no declared type".into()),
            }
        } else {
            match item {
                Some(Item::Count) | Some(Item::Length) => Ok(Class::Integer),
                Some(Item::TypeOf) => Ok(Class::Text),
                Some(Item::Cast(t)) => cast_class(t).ok_or_else(|| format!("CAST to {t} gives INTEGER or REAL by value")),
                Some(Item::Coalesce { table, column, literal }) => {
                    let found = shape.table_of(table.as_deref()).and_then(|t| db.column(&t, column));
                    match found {
                        Some((decl, _, true)) => match (strict_class(&decl), literal) {
                            (Some(Class::Text), Literal::Text) => Ok(Class::Text),
                            (Some(k @ (Class::Integer | Class::Real)), Literal::Number) => Ok(k),
                            _ => Err("coalesce's fallback isn't of its column's class".into()),
                        },
                        _ => Err("coalesce's column isn't a known STRICT column".into()),
                    }
                }
                _ => Err("it is an expression the compiler doesn't classify".into()),
            }
        };
        let not_null = if matches!(item, Some(Item::Count)) {
            Ok(())
        } else if !plain {
            Err("it is an expression, which may be NULL".into())
        } else if shape.outer_join {
            Err("the statement has an outer join, which can give NULL for any column".into())
        } else if shape.nulls_unknown() {
            Err(reason_shape.into())
        } else if shape.distinct_on {
            Err("DISTINCT ON".into())
        } else if c.not_null_at_origin {
            Ok(())
        } else {
            Err("its column may be NULL".into())
        };
        ColumnFacts { name: c.name.clone(), class, not_null }
    }).collect()
}

/// Whether a column of these facts fits a Fastc target type, as decoding
/// would check it (ADR 0083 section 6).
pub fn fits(facts: &ColumnFacts, target: &DataType) -> (Level, Level) {
    let (inner, optional) = match target {
        DataType::Optional(t) => (&**t, true),
        t => (t, false),
    };
    let level = match &facts.class {
        Err(reason) => Level::Unknown { reason: reason.clone() },
        Ok(class) => match (class, inner) {
            (Class::Integer, DataType::Int { bits: 64, signed: true }) => Level::Proven,
            (Class::Integer, DataType::Int { .. }) => Level::Unknown { reason: format!("an INTEGER may be out of {}'s range", inner.name()) },
            (Class::Integer, DataType::Bool) => Level::Unknown { reason: "an INTEGER may be other than 0 or 1".into() },
            (Class::Integer, DataType::Float { .. }) => Level::Unknown { reason: "an INTEGER above 2^53 isn't a float exactly".into() },
            (Class::Real, DataType::Float { .. }) => Level::Proven,
            // Decoding still checks the text is UTF-8, at no extra cost.
            (Class::Text, DataType::Str) => Level::Proven,
            (Class::Blob, DataType::Bytes) => Level::Proven,
            // ADR 0100 section 6: 16 bytes, or canonical text.
            (Class::Blob, DataType::Uuid) => Level::Unknown { reason: "a BLOB may be other than 16 bytes".into() },
            (Class::Text, DataType::Uuid) => Level::Unknown { reason: "TEXT may be other than a UUID's canonical text".into() },
            (class, t) => Level::Incompatible { reason: format!("it holds {}, which isn't read as {}", class.name(), t.name()) },
        },
    };
    let null = match (&facts.not_null, optional) {
        (_, true) | (Ok(()), false) => Level::Proven,
        (Err(reason), false) => Level::Unknown { reason: reason.clone() },
    };
    (level, null)
}

/// Whether a bound value of type `value` can never go into a column of
/// this declared type: only where SQLite's STRICT table would refuse
/// every value of it (a blob into a column that isn't BLOB, or anything
/// else into a BLOB column).
pub fn bound_incompatible(declared: &str, strict: bool, value: &DataType) -> Option<String> {
    if !strict {
        return None;
    }
    let inner = match value {
        DataType::Optional(t) => &**t,
        t => t,
    };
    let class = strict_class(declared)?;
    // A `Uuid` is bound as its 16 bytes (ADR 0100 section 6).
    let bytes = matches!(inner, DataType::Bytes | DataType::Uuid);
    let what = if matches!(inner, DataType::Uuid) { "a Uuid, bound as a 16-byte BLOB," } else { "[byte]" };
    match (class, bytes) {
        (Class::Blob, false) => Some(format!("a {} can't go into a BLOB column of a STRICT table", inner.name())),
        (Class::Integer | Class::Real | Class::Text, true) => Some(format!("{what} can't go into a {} column of a STRICT table", class.name())),
        _ => None,
    }
}

/// Why a `table` record's `Uuid` field can't be column `declared`, which
/// it is written to as a 16-byte BLOB (ADR 0100 section 6): only a column
/// of BLOB affinity, or NUMERIC affinity (as `UUID` declares), keeps the
/// 16 bytes as they are written and compares them as keys; None for one.
pub fn uuid_field_refused(declared: &str) -> Option<String> {
    let class = strict_class(declared).or_else(|| cast_class(declared))?;
    (class != Class::Blob).then(|| format!("a Uuid is written as its 16 bytes, which a {} column doesn't keep for comparing", declared.to_ascii_uppercase()))
}
