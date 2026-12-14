//! DB0: both engines answer every question the language layer asks.

use fastc_data::engine::*;
use fastc_data::{engine, DataType};

fn both() -> [&'static dyn Engine; 2] {
    [engine("sqlite").unwrap(), engine("postgres").unwrap()]
}

#[test]
fn engines_are_found_by_their_fastc_toml_name() {
    for e in both() {
        assert_eq!(engine(e.name()).unwrap().kind(), e.kind());
    }
    assert!(engine("mysql").is_none());
}

#[test]
fn parameters_use_each_engines_syntax() {
    assert_eq!(engine("sqlite").unwrap().parameter(3), "?3");
    assert_eq!(engine("postgres").unwrap().parameter(3), "$3");
}

#[test]
fn every_scalar_type_has_an_answer_from_every_engine() {
    let scalars = [
        DataType::INT,
        DataType::Int { bits: 64, signed: false },
        DataType::Int { bits: 8, signed: false },
        DataType::FLOAT,
        DataType::Bool,
        DataType::Str,
        DataType::Bytes,
        DataType::Decimal { precision: 12, scale: 2 },
        DataType::Decimal { precision: 30, scale: 4 },
        DataType::Uuid,
        DataType::Date,
        DataType::Timestamp,
        DataType::DateTime,
        DataType::Interval,
        DataType::Json(Box::new(DataType::Str)),
        DataType::Array(Box::new(DataType::INT)),
    ];
    for e in both() {
        for t in &scalars {
            match e.bind(t) {
                Ok((engine_type, _)) => assert!(!engine_type.0.is_empty()),
                Err(r) => assert!(!r.message.is_empty() && !r.help.is_empty(), "{} {}", e.name(), t.name()),
            }
        }
    }
}

#[test]
fn secrets_are_never_bound_without_reveal() {
    for e in both() {
        let r = e.bind(&DataType::Secret(Box::new(DataType::Str))).unwrap_err();
        assert!(r.help.contains(".reveal()"));
        let r = e.bind(&DataType::optional(DataType::Secret(Box::new(DataType::Str)))).unwrap_err();
        assert!(r.help.contains(".reveal()"));
    }
}

#[test]
fn unsigned_64_is_range_checked_and_sqlite_refuses_nan() {
    for e in both() {
        assert_eq!(e.bind(&DataType::Int { bits: 64, signed: false }).unwrap().1, BindCheck::SignedRange);
    }
    assert_eq!(engine("sqlite").unwrap().bind(&DataType::FLOAT).unwrap().1, BindCheck::NotNan);
    assert_eq!(engine("postgres").unwrap().bind(&DataType::FLOAT).unwrap().1, BindCheck::None);
}

#[test]
fn decimals_follow_adr_0086() {
    let s = engine("sqlite").unwrap();
    assert_eq!(s.bind(&DataType::Decimal { precision: 18, scale: 2 }).unwrap().0 .0, "INTEGER");
    assert!(s.bind(&DataType::Decimal { precision: 19, scale: 2 }).is_err());
    let p = engine("postgres").unwrap();
    assert_eq!(p.bind(&DataType::Decimal { precision: 76, scale: 10 }).unwrap().0 .0, "numeric(76, 10)");
}

#[test]
fn arrays_bind_in_postgres_and_are_refused_in_sqlite_with_help() {
    let a = DataType::Array(Box::new(DataType::INT));
    assert_eq!(engine("postgres").unwrap().bind(&a).unwrap().0 .0, "bigint[]");
    assert!(engine("sqlite").unwrap().bind(&a).unwrap_err().help.contains("json_each"));
}

#[test]
fn transaction_control_is_refused_in_blocks() {
    for e in both() {
        for lead in [&["BEGIN"][..], &["COMMIT"], &["ROLLBACK"], &["SAVEPOINT", "X"], &["RELEASE"]] {
            assert!(e.refused_statement(lead).is_some(), "{} {:?}", e.name(), lead);
        }
        assert!(e.refused_statement(&["SELECT"]).is_none());
        assert!(e.refused_statement(&["INSERT", "INTO"]).is_none());
    }
    assert!(engine("sqlite").unwrap().refused_statement(&["ATTACH"]).is_some());
    assert!(engine("postgres").unwrap().refused_statement(&["SET", "TRANSACTION"]).is_some());
    assert!(engine("postgres").unwrap().refused_statement(&["SET", "SESSION"]).is_some());
}

#[test]
fn read_transactions_are_enforced_by_the_engine() {
    let s = engine("sqlite").unwrap().transaction(TransactionKind::Read);
    assert!(s.begin.iter().any(|x| x == "PRAGMA query_only = 1"));
    assert!(s.commit.iter().any(|x| x == "PRAGMA query_only = 0"));
    assert!(s.rollback.iter().any(|x| x == "PRAGMA query_only = 0"));
    let p = engine("postgres").unwrap().transaction(TransactionKind::Read);
    assert!(p.begin[0].ends_with("READ ONLY"));
    assert_eq!(engine("sqlite").unwrap().transaction(TransactionKind::Write).begin, ["BEGIN IMMEDIATE"]);
    assert!(engine("postgres").unwrap().transaction(TransactionKind::Serializable).begin[0].contains("SERIALIZABLE"));
}

#[test]
fn savepoints_roll_back_then_release() {
    for e in both() {
        let s = e.savepoint(2);
        assert!(s.begin[0].contains("fastc_2"));
        assert_eq!(s.rollback.len(), 2);
    }
}

#[test]
fn failures_are_classified() {
    let p = engine("postgres").unwrap();
    assert_eq!(p.classify("40001"), FailureKind::Retryable);
    assert_eq!(p.classify("40P01"), FailureKind::Retryable);
    assert_eq!(p.classify("25P02"), FailureKind::Aborted);
    assert_eq!(p.classify("23505"), FailureKind::Constraint);
    assert_eq!(p.classify("42601"), FailureKind::Other);
    let s = engine("sqlite").unwrap();
    assert_eq!(s.classify("SQLITE_BUSY"), FailureKind::Busy);
    assert_eq!(s.classify("SQLITE_CONSTRAINT_UNIQUE"), FailureKind::Constraint);
}

#[test]
fn describing_is_not_available_until_db3_and_pg5() {
    for e in both() {
        assert_eq!(e.describe("SELECT 1"), Described::NotAvailable);
    }
}

#[test]
fn quoting_differs_where_the_engines_do() {
    let s = engine("sqlite").unwrap().quoting();
    let p = engine("postgres").unwrap().quoting();
    assert!(s.backtick_and_bracket_identifiers && !p.backtick_and_bracket_identifiers);
    assert!(p.dollar_quoting && !s.dollar_quoting);
    assert!(p.nested_block_comments && !s.nested_block_comments);
    assert!(engine("postgres").unwrap().native_parameters().contains(&NativeParameter::DollarNumber));
    assert!(engine("sqlite").unwrap().native_parameters().contains(&NativeParameter::Colon));
}
