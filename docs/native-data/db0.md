# DB0: the engine interface, database names and the shape analysis's cases

Status: DB0 of [ADR 0083](../adr/0083-native-data.md), the design record
for what DB1 and DB3 built: `sql { … }` (capability `sql_blocks`) and
`database NAME` and `[database.NAME]` (capability `sql_schemas`) are
experimental language features now; the ADR's *Implementation status*
says where they differ from this note.
The size measurements are in [db0-size.md](db0-size.md).

## 1. The engine interface

The crate `crates/data` (`fastc_data`) holds the Native Data IR
(`ir::Statement`, section 1a of the ADR) and the `Engine` trait that each
engine fills. It depends on no other compiler crate, so the checker, the
emitter and the tools depend on it, not on one another.

| Question | Method | SQLite | PostgreSQL (stub) |
| --- | --- | --- | --- |
| Name in `fastc.toml` | `name` | `sqlite` | `postgres` |
| Lexing a block | `quoting` | `"…"`, `` `…` ``, `[…]`; flat `/* */` | `"…"`, `E'…'`, `$tag$…$tag$`; nested `/* */` |
| Generated parameter | `parameter(n)` | `?n` | `$n` |
| Native parameters refused | `native_parameters` | `?`, `?NNN`, `:name`, `@name` | `$NNN` |
| Binding a type | `bind` | table in `sqlite.rs` | table in `postgres.rs` |
| Refused statements | `refused_statement` | transaction control, `ATTACH`, `DETACH`, `VACUUM INTO` | transaction control, `SET TRANSACTION`, `SET`/`RESET SESSION`, `COPY` |
| Transactions | `transaction(kind)` | write `BEGIN IMMEDIATE`; read `BEGIN DEFERRED` + `PRAGMA query_only` | `READ COMMITTED`; `REPEATABLE READ READ ONLY`; `SERIALIZABLE` |
| Savepoints | `savepoint(depth)` | `SAVEPOINT fastc_N` | `SAVEPOINT fastc_N` |
| Failures | `classify(code)` | `SQLITE_BUSY*` busy, `SQLITE_CONSTRAINT*` constraint | `40001`, `40P01` retryable; `25P02` aborted; `23…` constraint |
| Describing a statement | `describe` | prepared on the schema database (DB3, `project::Database::describe`) | `NotAvailable` until PG5 |

`NotAvailable` means every column is unknown, which is what the ADR
requires without a schema. Both engines' binding tables are complete for
every type the language layer will hand them, including ones the language
doesn't have yet (`decimal`, `uuid`, the time types). A type an engine
can't take is refused with a help line, never left unanswered: SQLite
refuses arrays (help: `json_each`, open question 1), decimals over 18
digits (ADR 0086 section 5) and the time and UUID types (decided with
their std modules). Both refuse `Secret[T]` with help naming `.reveal()`.

**Acceptance: "the PostgreSQL stub type-checks every DB1 test's engine
calls."** DB1's engine calls are `name`, `quoting`, `parameter`,
`native_parameters`, `bind` and `refused_statement`. The tests in
`crates/data/tests/engines.rs` call each of them, and every other method,
through `&dyn Engine` for both engines (13 tests). DB1 adds its own tests
through the same trait.

## 2. How databases are named: settled

Section 2 of the ADR stands, with these details fixed:

1. **Names** are letters, digits and `_`, starting with a letter, as
   Fastc identifiers are; `-` is refused (unlike other `fastc.toml`
   keys) because the name is also written in source (`sql ledger { }`).
2. **`fastc.toml`.** `[database.NAME]` tables. The manifest parser
   (`crates/cli/src/manifest.rs`) accepted only bare keys; DB3
   taught it dotted table names for `database.` alone. `[database]`
   without a name means one database named `main`. Having both
   `[database]` and `[database.main]` is an error.
3. **No manifest, or no `[database…]` table.** A standalone file, as in
   every program written today, has one implicit database named `main`
   of engine `sqlite` with no schema. Every column is unknown and
   nothing breaks. `sqlite.open(path)` keeps working and opens `main`.
4. **Choosing the database for a block, predicate or `table` record.**
   1. `sql NAME { … }` names it.
   2. Otherwise the module's `database NAME` declaration (at most one per
      module, top level, before any use).
   3. Otherwise the project's only database.
   4. Otherwise an error listing the databases, with help to add
      `database NAME`.
   A module of a dependency package never takes the application's
   default: a package declares its own databases' names in its manifest
   and the application maps them (not decided yet; until then a
   package's blocks need `sql NAME` or the module's `database NAME`, and
   DB3 refuses one that names neither).
5. **Handles.** `sqlite.open(database: "ledger", path:)` names its
   database; the name must be a literal naming a `[database.NAME]` of
   engine `sqlite`, checked when compiling. At run time the handle holds
   the database's number, and running a statement checked against
   another database fails with `WrongDatabase(statement:, handle:)` before
   it runs.
6. **The IR** records the database's name and engine on every
   `Statement`; statement numbers count per database.

## 3. The shape analysis: its cases

The cases DB3's tests are written from. "Unknown" means checked on every
row when decoding; the analysis never makes a column proven unless the
case says so. `t` is a `STRICT` table (SQLite) or any PostgreSQL table,
with `id INTEGER PRIMARY KEY`, `name TEXT NOT NULL` and `note TEXT`.

| # | Statement | Columns: type / not null |
| --- | --- | --- |
| 1 | `SELECT id, name FROM t` | proven / proven, both |
| 2 | `SELECT note FROM t` | proven / unknown |
| 3 | `SELECT t.name AS n FROM t` | proven / proven, column `n` |
| 4 | `SELECT name FROM t WHERE id = $id` | proven / proven; `$id` paired with `id` |
| 5 | `SELECT a.name FROM t a JOIN t b ON a.id = b.id` | proven / proven |
| 6 | `SELECT b.name FROM t a LEFT JOIN t b ON …` | proven / unknown (outer join) |
| 7 | `SELECT a.name FROM t a LEFT JOIN t b ON …` | proven / unknown (outer join anywhere) |
| 8 | `SELECT name FROM t UNION SELECT note FROM t` | unknown / unknown (compound) |
| 9 | `SELECT name FROM (SELECT name FROM t)` | unknown / unknown (`FROM` subquery) |
| 10 | `WITH x AS (…) SELECT name FROM x` | unknown / unknown (`WITH`) |
| 11 | `SELECT DISTINCT ON (id) name FROM t` (PostgreSQL) | proven / unknown |
| 12 | `SELECT count(*) FROM t` | `int` proven / proven |
| 13 | `SELECT CAST(note AS INTEGER) FROM t` | `int` proven / unknown (expression) |
| 14 | `SELECT length(name) FROM t` | `int` proven / unknown |
| 15 | `SELECT typeof(note) FROM t` (SQLite) | `str` proven / unknown |
| 16 | `SELECT coalesce(note, '') FROM t` | proven / unknown (expression) |
| 17 | `SELECT name || '!' FROM t` | unknown / unknown (other) |
| 18 | `SELECT (SELECT name FROM t LIMIT 1)` | unknown / unknown |
| 19 | `SELECT f(name, 'a,b'), id FROM t` | unknown / unknown; `id` still proven (commas inside parentheses and strings don't split) |
| 20 | `SELECT name FROM t WHERE name IN (SELECT …)` | proven / proven (a `WHERE` subquery doesn't change the select list) |
| 21 | `SELECT * FROM t` | each column of `t`, as in 1–2 |
| 22 | `SELECT name FROM t` on a non-`STRICT` SQLite table | unknown / proven |
| 23 | `INSERT INTO t (name) VALUES ($n)` | `$n` paired with `name` |
| 24 | `INSERT INTO t (name, note) VALUES ($a, upper($b))` | `$a` paired; `$b` unknown |
| 25 | `UPDATE t SET note = $x WHERE id = $id` | both paired |
| 26 | `INSERT … RETURNING id` | as a select of `id` |
| 27 | `select Name from T` | as 1: keywords and names case-insensitive, quoted names exact |
| 28 | `SELECT "select" FROM t` | a quoted keyword is a column |
| 29 | `SELECT name -- FROM x` + newline + `FROM t` | comments ignored |
| 30 | any statement without a schema | every column unknown |

Coverage the analysis must keep: a case that it can't classify may only
move a column from proven to unknown, never the other way; a test
asserts this by appending `|| ''` and wrapping in a subquery for every
case above.

## 4. Baselines

**Size:** within the bound, +0.708 MB installed and +0.389 MB download,
with the trimmed `-Os` configuration DB3 builds
([db0-size.md](db0-size.md)). Linking the same amalgamation into an
application adds 0.726 MB, so vendoring it (open question 4) costs about
as much as the compiler's copy; it stays a project choice, not the
default. The heap limit needs `SQLITE_CONFIG_MEMSTATUS` turned on.

**Throughput:** measured in the worker-scaling
investigation recorded in ADR 0048 and ADR 0045 (requests per second and
server CPU per request for the SQLite list endpoint at 1, 4 and 8
workers, with method). DB1 and DB7 report against those figures.
