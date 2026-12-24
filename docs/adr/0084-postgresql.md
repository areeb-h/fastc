# ADR 0084: PostgreSQL: protocol, driver, types, catalogue and security

- **Status:** Accepted in direction 2026-12-14 (the owner's review),
  with *Revision 1* as acceptance tests and *Revision 2* (isolation and
  row locking, proposed 2026-12-15). PG1 is implemented (2026-12-15,
  experimental): see *PG1 as built*. PG3's first slice, transaction
  blocks with Revision 2's isolation forms, is implemented (2026-12-15,
  experimental): see *PG3a as built*; its second, checked row locks, in
  *PG3b as built*.
- **Date:** 2026-12-14
- **Builds on:**
  - ADR 0083 (the language layer, the Native Data IR, named databases,
    transactions);
  - ADR 0085 (effects);
  - ADR 0086 (decimal);
  - ADR 0087 (concurrency);
  - ADR 0088 (schema contracts);
  - ADR 0061 (`Secret`);
  - the standard-library roadmap:
    - SL6: std.time, std.date, std.uuid;
    - SL8: std.tls, with audited TLS and never bespoke cryptography;
    - SL11: official integrations, where PostgreSQL is an official
      package, linked only when imported.

## Context

The owner chose PostgreSQL as Fastc's production database, with PostgreSQL
19 as the first qualification target and later versions kept working.
SQLite stays first-class for embedded use.

ADR 0083 keeps the language engine-neutral, so this ADR is the PostgreSQL
engine.

The PostgreSQL 19 facts behind that choice (its release date, support
window, and features such as `ON CONFLICT … DO SELECT` and `WAIT FOR LSN`)
come from the owner's review and are **not verified here**. PG0 checks
them against the release notes before anything depends on them. Nothing
in this design needs a version-specific feature, because SQL passes
through unchanged (ADR 0083 section 1).

## Decision

### 1. Packaging

PostgreSQL support is the official package `postgres`, per the
standard-library roadmap, not a std module:

```fastc
import postgres.{Db, connect}
import std.sql.{SqlError}
```

*Amended by ADR 0083 Revision 4 (2026-12-15):* there is no `PgError`;
PostgreSQL fails with std.sql's `SqlError`, like every engine, its
SQLSTATE in `Engine(code:, message:)` when no kind fits. Official
packages don't exist yet, so PG1 ships as `std.postgres`, linked (with
libpq) only when imported, as std.sqlite is; it moves to the package
when packages ship with the compiler.

- It is versioned with the compiler and checked by the same gates.
- It is linked only when imported, so programs that don't use it pay
  nothing.
- The compiler itself gains no PostgreSQL code beyond the engine
  description of section 5, which reads a catalogue file.

### 2. Two drivers, in order

| Stage | Driver | Purpose |
| --- | --- | --- |
| PG1–PG4 | **libpq**, through `extern` (ADR 0042), in its asynchronous API: `PQsendQueryPrepared`, `PQsocket`, `PQconsumeInput`, and pipeline mode | A correct, complete reference: authentication, TLS, protocol edge cases. The system's OpenSSL, through libpq, does the TLS |
| PG6 | **A native protocol implementation in Fastc**, over std.net and std.tls | Specialized codecs straight into records, no libpq copies, and integration with ADR 0087's scheduler. Adopted only if it beats libpq by measurement and passes the same conformance suite |

- **No TLS or cryptography is written for Fastc.** The native driver uses
  std.tls (SL8), which wraps an audited library. SCRAM-SHA-256 uses
  std.crypto's audited primitives: HMAC-SHA-256 and SHA-256 exist; PBKDF2
  is added and tested against RFC vectors.
- **The two drivers are compared by one conformance suite:** the same
  statements, errors, cancellation and failure injection, with results
  identical.

### 3. Protocol use

- **Extended query only:** `Parse`, `Bind`, `Describe`, `Execute`,
  `Sync`. Simple query is used only for `exec`'s setup scripts.
- **Named prepared statements per connection,** keyed by ADR 0083's
  statement number, with its budgets.
- **Binary format for parameters and results** of every type with a
  codec (section 4). Text format is used only for types without one,
  which are then refused when compiling unless decoded as `str`.
- **Pipelining:**
  - Independent statements are sent without waiting for each answer,
    with a `Sync` per statement. A failure is therefore attributed to its
    statement and doesn't abort unrelated ones outside a transaction.
  - It is used first by the runtime where it is invisible: the key
    operations' `insert` and `RETURNING`, and `Bind` and `Execute`
    together.
  - An explicit form for the program (the owner's `batch db { … }`) is
    designed after PG4 measures the gain, and preferably falls out of
    ADR 0087's suspension without new syntax.
  - Statements are never reordered, and dependent statements are never
    pipelined.
- **Cancellation.** A deadline or a cancelled request sends
  `CancelRequest` on a new connection, using the protocol's longer
  cancel key where the server offers it. The statement then fails with
  `Cancelled`, and the connection is recovered or discarded (section 6).
- **`COPY`:** `FROM STDIN` and `TO STDOUT` in binary format, for bulk
  load and export, as `for`-only streams like `rows` (ADR 0083
  section 10). `COPY` to and from server files is refused (ADR 0083
  section 3).
- **`LISTEN` and `NOTIFY`:** `notifications(db)` as a `for`-only stream
  on a dedicated connection, outside the pool.

### 4. Types and codecs

| PostgreSQL | Fastc | Rule |
| --- | --- | --- |
| `smallint`, `integer`, `bigint` | `i16`, `i32`, `i64` (`int` is `i64`) | Decoding into a narrower type is checked |
| `numeric(p, s)` | `decimal[p, s]` (ADR 0086) | Never `float`. Binary base-10000 digits, checked against the target's precision and scale |
| `real`, `double precision` | `f32` (ADR 0064, not yet in Fastc), `float` | NaN and infinities decode; binding NaN is allowed, since PostgreSQL stores it |
| `boolean` | `bool` | |
| `text`, `varchar(n)`, `char(n)` | `str` | `varchar(n)`'s limit is part of the contract (ADR 0088) |
| `bytea` | `[byte]` | |
| `uuid` | `Uuid` (std.uuid, ADR 0100) | 16 bytes; read only from `uuid` (U4: bound and read as text in PG1's text format, binary in PG2) |
| `date` | `date` (std.date) | Days from 2000-01-01; `infinity` refused unless the target allows it |
| `timestamptz` | `timestamp` (std.time) | Microseconds since 2000-01-01 UTC |
| `timestamp` (no zone) | `datetime` (std.time) | Kept distinct from `timestamp` |
| `interval` | `interval` (std.duration) | Months, days and microseconds kept separately |
| `jsonb`, `json` | any `Decode` type, or `json.Value` | Typed by std.json |
| arrays `T[]` | `[T]` | One dimension; element `NULL` only into `[T?]`; bound as arrays, so `= ANY($ids)` replaces `IN` lists |
| enums | fieldless sum types | Labels compared with the catalogue |
| composite types | records | Fields by name |
| ranges | `Range[T]` (later) | |
| anything else | refused when compiling | Help: `CAST` in SQL, or decode as `str` |

The time, date, UUID and duration types are std's (SL6) and are designed
in their own ADRs; this ADR only fixes their encodings. They are
prerequisites of PG2.

### 5. Checking when compiling: the catalogue

PostgreSQL can't run inside the compiler, so checking uses a catalogue
file:

```sh
fastc db schema ledger --refresh   # needs a PostgreSQL 19 server given explicitly
fastc check                        # offline, against db/ledger.lock
```

- **`--refresh` builds the catalogue.** It:
  1. creates a scratch database on a server given by URL. That is CI's
     `postgres:19` container or a local server, never production; it
     refuses a database that isn't empty;
  2. applies the migrations;
  3. reads `pg_catalog`: tables, columns, types, nullability,
     constraints, enums, composites, functions and required extensions;
  4. `Describe`s every statement in the program, recording parameter
     and result types, with each column's table OID and attribute;
  5. writes `db/ledger.lock`.

  The lock is deterministic: sorted, with no OIDs that vary between
  servers. It records the server version, the migration checksums and
  each statement's hash.
- **`fastc check` reads only the lock.**
  - A statement whose hash is in it gets ADR 0083's three levels, with
    the same conservative shape analysis for nullability. Origin
    metadata can't see an outer join here either.
  - A new or changed statement not in the lock is **unverified**: a
    warning saying `--refresh` is needed, every column unknown, and
    decoding checked. It is never reported as checked.
- **CI** runs `fastc db schema ledger --refresh --check`, which fails if
  the lock is stale.
- **Hermetic.** The compiler never connects anywhere during `check` or
  `build`. Only `--refresh` and `inspect` connect, and only to a server
  given explicitly.

### 6. Connections and pools

- **`postgres.connect(database: "ledger", url: Secret[str])`.** The URL
  is a `Secret` and is never logged. Its options are checked: `sslmode`
  must be `verify-full` unless the host is a Unix socket, `localhost` or a
  loopback address (PG1 as built says how each is judged),
  and that exception is stated by `insecure_local: true`.
- **A pool per worker process, bounded.**

  ```toml
  [database.ledger.pool]
  max = 4                    # per worker
  max_total = 32             # across workers; serve_workers refuses to start if workers × max exceeds it
  acquire_timeout = "2s"
  idle_timeout = "5m"
  ```

  `max_total` exists because eight workers with sixteen connections each
  would hold 128 server connections. The sum is checked when the server
  starts.
- **Affinity.**
  - A transaction pins one connection from `BEGIN` to the end of its
    block (ADR 0083 section 8).
  - Outside transactions, each statement takes and returns a connection.
- **Returned connections are clean.** Before reuse, a connection that was
  in a transaction, had a failure, or had session settings changed is
  reset (`DISCARD ALL` when it isn't behind a pooler). A protocol error
  or an uncertain state discards the connection instead.
- **PgBouncer.** In transaction-pooling mode, named prepared statements
  need PgBouncer's protocol-level support (`max_prepared_statements`).
  `[database.ledger] pooler = "pgbouncer-transaction"` switches the
  driver to unnamed statements when it lacks that support. PG7 qualifies
  it.

### 7. Transactions on PostgreSQL

ADR 0083 section 8's forms map to:

| Form | Statement |
| --- | --- |
| `transaction` | `BEGIN ISOLATION LEVEL READ COMMITTED` |
| `transaction read` | `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY`: one snapshot, enforced by the server |
| `transaction serializable` | `BEGIN ISOLATION LEVEL SERIALIZABLE` |

*Revision 2* adds `snapshot`, `read serializable`, per-transaction
`lock_timeout` and checked row locks.

Errors, by SQLSTATE:

| Error | SQLSTATE | Meaning |
| --- | --- | --- |
| `SerializationFailure` | `40001` | Retryable |
| `Deadlock` | `40P01` | Retryable |
| `TransactionAborted` | `25P02` | A statement after a failure (ADR 0083 requires a savepoint to catch one) |
| `Constraint(kind:, name:)` | `23xxx` | With the constraint's name |
| `CommitUnknown` | none | The connection was lost during `COMMIT`. Not retryable; the guide's recipe uses an idempotency key |

### 8. Security

| Layer | Requirement |
| --- | --- |
| Transport | `verify-full` TLS; channel binding required when the server offers `SCRAM-SHA-256-PLUS` |
| Authentication | SCRAM-SHA-256 only. `password` and `md5` are refused by default, with the refusal naming the setting |
| Credentials | `Secret[str]`, from std.process's environment or a file; never logged, never in `Sql` output |
| SQL | ADR 0083's binding; `trusted` text audited by `fastc docs --check-index`, as logs are |
| Authorization | Least-privilege roles are documented; `fastc db inspect --privileges` compares a role's grants with what the program's statements need (ADR 0088) |
| Row-level security | `security.set_context(tx, name, value)` runs `SET LOCAL` via `set_config(…, true)` inside a transaction only, so it ends with the transaction and can't leak to the next pool user. Session-level `SET` is refused in blocks |
| Diagnostics | Bound values never appear in errors or logs; constraint errors give the constraint's name, not the row |
| Driver | The native driver's message parser is fuzzed (as std.http's is) before PG6 ships; malformed or oversized messages discard the connection |

### 9. Benchmarks

PG4 and PG6 compare against:

- C libpq;
- Rust SQLx and tokio-postgres;
- Go pgx;
- Java JDBC;
- Python asyncpg.

The comparisons use equivalent queries, connection counts, durability
settings, server configuration and hardware, with each client's CPU time
reported. Fastc's driver isn't assumed to be faster. Results are reported
whichever way they fall.

**Measured:**

- throughput;
- p50, p95 and p99 latency;
- CPU cycles per row;
- allocations;
- peak memory;
- connection scaling;
- cancellation latency;
- recovery after a killed connection.

**Workloads:**

- a key lookup;
- a join;
- JSONB;
- a bulk insert;
- `COPY`;
- concurrent transfers;
- streaming ten million rows.

## Rejected alternatives

- **Only a native driver from the start.** It would rebuild
  authentication and protocol edge cases without a reference to compare
  against.
- **Only libpq for good.** That means copies through `PGresult`, and its
  own event loop beside ADR 0087's. It is kept as the reference.
- **TLS written for Fastc.** No: audited libraries only.
- **Connecting to a database from `fastc check`.** That isn't hermetic.
- **Automatic retries in the driver.** See ADR 0085.
- **Session-level `SET` for request identity.** It leaks across pool
  users.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| PG0 | Verify PostgreSQL 19's release and the features cited; the CI container; the conformance suite's first cases; libpq's build and static linking measured | Facts confirmed against the release notes; sizes recorded |
| PG1 | `connect` over libpq, TLS `verify-full`, SCRAM and channel binding; `exec`, `one`, `maybe`, `all`, `run` with text format | Refuses `md5`, `password` and unverified TLS; secrets absent from all output |
| PG2 | Binary codecs for section 4's types (needs ADR 0086 and SL6's types) | Round-trip and boundary tests per type; `numeric` never decoded through `float` |
| PG3 | Pools, `max_total`, affinity, reset, transactions with *Revision 2*'s isolation forms and row locks, savepoints, SQLSTATE errors, cancellation | No session state leaks between pool users (test); `40001` and `40P01` typed; `CommitUnknown` injected |
| PG4 | Prepared statement slots, pipelining inside the runtime; benchmarks against libpq, pgx, SQLx | Numbers with method |
| PG5 | The catalogue: `--refresh`, the lock, offline checks, unverified statements | A stale lock fails CI; an outer join's column is unknown |
| PG6 | The native driver | Conformance identical to libpq; fuzzed; faster by measurement, or not adopted |
| PG7 | PgBouncer, `COPY`, `LISTEN`/`NOTIFY`, row-level security context, privilege inspection | Each qualified against PostgreSQL 19 |
| PG8 | PostgreSQL 20 and later: the suite run against each new release in CI | Release notes checked; differences recorded |

Later work, each in its own ADR when designed:

- a std transactional outbox (an outbox table written in the same
  transaction, and a dispatcher delivering at least once);
- read replicas, with routing by ADR 0085's effects;
- logical replication.

## Revision 1 (2026-12-14, after the owner's review)

- **PostgreSQL 19's release.** The owner's review reports checking the
  official release notes: released November 19, 2026, supported to
  November 2031, with get-or-create, standby consistency and the
  asynchronous I/O work confirmed. Network access here doesn't reach
  postgresql.org, so PG0 records the release-notes links alongside this.
- **Bounded results with libpq.**
  - `rows`, `columns` and large `all` results use libpq's single-row
    mode (`PQsetSingleRowMode`), or chunked mode
    (`PQsetChunkedRowsMode`, libpq 17 and later) where the library has
    it, so a result is never held whole in a `PGresult`.
  - `all` keeps the materialized form, with a result-size limit per
    database (`[database.NAME] max_result = "64MiB"`, set by PG0's
    measurements), failing with `ResultTooLarge` past it.
- **Resetting a connection forgets its prepared statements.**
  `DISCARD ALL` deallocates them, so the pool clears the connection's
  statement slots in the same step. The next use prepares again.
  Connections whose session wasn't changed don't need `DISCARD ALL`: an
  idle `ROLLBACK` is enough, which keeps their statements. Which changes
  need the full reset is listed, and tested, in PG3.
- **Cancellation uses the same TLS as the connection.** Cancel requests
  are sent encrypted and verified like their connection, through
  libpq 17's `PQcancelCreate` and the native driver's equivalent. Where
  the server or library can't, cancellation is sent only over a Unix
  socket or to `localhost`. Otherwise the connection is closed instead.
- **Cancellation races.** A cancel may arrive after the statement has
  finished, or during the next one. The pool returns a cancelled
  connection only after reading the statement's final result (an error
  or completion) and a `ReadyForQuery` showing it idle. In any other
  state the connection is discarded. A cancel is never sent for a
  statement other than the one it was meant for, because cancellation
  happens before the connection can be used again.

Each item is an acceptance test in PG1 to PG4.

## Revision 2 (2026-12-15): isolation and row locking

Proposed at the owner's request, after an outside review suggested
`transaction db as tx isolation serializable` and locking for financial
programs. Section 7 already maps three forms; this revision completes the
set and adds row locks, as part of PG3. The isolation forms are
implemented (*PG3a as built*), and so are row locks (*PG3b as built*)
and the per-transaction limits (*PG3c as built*).

**Isolation stays a word after `transaction`, not a trailing clause.**
`read` and `serializable` are already contextual words there (ADR 0083
section 8, DB5). A separate `isolation …` clause would give two
spellings for one choice. The forms, with what each runs:

| Form | PostgreSQL | SQLite |
| --- | --- | --- |
| `transaction db as tx` | `BEGIN ISOLATION LEVEL READ COMMITTED` | `BEGIN IMMEDIATE` |
| `transaction snapshot db as tx` (new) | `BEGIN ISOLATION LEVEL REPEATABLE READ` | as `transaction` |
| `transaction serializable db as tx` | `BEGIN ISOLATION LEVEL SERIALIZABLE` | as `transaction` |
| `transaction read db as tx` | `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY` | `BEGIN DEFERRED` with `PRAGMA query_only = 1` |
| `transaction read serializable db as tx` (new) | `BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY DEFERRABLE` | as `transaction read` |

- **`snapshot`, not `repeatable read`.** PostgreSQL's REPEATABLE READ is
  snapshot isolation: it prevents more anomalies than the standard's
  name promises, and still allows write skew. The word says what the
  program gets. The guide's table explains each anomaly a form allows.
- **SQLite gives every write form serializable behaviour** (one writer),
  so the stronger words are accepted there and change nothing. `explain
  sql` reports the level each engine actually runs, not the word written.
- **`read serializable`** waits for a snapshot that can't see a
  serialization anomaly and then can't fail with `40001`: the form for
  long reports over a busy database.
- **No automatic retry**, as ADR 0083 section 8 decided.
  `SerializationFailure` (`40001`) and `Deadlock` (`40P01`) stay typed
  and retryable. `retryable(e)` is for the program's own loop, and ADR
  0085's `retry N` only where effects allow it.
- **Per-transaction limits.** `transaction db as tx lock_timeout 2s
  { … }` runs `SET LOCAL lock_timeout`, failing with `Busy` (`55P03`,
  PG1's mapping). `statement_timeout` is set the same way. Both end with
  the transaction, so nothing leaks to the next pool user (section 6).
  SQLite takes `lock_timeout` as its busy timeout for that transaction.

**Row locks are written in the SQL, and checked:**

- `SELECT … FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE` and `FOR KEY
  SHARE`, with `NOWAIT` or `SKIP LOCKED`, are accepted in a PostgreSQL
  `sql { … }` block **only inside a write transaction**. Outside one, the
  lock would end with the statement, so the checker refuses it, saying
  to open a `transaction`. In `transaction read` it is refused, because
  PostgreSQL refuses it there too.
- On SQLite they are refused by name: the write transaction already
  holds the database's one write lock, and SQLite has no row locks.
- `NOWAIT` fails with `Busy` (`55P03`) when a row is taken. `SKIP LOCKED`
  is the queue-consumer form, and the guide shows it with a job table.
- `explain sql --json` gains `isolation` per transaction and `locks`
  per statement (the strength and the tables), so a review can find
  every place a program locks rows.
- `table` records gain no lock method of their own here: `db.get[T]`
  stays a plain read. A locking read is a `sql { … }` block. Whether
  `tx.lock[T](id)` is worth adding is decided after PG3, from programs
  that use the blocks.

**Acceptance (in PG3):**

- each form runs exactly the statement in the table above, shown by
  `explain sql`;
- a write-skew test commits under `snapshot`, and fails with
  `SerializationFailure` under `serializable`;
- `FOR UPDATE` blocks a second connection until commit; `NOWAIT` gives
  `Busy`; `SKIP LOCKED` lets two consumers take different rows;
- the refusals: a lock outside a transaction, in `read`, and on SQLite;
- `lock_timeout` ends with the transaction, and the next pool user sees
  the server's default.

## PG1 as built (2026-12-15)

PG1 ships as `std.postgres` (section 1's amendment): `std/postgres.fc`
and its libpq shim `std/postgres.c`, linked with `-lpq` only into
programs that import it. The compiler finds libpq's headers and library
with `pg_config --includedir` and `--libdir`, so Debian's
`/usr/include/postgresql` and Homebrew's keg work without flags.

- **API.** `connect(url: Secret[str], database: str = "", insecure_local:
  bool = false) -> Db fails SqlError`, then `exec` (text without values,
  several statements allowed), `one`, `maybe`, `all` and `run` (a
  `sql { … }` block, or a literal with `$1`, `$2`… values). Errors are
  std.sql's `SqlError` (ADR 0083 Revision 4).
- **Checking.** `fastc.toml` takes `engine = "postgres"`. `connect` must
  name a PostgreSQL database and `open` a SQLite one; a program with no
  manifest has an implicit SQLite `main`, so `connect` there is an error
  naming `[database.main] engine = "postgres"`. A PostgreSQL database
  refuses `migrations`, `sqlite_minimum` and `exclusive`, since its schema
  comes from the catalogue (PG5). The checker knows each engine's own
  `one`, `from_row` and row readers per module, so a record's decoder is
  written with the readers of the module that runs it.
- **The connection policy (section 8), enforced before libpq is asked:**
  - `sslmode` must be `verify-full` or absent; it is then set to
    `verify-full` explicitly, so `PGSSLMODE` can't weaken it;
  - `require_auth` is set by `connect` to `scram-sha-256`, so a server
    asking for `password` or `md5` is refused; a `require_auth` in the
    URL is refused;
  - `channel_binding=disable` is refused. libpq's default, `prefer`, binds
    the login to the TLS session whenever the server offers
    SCRAM-SHA-256-PLUS;
  - `insecure_local` is accepted only when every host is a Unix socket,
    `localhost` or a loopback address. It allows no TLS, and also no
    authentication (`require_auth=scram-sha-256,none`, for a socket's
    peer or trust);
  - without `insecure_local`, a Unix socket is refused, since libpq never
    uses TLS on one whatever `sslmode` says;
  - a URL libpq can't parse is refused with a generic message: libpq's
    own can quote the text, which can hold the password.
- **Where it connects is decided before connecting** (2026-12-24,
  replacing the first version's checks of the URL's host and of the
  connected socket). The decision is made on the exact target libpq
  will use, and libpq is then given that target and every other option
  explicitly:
  - The options are worked out as libpq would: the URL's
    (`PQconninfoParse`), else the environment's and libpq's defaults
    (`PQconndefaults`: `PGHOST`, `PGHOSTADDR`, `PGPORT`, `PGSSLMODE`…).
    A service file (`service` in the URL, or `PGSERVICE`) is refused in
    both modes: it can name any host and settings, and libpq can't be
    asked what it holds without connecting. `PGSERVICEFILE` and
    `PGSYSCONFDIR` alone name no service, so they change nothing.
  - The hosts are read as libpq's connection options are: a `host` list
    and a `hostaddr` list of the same length, one port or one per host;
    an item of `hostaddr` is the address connected to whatever `host`
    says; else an empty `host` is the default socket directory, one
    starting with `/` or `@` (Linux's abstract sockets) a socket, and any
    other a name looked up. Lists of different lengths are refused.
  - With `insecure_local`, every host must be a socket or a numeric
    loopback address (127.0.0.0/8, `::1`, `::ffff:127.0.0.0/104`) that
    libpq reads without a lookup. `localhost`, in any case, is written as
    two hosts with `hostaddr` 127.0.0.1 and `::1`; any other name, even
    one that usually means this machine (`127.1`, `localhost.`,
    `ip6-localhost`), is refused, since DNS or a hosts file answers for
    it. A literal address is passed back in its canonical form as
    `hostaddr`.
  - Then every option with a value is passed to `PQconnectdbParams`
    (`expand_dbname=0`), the hosts as worked out, so no environment
    variable, service file or name lookup can change where it goes. A
    single default-socket host is libpq's empty `host`, which it reads
    as `PGHOST` again: read moments before in the same thread, it has no
    value either.
  - The policy options are set by `connect`, and the environment can
    only make them stricter: `sslmode=verify-full` (without
    `insecure_local`), `require_auth`, `channel_binding` (`require` if
    the URL or `PGCHANNELBINDING` says so, else `prefer`),
    `gssencmode=disable` (so GSSAPI encryption can't stand in for TLS;
    `gssencmode=require` in the URL is refused) and
    `ssl_min_protocol_version` (TLS 1.2, or 1.3 when asked). The CA
    (`sslrootcert`, `PGSSLROOTCERT`), client certificate and password
    file are still read from the URL or the environment: they say whom
    to trust and what to send, not where.
  - Once connected the socket is checked again, as a second line, not
    the decision: with `insecure_local` its peer must be this machine
    (`getpeername`), and without it the connection must use TLS
    (`PQsslInUse`).
- **Errors.** The SQLSTATE and the primary message only; the detail,
  which can show a row's values, is never read. `23xxx` is `Constraint`,
  `40001` `SerializationFailure`, `40P01` `Deadlock`, `25006` `ReadOnly`,
  `55P03` `Busy`, anything else `Engine(code: SQLSTATE, message)`. Server
  notices aren't printed. A data exception's primary message (class 22)
  quotes the value it couldn't take (`invalid input syntax for type
  integer: "…"`, `value "…" is out of range`), which may be a bound value,
  so its quoted parts are blanked and bytes after `: 0x` dropped; the
  test binds a marker value and checks it never appears.
- **Decoding, in text format.** `int` and the fixed integers read
  `smallint`, `integer`, `bigint` and `oid` (range-checked for narrower
  types); `float` reads `real` and `double precision`, and integers it
  holds exactly; `numeric` is refused as `float` (PG2 decodes it);
  `bool` reads `boolean`; `[byte]` reads `bytea` (hex); `str` reads any
  other type's text (`text`, `varchar`, dates, `uuid`, `json`…). Columns
  match fields by exact name. Since ADR 0100 U4, std.uuid's `Uuid` reads
  a `uuid` column (any other type is refused, naming the column) and is
  sent as its canonical text.
- **Values** are sent in text format, except `[byte]`, sent as binary
  `bytea`. A `bool` is sent as `1` or `0`, which `boolean` accepts.
  libpq ends a text-format value at its first NUL byte, and PostgreSQL's
  `text` can't hold one, so a `str` value holding a NUL fails with
  `Range(name: "$N", value: "text with a NUL byte")` before the
  statement is sent (2026-12-24), rather than being bound shorter.
- **Acceptance (crates/cli/tests/postgres.rs).** A private PostgreSQL
  server is started with TLS (an openssl CA and a `localhost`
  certificate) and roles for SCRAM, md5 and plain passwords. Tested:
  SCRAM over `verify-full` connects; md5 and `password` are refused;
  `require`, `verify-ca`, `prefer`, `disable` and an untrusted CA are
  refused; `require_auth` and `channel_binding=disable` in the URL are
  refused; `insecure_local` works on the socket, `localhost` and
  127.0.0.1, and is refused for a remote host, a name other than
  `localhost`, a list with one host elsewhere, and a remote `PGHOST`,
  `PGHOSTADDR` or service file, with a listener on a non-loopback
  address of the machine counting no connection attempt (and one over
  TLS, as a control); `PGSSLMODE`, `PGREQUIREAUTH`, `PGCHANNELBINDING`,
  `PGGSSENCMODE` and `PGSSLMINPROTOCOLVERSION` set weaker leave the
  connection on verified TLS; a socket without it is refused; rows decode (optional,
  `bytea`, `boolean`, `smallint`, `date`) with `NoRow`, `TooManyRows` and
  out-of-range errors; each SQLSTATE maps to its kind. No program's output
  contains the password, including a failed login. The tests fail,
  naming what is missing, when PostgreSQL's server programs aren't
  installed; CI's full gate installs `postgresql` and `libpq-dev`.

**Not yet, and where it lands:** libpq's synchronous calls
(`PQexecParams`) block the program while a statement runs; the
asynchronous API and pipelining are PG3 and PG4. A result is held whole
in its `PGresult`; single-row mode, `rows` and `max_result` come with
PG3. Transactions (since *PG3a*, below), pools, binary codecs (PG2), the catalogue and `table`
records (PG5, refused by name today) are later slices. PG0's measurements
(libpq's size, static linking) weren't taken before PG1. The `sql { … }`
lexer still ends a `/* … */` comment at its first `*/`, where PostgreSQL
nests them (review finding C18): a `}` inside a nested comment in a
block would end the block early. Fixing it changes the Rust lexer and its
Fastc port together, so it is a slice of its own. A hand-written `BEGIN`
or `COMMIT` is refused in a block when compiling, as on SQLite; `exec`
text is the program's own, as on SQLite.

## PG3a as built (2026-12-15)

`transaction` blocks run on std.postgres's `Db`, with every form in
*Revision 2*'s table. Experimental.

- **Statements.** Each form begins with exactly the statement in
  Revision 2's table: `transaction` READ COMMITTED, `snapshot`
  REPEATABLE READ, `serializable` SERIALIZABLE, `read` REPEATABLE READ
  READ ONLY, `read serializable` SERIALIZABLE READ ONLY DEFERRABLE. They
  end with `COMMIT` or `ROLLBACK`. `std/postgres.c` writes them in C;
  `crates/data/tests/engines.rs` checks they are the engine's
  (`crates/data/src/postgres.rs`). `explain sql` shows, for a statement
  in a block, the statement that begins it on its engine (`isolation` in
  `--json`, a key added to `fastc.explain.sql.v1`), so SQLite's
  `BEGIN IMMEDIATE` for `snapshot` is visible.
- **SQLite** accepts the new words: `snapshot` and `serializable` run
  as `transaction` (one writer), `read serializable` as `read`.
- **Savepoints.** A block begun on a block's handle is
  `SAVEPOINT fastc_N`, released at its end and rolled back to (then
  released) on failure, so `transaction tx as inner { … } catch e => …`
  undoes only the inner block, as on SQLite. PostgreSQL sets the
  isolation once, at BEGIN: a nested block on the same connection whose
  form isn't plain `transaction` or the outer block's own is refused when
  compiling (`transaction.nested_isolation`), since it would run weaker
  than written. A block on another connection is a transaction of its
  own.
- **The runtime's rules are SQLite's** (ADR 0083 section 8): while a
  block is open only its handle runs statements (`InTransaction`), a
  failure caught by a helper aborts the block (`TransactionAborted` at
  the next statement or at the end, its `first` shown as section 8
  shows an error: a data exception's quoted values blanked), and SQL written to begin, end or
  split a transaction (`BEGIN`, `START`, `COMMIT`, `END`, `ROLLBACK`,
  `ABORT`, `SAVEPOINT`, `RELEASE`, `PREPARE TRANSACTION`, first in any
  statement of `exec` or `run` text, outside quotes and comments) is
  refused before it runs with `InTransaction`. If SQL still leaves the
  connection outside its transaction, the block is aborted.
- **Errors.** `SerializationFailure` (40001) and `Deadlock` (40P01)
  stay typed and `retryable`, from a statement or from `COMMIT`. A
  connection lost during `COMMIT` fails with the new `CommitUnknown`
  (std.sql's `SqlError`), which isn't retryable, since the transaction
  may have been kept. A COMMIT the server answers with ROLLBACK is
  `TransactionAborted`. No automatic retry.
- **Tests** (`crates/cli/tests/postgres.rs`, against the private
  server): each form's isolation, read-only and deferrable settings as
  the server reports them from inside the block; keep and undo, a
  savepoint's caught failure, the server refusing a write in `read`, a
  hand-written `COMMIT` refused (with quoted and commented `COMMIT`s
  running), an aborted block, the connection's own handle refused; write
  skew committing under `snapshot` and failing with a retryable
  `SerializationFailure` under `serializable`; a backend terminated
  before `COMMIT` giving `CommitUnknown`; the nested-isolation and
  `read serializable` write refusals when compiling. The golden
  `sql_transactions.fc` runs the new words on SQLite, and the self-hosted
  parser reads them identically (`tests/self-host/parser/transactions.frag`).

**Not yet, from PG3:** pools (`[database.NAME.pool]`, `max_total`,
reset between users), which wait on ADR 0087's scheduler: a worker runs
one statement at a time today, so a pool of more than one connection
per worker would hold connections nothing can use. Single-row mode
with `max_result`, and cancellation are later slices of PG3. (Row locks
followed in PG3b, and per-transaction `lock_timeout` and
`statement_timeout` in PG3c.)

## PG3b as built (2026-12-15)

Row locks are written in the SQL and checked, as Revision 2 decided.
Experimental.

- **Found by the statement's shape** (`crates/data/src/shape.rs`):
  `FOR UPDATE`, `FOR NO KEY UPDATE`, `FOR SHARE` and `FOR KEY SHARE`, in
  a subquery too, with their `OF` tables and `NOWAIT` or `SKIP LOCKED`.
  `FOR` followed by anything else (`substring(x FROM 1 FOR 2)`) isn't a
  lock.
- **Refused when compiling** (`sql.row_lock`): on SQLite, by name; on
  PostgreSQL outside a `transaction` block, since the lock would end
  with the statement; in `read` and `read serializable` blocks, which
  PostgreSQL refuses. The rule is lexical: the statement must be written
  inside the block. A helper function that takes a `Db` and locks is
  refused, since nothing shows it is called with a block's handle; the
  locking read goes in the block itself. Relaxing this with a check when
  running is possible later without breaking a program.
- **`explain sql`** lists each statement's locks ("locks rows: FOR
  UPDATE SKIP LOCKED (of every table it reads, until the block ends)";
  `locks` in `--json`, each with `strength`, `of` and `wait`), so a
  review finds every place a program locks rows.
- **Tests:** `row_locks_last_until_the_block_ends` in
  `crates/cli/tests/postgres.rs`: a row held with `FOR UPDATE` makes a
  second connection's `NOWAIT` fail with `Busy` until the holding block
  ends, then succeed; two consumers using `SKIP LOCKED` take different
  jobs. `row_locks_are_refused_where_they_wouldnt_hold` checks the three
  refusals. A unit test covers the shapes. A lock that waits is shown
  through `NOWAIT`, since a test program runs one statement at a time.

## PG3c as built (2026-12-15)

Per-transaction limits, as Revision 2 decided. Experimental.

- **Written after the handle's name**: `transaction db as tx
  lock_timeout 2s statement_timeout 30s { … }`, either or both, in
  either order, each once. A duration is a whole number and its unit,
  `ms`, `s`, `m` or `h`, with no space between (`2s` is the number token
  followed at once by the unit's name), from 1ms to a day: `0s`, which
  would turn the limit off, and anything over `24h` are refused by the
  parser, as are `2 s` and `1.5s`. `lock_timeout` and
  `statement_timeout` are words only there; before, the name had to be
  followed by `{`, so no program changes meaning. The self-hosted parser
  reads them identically (`tests/self-host/parser/transactions.frag`).
- **PostgreSQL** runs `SET LOCAL lock_timeout = N` and `SET LOCAL
  statement_timeout = N` (milliseconds) right after `BEGIN` or the
  nested block's `SAVEPOINT`. `SET LOCAL` ends with the transaction, so
  nothing outlasts the outermost block: the connection's next user sees
  the server's setting, as section 6 requires of a pool. A `RELEASE`
  would keep a nested block's value for the rest of the enclosing
  block, so a nested block first reads the enclosing value
  (`current_setting`) and puts it back (`set_config(name, value, true)`,
  the value bound as a parameter) when it is released; a `ROLLBACK TO`
  undoes it by itself. A lock wait past `lock_timeout` is `Busy`
  (`55P03`); a statement past `statement_timeout` is `Engine(code:
  "57014")`. Both abort the block, like any failed statement.
- **SQLite** takes `lock_timeout` as its busy timeout while the block is
  open, set before `BEGIN IMMEDIATE` (which waits for the write lock),
  and puts back the one before (the connection's 5 seconds) when the
  block ends. SQLite stops no statement, so `statement_timeout` on a
  SQLite handle is refused when compiling
  (`transaction.statement_timeout`) rather than ignored.
- **`explain sql`** shows the limits each statement runs under as
  written, the innermost block's own or an enclosing one's ("limits:
  lock_timeout 2000ms (until the block ends)"; `lock_timeout_ms` and
  `statement_timeout_ms` in `--json`, `null` when not set). A block a
  helper opens on a handle it was given is outside this lexical view.
- **Tests:** `transaction_limits_end_with_their_block` in
  `crates/cli/tests/postgres.rs`: each block's `SET LOCAL` values, a
  nested block's put back after it is released and after it fails, a
  second connection's update of a held row failing with `Busy` after its
  block's `lock_timeout` (without one, a program running one statement
  at a time would wait for ever), a slow statement stopped by
  `statement_timeout`, and both connections back at the server's
  defaults afterwards. `a_blocks_lock_timeout_is_the_busy_timeout_while_it_is_open`
  in `crates/cli/tests/databases.rs`: on SQLite, a block with
  `lock_timeout 200ms` gives up on a held database in under two seconds,
  a plain block after it waits the connection's five, and
  `statement_timeout` is refused. `explain_sql_gives_levels_and_minimum`
  checks the explain output; the parser's refusals are fragments.
