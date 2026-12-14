# ADR 0045 — `std.sqlite`: an embedded database

- **Status:** Accepted 2026-12-11. Implemented 2026-12-12, experimental:
  see Implementation status.
- **Date:** 2026-12-11

## Context

Phase 6's `examples/todo-api` is CRUD over SQLite, with typed errors
mapped to HTTP status codes. ADR 0043 puts SQLite in `std`, linking
`-lsqlite3` only for programs that import `std.sqlite`. ADR 0042 sets the
C boundary.

Three things about SQLite's C API shape this design:

- Binding text or a blob with `sqlite3_bind_text64` needs
  `SQLITE_TRANSIENT`, a pointer-valued macro that can't cross ADR 0042's
  boundary.
- Column text can contain NUL bytes. Its length comes from
  `sqlite3_column_bytes`, so reading it as a `cstr` would cut it short.
- SQLite calls block on disk I/O and on locks held by other connections.

fastc has no reflection, so rows can't become records automatically.

## Decision

### Exports

```
export type Db                 # a connection, closed when dropped

export type Value = Null | Int(v: int) | Float(v: float) | Text(v: str) | Blob(v: [byte])

export type SqlError =
    CantOpen(message: str) | Busy(message: str) | Constraint(message: str)
    | ReadOnly(message: str) | NotText(column: int)
    | Other(code: int, message: str)

export fn open(path: str) -> Db fails SqlError
export fn exec(db: Db, sql: str) fails SqlError
export fn run(db: Db, sql: str, params: [Value]) -> int fails SqlError
export fn query(db: Db, sql: str, params: [Value]) -> [[Value]] fails SqlError
export fn last_id(db: Db) -> int
```

### Behavior

- **`open`** creates the file if needed, opening it read-write. `":memory:"`
  gives a private in-memory database. The busy timeout is 5 seconds, so
  a lock held briefly elsewhere waits instead of failing at once.
- **`exec`** runs SQL that may contain several statements but no
  parameters: schema setup, `BEGIN`, `COMMIT`.
- **`run`** executes one statement with `?` parameters and returns how many
  rows it changed.
- **`query`** executes one statement and returns every row, each a list of
  values in column order. The parameter count must match the statement's
  placeholders, or it fails with `Other` and SQLite's own message.
- **Parameters bind by type:**
  - `Int` binds as a 64-bit integer, `Float` as a double, `Text` as UTF-8
    and `Blob` as bytes.
  - `Null` binds as NULL. A NaN `Float` also becomes NULL, as SQLite
    does.
- **Columns come back by SQLite's storage class.** Text that isn't UTF-8
  fails with `NotText(column)` instead of being replaced or truncated.
- **Errors map from SQLite's primary result code:**
  - `SQLITE_CANTOPEN` gives `CantOpen`, `SQLITE_BUSY` and
    `SQLITE_LOCKED` give `Busy`, `SQLITE_CONSTRAINT` gives `Constraint`,
    and `SQLITE_READONLY` gives `ReadOnly`.
  - Anything else is `Other(code)`.
  - Each carries `sqlite3_errmsg`'s text, so `todo-api` can match
    `Constraint` and answer 409.
- **Statements are prepared, used and finalized inside each call.** No
  statement handle escapes, so no statement can outlive its database or
  be used after an error.

### Implementation shape

`std/sqlite.fc` holds two private handles,
`type Conn = ptr sqlite3 drop sqlite3_close_v2` and
`type Stmt = ptr sqlite3_stmt drop sqlite3_finalize`, plus the typed
wrappers. `Db` is a record around a `Conn`. `sqlite3_close_v2` defers
the close until any remaining statements are finalized, so the order in
which handles are dropped can't matter.

`std/sqlite.c` is the std shim for what the boundary can't express:
- binding text and blobs with `SQLITE_TRANSIENT`;
- copying a column's exact bytes into a `mut [byte]` that the wrapper
  sized from `sqlite3_column_bytes`, using `[0].repeat(n)` (ADR 0042,
  resolved question 3).

## Rejected alternatives

- **Exposing prepared statements** (`prepare`, `step`, `bind`). That's
  more speed for repeated queries, but it hands users a handle whose
  correct use depends on call order, and it isn't needed for `todo-api`.
  A statement cache inside `Db` can come later without changing any
  signature.
- **Rows as records** (`query<Todo>(…)`). That needs compile-time
  generated mapping. The standard library roadmap plans that for
  `std.json` (SL4), and SQLite should reuse that design, not invent its
  own first.
- **Lazy row iteration.** It keeps a statement alive across user code, so
  `Db` could be dropped mid-iteration. Eager rows are simple and correct,
  and `todo-api` result sets are small. A cursor can be added when a
  workload needs it.
- **One error record with a numeric code.** `todo-api` maps errors to HTTP
  statuses, and a sum type makes that an exhaustive `match`.

## Consequences

- Every call blocks the thread while SQLite works. In phase 6's readiness
  loop, a slow query stalls that core's other connections. The
  concurrency contract's "bounded blocking FFI bridge" (gate 4) is where
  that gets fixed; until then, `todo-api` measures it and reports it.
- Goldens use `":memory:"` databases, so they need no files or cleanup.
- The gate needs `libsqlite3` and its headers; `gate.sh` checks for them
  up front.
- A deliberate-mistake golden replaces `sqlite3_close_v2` with a no-op
  destructor. LeakSanitizer then reports SQLite's leaked memory, and the
  debug run must fail (the phase 4 exit check).
- Like every std module, it is labeled experimental until the first
  release (ADR 0043).

## Implementation status

As of 2026-12-12, `std/sqlite.fc` and `std/sqlite.c` implement every
export and behavior above. Details settled in implementation:

- **Prepared statements are cached,** up to 64 per connection, keyed by
  their SQL. `run` and `query` borrow one for the call and reset it after,
  which also ends its read of the database; the least recently used idle
  statement is evicted. Closing a connection finalizes what its cache
  holds. The cache is per process and unlocked, as fastc runs one thread.
  On `bench/http/`'s `/db` read, one core, it took fastc from 22,185 to
  32,249 requests a second. Tested by `tests/golden/std_sqlite_cache.fc`.

- `Db` is `export type Db(conn: Conn)`. fastc has no opaque exported
  types, so the field shows in `fastc docs std.sqlite`, but its type is
  private and no export makes or takes a `Conn`.
- `run` and `query` refuse SQL holding more than one statement with
  `Other(SQLITE_MISUSE)`, naming `exec`, so a second statement is never
  dropped silently.
- A wrong parameter count fails with `Other(SQLITE_RANGE)` and a message
  giving both counts, not SQLite's own message, because SQLite binds
  missing parameters as NULL without complaint.
- The shim also wraps `sqlite3_exec` (no callback), the 64-bit integer
  calls (`sqlite3_int64` is `long long`, which the boundary doesn't name)
  and `sqlite3_last_insert_rowid`.
- `gate.sh` doesn't check for `libsqlite3` up front: the golden fails to
  build without it, naming the missing header.

Tests: `tests/golden/std_sqlite.fc` (debug with the sanitizers and
release), `a_destructor_that_does_not_close_fails_the_leak_check` in
`crates/cli/tests/extern_blocks.rs` (the deliberate mistake: a destructor
that doesn't close leaks SQLite's memory and the debug run fails), and
`examples/applications/todos.fc`.

Amended 2026-12-13 by [ADR 0062](0062-foundations.md) slice 3: `exec`,
`run` and `query` take `sql: Sql`, a `literal` type: a string literal
without `{…}` holes is one where an `Sql` is expected, and text built at
run time becomes one only through `trusted(text, reason:)`. The
signatures above are the original ones.

### Measured cost per query (amended for the next release)

A report that a SQLite-backed list served by `serve_workers` scaled
poorly from 1 to 4 to 8 workers (0.2.3, WSL2, `ab`) prompted a look at
what each query costs a worker. Measured on a shared 4-CPU cloud VM with
`strace` and `perf`, on a 10-row `SELECT … ORDER BY id LIMIT 10`:

- **The statement cache works.** A repeated query prepares nothing: no
  parser or planner shows in the profile.
- **The connection no longer has its own mutex.** SQLite's default
  (serialized) mode locks a mutex around every call on a connection. A
  fastc process runs one thread, so `open` now uses `sqlite3_open_v2`
  with `SQLITE_OPEN_NOMUTEX` and otherwise `sqlite3_open`'s flags
  (read-write, created when missing, a file name rather than a URI).
  Mutex calls went from about 3% of a worker's CPU to 0.3%.
- **A read in the default rollback-journal mode costs eight system
  calls:** a shared lock on the file taken and dropped (four `fcntl`),
  a look for a hot journal and for a WAL file (two `stat`), the file's
  change counter (`pread`) and its size (`fstat`). That is about 10% of
  a worker's CPU with one worker. In WAL mode the same read makes three:
  a read lock on the `-shm` file, its release, and an `fstat`. The
  workers' locks are shared, so none waits for another; the kernel's
  lock list for the file cost about 3% of a worker's CPU at 4 workers.
- **`open` doesn't turn WAL on.** The journal mode is stored in the
  database file, so every program that opens the file afterwards uses
  it too; WAL adds `-wal` and `-shm` files beside the database, relies
  on shared memory and so doesn't work on a network file system, and
  even a process that only reads needs to write the `-shm` file. An app
  with several workers sets it once, before they start, with
  `exec(db, "PRAGMA journal_mode=WAL")`, as
  `examples/applications/todo_server.fc` and the `library_api` recipe
  do. Setting it in each worker as they all start can fail with `Busy`
  ("database is locked") while another converts the file. With WAL, a
  worker's CPU per request on the list dropped by 0-20% in these runs,
  within the VM's noise at one worker.

Tests: the behavior of `open` is unchanged and covered by
`tests/golden/std_sqlite.fc` (an in-memory database, and `CantOpen` for
a missing directory) and the `library_api` recipe's tests in
`crates/cli/tests/embedded_examples.rs`.
