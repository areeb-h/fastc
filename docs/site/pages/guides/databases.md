---
title: Databases
description: SQLite and PostgreSQL from Fastc — opening a database, typed queries, migrations, transactions, table records and how to test them.
status: std:sqlite, std:postgres, sql_blocks, sql_transactions
---
:::warning Experimental
std.sqlite, std.postgres and SQL blocks are experimental.
:::

The language side of SQL (blocks, schemas, predicates, transactions and table records) is on [SQL and databases](../language/sql.html). This guide is the practical path.

## SQLite in three steps

1. Open it: `db = open("app.db")?` (or `":memory:"` in tests).
2. Give it a schema: `[database.main] migrations = "migrations/main"` in `fastc.toml`, files `0001_name.sql`, and `db.migrate()?` at start-up. Without migrations a program has one database, `main`, with no schema, and blocks are checked when they run.
3. Query it with `sql { … }` and `one`, `maybe`, `all` and `run`, reading rows into records.

@example std/sqlite.fc run

## Transactions that act once

`transaction db as tx { … }` keeps every write or none. `claim(tx, key)` records a request's key in the same transaction, so a request retried after a timeout moves nothing twice; the `transfer` recipe is a complete example:

```sh
$ fastc agent recipe transfer > transfer.fc
$ fastc test transfer.fc
```

## A schema checked when compiling

@example library/main.fc run

Run `fastc explain sql main.fc` to see what the checker proved about each statement, and `fastc db status main app.db` to see which migrations a database file has.

## Serving SQLite from workers

Open the database in each worker (the `state:` function of `serve`), not in `main`. Set WAL mode once before the workers start, so they read while one writes:

```text
exec(db, "PRAGMA journal_mode=WAL")
```

The `library_api` recipe does this. `Busy` is the error a write gets when another holds the lock; `retryable(e)` is true for it, and Fastc never retries by itself.

## Testing

Open `":memory:"` in each test, apply the migrations or create the tables, and call your functions or your routes. Every test runs in its own process, so tests don't share a database.

## PostgreSQL

@status sql_postgres

Set `engine = "postgres"` on the database in `fastc.toml`, then connect with a URL read from a file:

@file pg/fastc.toml toml

@example pg/main.fc check

- `connect` requires verified TLS (`sslmode=verify-full`, the only mode accepted) and SCRAM-SHA-256 authentication. A server asking for `md5` or `password` is refused, and so is `sslmode=require` in the URL ("sslmode=require doesn't verify the server"). Trust a private CA with `sslrootcert=/path`.
- For local development without TLS: `connect(url, insecure_local: true)`, refused unless every host is a Unix socket, `localhost` (taken as 127.0.0.1 and ::1, never looked up) or a loopback address. The hosts are settled before connecting, from the URL, else PGHOST, PGHOSTADDR and PGPORT, and passed to libpq explicitly, so the environment can't send the connection elsewhere; a service file is refused.
- A text value holding a NUL byte fails with `Range` instead of being bound shorter: PostgreSQL's `text` can't store one.
- The same `sql { … }` blocks run with `one`, `maybe`, `all` and `run`; `exec(db, script)` runs text without values. `transaction` blocks work, each form an isolation level, (`transaction` READ COMMITTED, `snapshot` REPEATABLE READ, `serializable` SERIALIZABLE), and `SELECT … FOR UPDATE [SKIP LOCKED | NOWAIT]` locks rows inside a write transaction block.
- Not yet on PostgreSQL: `table` records, `rows`, `query`, migrations and pools.
- Building needs libpq's headers, found with `pg_config` (install libpq-dev).

## UUID keys

std.uuid's `v7()` makes keys that sort by creation time, so they insert in order. On SQLite `$id` binds a `Uuid` as its 16 bytes (declare the column `BLOB`); on PostgreSQL it binds as text, and a `Uuid` field reads only a `uuid` column. The `uuid_keys` recipe is a complete example.
