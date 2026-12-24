---
title: SQL and databases
description: sql blocks with bound values, typed rows, databases and migrations checked when compiling, predicates, transactions, table records and PostgreSQL.
status: sql_blocks, sql_schemas, sql_predicates, sql_transactions, sql_table_records, sql_postgres
---
:::warning Experimental
Everything on this page is experimental: SQL blocks, schemas, predicates, transactions, table records and PostgreSQL may change in any commit.
:::

SQL is written as SQL, in `sql { … }` blocks. Values go in with `$name`, never pasted into the text, and rows come out as your records, with every column matched to a field by name.

## sql blocks

@example sql/basics.fc run

- `$name`, `$a.field` and `$(expr)` bind values, each evaluated once where the block is written. The text is never spliced.
- A block is a value of type `Sql`: store it, return it from `fn by_genre(g: str) -> Sql = sql { … }`, pass it on.
- Run one with `one(db, q) -> T` (exactly one row: `NoRow` or `TooManyRows` otherwise), `maybe` (`T?`), `all` (`[T]`) or `run(db, q) -> int` (rows changed).
- `T` comes from the annotation (`books: [Book] = all(db, q)?`) or the call (`db.all[Book](q)?`). It is a record whose fields are the columns, by name, or one scalar column (`count: int = one(db, sql { SELECT count(*) FROM t })?`). An optional field takes `NULL`.
- The result's columns must match the record's fields exactly, checked before any row is read; each value is checked too, naming the column. Rename with `AS`.
- `for b in db.rows[Book](sql { … })? { … }` reads one row at a time, with no array. A write through the same connection inside that loop fails with `CursorOpen`.
- Refused when compiling: a `Secret` value, a record, sum or array value, `?`/`:name`/`$1` parameters, two statements, `BEGIN`/`COMMIT` (use `transaction`), an empty block, and SQL SQLite itself refuses.

`query(db, text, params) -> [[Value]]` reads untyped rows. A string literal is an `Sql` too; text built at run time is refused unless passed through `trusted(text, reason: "why")`. These, with `Value`, `SqlError`, `contains` and `retryable`, are [std.sql](../std/sql.html)'s, shared by every engine.

## Databases and migrations

@status sql_schemas

A project names its databases in `fastc.toml`, each with a folder of migrations:

@file library/fastc.toml toml

@file library/migrations/main/0001_books.sql sql

The checker runs the migrations in a closed-off SQLite inside the compiler (no files, no extensions, 10 s and 256 MiB) and describes every block against the schema they make. An unknown table or column, or a column whose type the field can't hold, is an error when compiling:

@example library/wrong_column.fc error

What it can't prove (outer joins, `UNION`, expressions) is checked on every row. `db.migrate()?` applies the migrations built into the program, each under `BEGIN EXCLUSIVE` with a row in `fastc_migrations`; `db.require_schema()?` changes nothing and fails with `SchemaDrift` when the database differs. `DROP TABLE` and `DROP COLUMN` need `-- fastc: destructive (why)` in the file. `fastc db validate`, `schema NAME`, `status NAME FILE` and `migrate NAME FILE` manage them from the command line.

With several databases, `open(path, database: "logs")` says which one a handle holds, a module names its blocks' default with a top-level `database logs` line, and `sql main { … }` names another.

## A whole program

@example library/main.fc run

`fastc explain sql` shows each statement as the checker saw it: its parameters, its columns and what was proven about them:

@cmd explain sql main.fc --cwd=library --lines=24

## Predicates

@status sql_predicates

A condition used by several queries is declared once, at the top level, and spliced with `@{…}`:

- `predicate matching(s: Search) { … }` above; `sql { SELECT … WHERE @{matching(s)} }`.
- The splice is put in parentheses, so `a AND @{p(x)}` keeps an `OR` inside `p` together. Arguments are positional and evaluated once.
- A predicate sees only its parameters (pass anything else as an argument), is one condition (no `;`), isn't a value, and may use other predicates but not itself.
- `export predicate` is refused: a module that needs one declares its own.

## Transactions

@status sql_transactions

`transaction db as tx { … }` runs its body in one transaction through `tx` and commits at the end. `fail`, a `?` passing an error, or a failed commit rolls everything back and passes the error on (`catch` after the block handles it).

- Every statement goes through `tx`; using `db` inside is refused.
- Its last line is its value: `n = transaction db as tx { tx.run(…)? }`.
- `return`, `break` or `continue` leaving the block, `?` on an optional inside it, `tx` escaping, and `catch` on a statement's error inside it are refused. A `?` after the block is refused too: it passes its errors on itself.
- `transaction read db as tx` refuses writes. A block begun on `tx` is a savepoint: `transaction tx as inner { … } catch e => …` undoes only the inner block.
- `claim(tx, key)` records a key in the same transaction, so a request sent twice acts once (recipe `transfer`).
- Limits: `transaction db as tx lock_timeout 2s statement_timeout 30s { … }` (SQLite takes `lock_timeout` as its busy timeout and refuses `statement_timeout`).
- On PostgreSQL each form is an isolation level: `transaction` READ COMMITTED, `transaction snapshot` REPEATABLE READ, `transaction serializable` SERIALIZABLE, `transaction read` and `transaction read serializable` read only.

`retryable(e)` is true for `Busy`; Fastc never retries by itself.

## Table records

@status sql_table_records

`type Book(id: int, title: str, …) table books` binds a record to a table of its module's database, checked against the migrations' schema: every field a column, the key one column that can't be `NULL`.

| Call | Gives |
|---|---|
| `db.get[Book](id)?` | `Book?` |
| `db.require[Book](id)?` | `Book`, or fails with `NoRow` |
| `db.insert[Book](title:, …)?` | the key; leave out only `DEFAULT`, generated and rowid-key columns (a nullable one is named: `note: none`) |
| `db.update[Book](id, title: t)?` | whether a row had the key; sets only the fields named |
| `db.delete[Book](id)?` | whether a row had the key |

They work through `tx` in a transaction block, and `fastc explain sql` shows each statement. A `table` record needs the database's migrations.

## PostgreSQL

@status sql_postgres

`[database.main] engine = "postgres"` in `fastc.toml`, then `connect` from [std.postgres](../std/postgres.html) and the same `sql { … }` blocks with `one`, `maybe`, `all` and `run`:

- the URL is a `Secret[str]`, read from a file, never printed;
- `connect` verifies the server (`sslmode=verify-full`, the only mode accepted; trust a private CA with `sslrootcert=/path`) and logs in with SCRAM-SHA-256 only; `insecure_local: true` allows a Unix socket, localhost or a loopback address without TLS, decided before connecting; a service file is refused;
- columns decode by type: `int` from smallint, integer and bigint; `float` from real and double precision (numeric is refused); `bool`; `[byte]` from bytea; `str` from any other type's text;
- not yet: `table` records, `rows`, `query`, migrations, pools.

libpq's headers are found with `pg_config` (install libpq-dev). See [Databases](../guides/databases.html#postgresql).
