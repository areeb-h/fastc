//! Transaction blocks, their isolation, locks and limits.

use super::*;

/// ADR 0084 Revision 2: each form begins with its own statement, which
/// the server reports back from inside the block.
#[test]
fn each_transaction_form_runs_its_isolation_level() {
    let s = server();
    let work = r#"fn level(db: Db) -> str fails SqlError = db.one(sql {
    SELECT current_setting('transaction_isolation') || ' ' || current_setting('transaction_read_only') || ' ' || current_setting('transaction_deferrable')
})?

fn work(db: Db) fails SqlError {
    a = transaction db as tx { level(tx)? }
    print("transaction: {a}")
    b = transaction snapshot db as tx { level(tx)? }
    print("snapshot: {b}")
    c = transaction serializable db as tx { level(tx)? }
    print("serializable: {c}")
    d = transaction read db as tx { level(tx)? }
    print("read: {d}")
    e = transaction read serializable db as tx { level(tx)? }
    print("read serializable: {e}")
    outside = level(db)?
    print("outside: {outside}")
}"#;
    let out = program("forms", &s.tls("scram", "ca.crt", ""), "", work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "transaction: read committed off off",
        "snapshot: repeatable read off off",
        "serializable: serializable off off",
        "read: repeatable read on off",
        "read serializable: serializable on on",
        "outside: read committed off off",
    ], "{out}");
}

/// A block's writes are kept when it ends and undone when it fails; a
/// nested block is a savepoint whose failure can be caught; `read` is
/// enforced by the server; SQL in `exec` that would end the block's
/// transaction is refused before it runs (quoted and commented words
/// aren't statements); a failure caught outside a block still aborts the
/// block; the connection's own handle is refused while a block is open.
#[test]
fn blocks_keep_or_undo_their_writes() {
    let s = server();
    let work = r#"type Stop = Boom

fn count(db: Db) -> int fails SqlError = db.one(sql { SELECT count(*)::int FROM kept })?

fn failing(db: Db) fails SqlError | Stop {
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (2) })?
        fail Boom
    }
}

fn nested(db: Db) fails SqlError {
    transaction db as tx {
        _a = tx.run(sql { INSERT INTO kept VALUES (3) })?
        transaction tx as inner {
            _b = inner.run(sql { INSERT INTO kept VALUES (4) })?
            _c = inner.run(sql { INSERT INTO kept VALUES (3) })?
        } catch e {
            print("inner: {e}")
        }
        _d = tx.run(sql { INSERT INTO kept VALUES (5) })?
    }
}

fn read_only(db: Db) fails SqlError {
    transaction read db as tx {
        tx.exec(trusted("INSERT INTO kept VALUES (9)", "a test of the server's read-only check"))?
    }
}

fn manual(db: Db) fails SqlError {
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (8) })?
        tx.exec(trusted("SELECT 1; /* ; */ commit", "a test of SQL that ends the block's transaction"))?
    }
}

fn quoted(db: Db) fails SqlError {
    transaction db as tx {
        tx.exec(trusted("INSERT INTO notes VALUES ('; COMMIT'), ($q$; ROLLBACK$q$); -- ; COMMIT", "a test of quoted words"))?
    }
}

fn swallow(db: Db) {
    db.run(sql { INSERT INTO kept VALUES (1) }) catch e {
        print("swallowed: {e}")
        0
    }
}

fn bad_value(db: Db) {
    marker = "zq-marker-7"
    n: int = db.one(sql { SELECT $marker::smallint }) catch e {
        print("value: {e}")
        0
    }
    print("value read: {n}")
}

fn work(db: Db) fails SqlError {
    db.exec(sql { DROP TABLE IF EXISTS kept })?
    db.exec(sql { CREATE TABLE kept (n int PRIMARY KEY) })?
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (1) })?
    }
    print("kept: {count(db)?}")
    failing(db) catch e {
        print("failing: {e}")
    }
    print("after failing: {count(db)?}")
    nested(db)?
    ns: [int] = db.all(sql { SELECT n FROM kept ORDER BY n })?
    print("after nested: {ns}")
    read_only(db) catch e {
        print("read: {e}")
    }
    manual(db) catch e {
        print("manual: {e}")
    }
    print("after manual: {count(db)?}")
    db.exec(sql { CREATE TABLE IF NOT EXISTS notes (t text) })?
    quoted(db)?
    notes: int = db.one(sql { SELECT count(*)::int FROM notes })?
    print("quoted: {notes}")
    transaction db as tx {
        swallow(tx)
        _n = tx.run(sql { INSERT INTO kept VALUES (6) })?
    } catch e {
        print("aborted: {e}")
    }
    alias = db
    transaction db as _tx {
        _n = alias.run(sql { INSERT INTO kept VALUES (7) })?
    } catch e {
        print("alias: {e}")
    }
    transaction db as tx {
        bad_value(tx)
    } catch e {
        print("value aborted: {e}")
    }
    print("after: {count(db)?}")
}"#;
    let out = program_with("blocks", &s.tls("scram", "ca.crt", ""), "", "SqlError, trusted", work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "kept: 1",
        "failing: Boom",
        "after failing: 1",
        "inner: Constraint(message: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "after nested: [1, 3, 5]",
        "read: ReadOnly(message: \"cannot execute INSERT in a read-only transaction\")",
        "manual: InTransaction(message: \"a `transaction` block is open: its transaction is begun, kept and undone by the block, not by BEGIN, COMMIT, ROLLBACK, SAVEPOINT or RELEASE\")",
        "after manual: 3",
        "quoted: 2",
        "swallowed: Constraint(message: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "aborted: TransactionAborted(first: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "alias: InTransaction(message: \"a `transaction` block is open on this connection: run the statement through the block's handle\")",
        "value: Engine(code: \"22P02\", message: \"invalid input syntax for type smallint: \\\"…\\\"\")",
        "value read: 0",
        "value aborted: TransactionAborted(first: \"invalid input syntax for type smallint: \\\"…\\\"\")",
        "after: 3",
    ], "{out}");
    assert!(!out.contains("zq-marker-7"), "{out}");
}

/// Write skew: two doctors on call, each transaction sees both and takes
/// one off. `snapshot` lets both commit; `serializable` fails one with
/// SerializationFailure (ADR 0084 Revision 2's acceptance).
#[test]
fn write_skew_commits_under_snapshot_and_fails_under_serializable() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn reset(db: Db) fails SqlError {{
    db.exec(sql {{ DROP TABLE IF EXISTS doctors }})?
    db.exec(sql {{ CREATE TABLE doctors (name text PRIMARY KEY, on_call boolean NOT NULL) }})?
    db.exec(sql {{ INSERT INTO doctors VALUES ('alice', true), ('bob', true) }})?
}}

fn on_call(db: Db) -> int fails SqlError = db.one(sql {{ SELECT count(*)::int FROM doctors WHERE on_call }})?

fn off(db: Db, name: str) fails SqlError {{
    _n = db.run(sql {{ UPDATE doctors SET on_call = false WHERE name = $name }})?
}}

fn snapshot(db: Db, other: Db) fails SqlError {{
    transaction snapshot db as a {{
        seen = on_call(a)?
        transaction snapshot other as b {{
            if on_call(b)? == 2 {{
                off(b, "bob")?
            }}
        }}
        if seen == 2 {{
            off(a, "alice")?
        }}
    }}
}}

fn serializable(db: Db, other: Db) fails SqlError {{
    transaction serializable db as a {{
        seen = on_call(a)?
        transaction serializable other as b {{
            if on_call(b)? == 2 {{
                off(b, "bob")?
            }}
        }}
        if seen == 2 {{
            off(a, "alice")?
        }}
    }}
}}

fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    reset(db)?
    snapshot(db, other)?
    print("snapshot: {{on_call(db)?}} on call")
    reset(db)?
    serializable(db, other) catch e {{
        print("serializable: {{e}}, retryable {{retryable(e)}}")
    }}
    print("after: {{on_call(db)?}} on call")
}}"#);
    let out = program_with("skew", &url, "", "SqlError, retryable", &work);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert_eq!(lines[0], "snapshot: 0 on call");
    assert!(lines[1].starts_with("serializable: SerializationFailure(message: \"could not serialize access"), "{out}");
    assert!(lines[1].ends_with("retryable true"), "{out}");
    assert_eq!(lines[2], "after: 1 on call");
}

/// The connection lost during COMMIT: whether the transaction was kept
/// isn't known, so the block fails with CommitUnknown, not as retryable.
#[test]
fn a_connection_lost_during_commit_is_commit_unknown() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    transaction db as tx {{
        pid: int = tx.one(sql {{ SELECT pg_backend_pid() }})?
        _ended: bool = other.one(sql {{ SELECT pg_terminate_backend($pid::int) }})?
    }} catch e {{
        print("commit: {{e}}, retryable {{retryable(e)}}")
    }}
}}"#);
    let out = program_with("lost", &url, "", "SqlError, retryable", &work);
    assert_eq!(out.trim(), "commit: CommitUnknown(message: \"the connection was lost during COMMIT, so whether the transaction was kept isn't known\"), retryable false", "{out}");
}

#[test]
fn transaction_blocks_are_checked_when_compiling() {
    let nested = "import std.postgres.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction db as tx {\n        transaction serializable tx as inner {\n            _n = inner.run(sql { SELECT 1 })?\n        }\n    }\n}\n\nfn main() {}\n";
    let out = check("nested", MANIFEST, nested);
    assert!(out.contains("`transaction serializable` is nested in a `transaction` block on the same connection, so it would be a savepoint at the outer block's isolation"), "{out}");
    let write = "import std.postgres.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction read serializable db as tx {\n        _n = tx.run(sql { DELETE FROM books })?\n    }\n}\n\nfn main() {}\n";
    let out = check("read_write", MANIFEST, write);
    assert!(out.contains("this statement changes the database, inside a `read` transaction block"), "{out}");
}

/// ADR 0084 Revision 2's row locks: `FOR UPDATE` holds a row until its
/// block ends (a second connection's `NOWAIT` is `Busy` until then), and
/// `SKIP LOCKED` lets two consumers take different jobs.
#[test]
fn row_locks_last_until_the_block_ends() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    db.exec(sql {{ DROP TABLE IF EXISTS jobs }})?
    db.exec(sql {{ CREATE TABLE jobs (id int PRIMARY KEY, done boolean NOT NULL DEFAULT false) }})?
    db.exec(sql {{ INSERT INTO jobs (id) VALUES (1), (2) }})?
    transaction db as a {{
        mine: int = a.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE }})?
        print("a holds {{mine}}")
        transaction other as b {{
            _theirs: int = b.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE NOWAIT }})?
        }} catch e {{
            print("b while a holds it: {{e}}")
        }}
    }}
    transaction other as b {{
        got: int = b.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR NO KEY UPDATE NOWAIT }})?
        print("b after a ended: {{got}}")
    }}
    transaction db as a {{
        first: int = a.one(sql {{ SELECT id FROM jobs WHERE done = false ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED }})?
        transaction other as b {{
            second: int = b.one(sql {{ SELECT id FROM jobs WHERE done = false ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED }})?
            print("consumers took {{first}} and {{second}}")
        }}
    }}
}}"#);
    let out = program("locks", &url, "", &work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "a holds 1",
        "b while a holds it: Busy(message: \"could not obtain lock on row in relation \\\"jobs\\\"\")",
        "b after a ended: 1",
        "consumers took 1 and 2",
    ], "{out}");
}

/// ADR 0084 PG3c: `lock_timeout` and `statement_timeout` are `SET LOCAL`
/// for the block. A nested block's are put back as the enclosing block
/// had them when it is released (a ROLLBACK TO undoes them itself), and
/// none outlasts the transaction: the connection's next user sees the
/// server's default.
#[test]
fn transaction_limits_end_with_their_block() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"type Stop = Boom

fn setting(db: Db) -> str fails SqlError = db.one(sql {{ SELECT current_setting('lock_timeout') || ' ' || current_setting('statement_timeout') }})?

fn work(db: Db) fails SqlError | Stop {{
    other = connect(Secret(value: "{url}"))?
    db.exec(sql {{ DROP TABLE IF EXISTS jobs }})?
    db.exec(sql {{ CREATE TABLE jobs (id int PRIMARY KEY, done boolean NOT NULL DEFAULT false) }})?
    db.exec(sql {{ INSERT INTO jobs (id) VALUES (1) }})?
    print("before: {{setting(db)?}}")
    transaction db as a lock_timeout 1s statement_timeout 5s {{
        print("outer: {{setting(a)?}}")
        transaction a as inner lock_timeout 200ms {{
            print("inner: {{setting(inner)?}}")
        }}
        print("after inner: {{setting(a)?}}")
        transaction a as inner statement_timeout 3s {{
            print("inner failing: {{setting(inner)?}}")
            fail Boom
        }} catch e {{
            print("inner failed: {{e}}")
        }}
        print("after failed inner: {{setting(a)?}}")
        _held: int = a.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE }})?
        transaction other as b lock_timeout 100ms {{
            _n = b.run(sql {{ UPDATE jobs SET done = true WHERE id = 1 }})?
        }} catch e {{
            print("b waited: {{e}}")
        }}
    }}
    print("after: {{setting(db)?}}, {{setting(other)?}}")
    transaction other as b statement_timeout 100ms {{
        _slept: str = b.one(sql {{ SELECT pg_sleep(2)::text }})?
    }} catch e {{
        print("slow: {{e}}")
    }}
    print("other after: {{setting(other)?}}")
}}"#);
    let out = program("limits", &url, "", &work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "before: 0 0",
        "outer: 1s 5s",
        "inner: 200ms 5s",
        "after inner: 1s 5s",
        "inner failing: 1s 3s",
        "inner failed: Boom",
        "after failed inner: 1s 5s",
        "b waited: Busy(message: \"canceling statement due to lock timeout\")",
        "after: 0 0, 0 0",
        "slow: Engine(code: \"57014\", message: \"canceling statement due to statement timeout\")",
        "other after: 0 0",
    ], "{out}");
}
