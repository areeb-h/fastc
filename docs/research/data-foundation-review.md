# Review of two outside data-foundation proposals

Status: **review of design input, not a decision.** Accepted ADRs remain
authoritative: ADR 0083 (accepted in direction, DB0–DB5 implemented,
experimental) and its companions 0084–0089 (accepted in direction, nothing
implemented). This note changes no syntax and no compiler code. Line
references are to `main` at `81fe792`. The working tree also had
uncommitted DB6 work in `crates/data` when this was written (section 2.3);
that work is noted but isn't part of `81fe792`.

Since then (2026-12-15): DB6 is on `main`, and ADR 0083 *Revision 4*
implements C1, C2, C4, C9, C14–C16, C19 and C20, defers C3 to PG1, and
records C5–C7 for the owner. The owner accepted C5–C7 the same day: std.sql
holds `Sql`, `Value` and one neutral `SqlError`. PG1 then shipped as
std.postgres (ADR 0084, *PG1 as built*), so `fastc.toml` now takes
`engine = "postgres"`. C3 moves on to PG5, because PG1 checks PostgreSQL
statements without a schema, so no column levels are computed for them.
C10's PostgreSQL side waits for transactions (PG3). C18's nested
comments are still open. Line references below are historical.

The two proposals were pasted by the owner, written by an outside
assistant:

- **P1, "database-independent SQL":** SQLite, PostgreSQL, MySQL and SQL
  Server behind one language layer, with dialects, type mapping,
  transactions, verification, performance and priorities (sections 1–9).
- **P2, "native data foundation including document databases":** typed
  documents, `find`/`update`/`delete`/`aggregate` blocks, three schema
  levels, BSON, and a DF0–DF8 roadmap (sections 1–10 and an order).

Method: I read ADRs 0083–0089, `docs/native-data/db0.md`,
`docs/language-spec.md`, `docs/principles.md`, the checker
(`crates/check/src/{sql_block,predicate,transaction,builtins}.rs`),
`crates/data/src/*`, `crates/syntax/src/lexer.rs`, `crates/emit_c`,
`crates/cli/src/{project,database_cli}.rs`,
`crates/cli/src/explain_resources/sql.rs`, `std/sqlite.{fc,c}` and
`docs/capabilities-v1.json`. Nothing was built or run; no test result is
claimed.

## Summary

1. **P1's main claim, that SQLite is the first engine and not the
   foundation, is already decided.** ADR 0083 section 1 splits a
   language layer from engines, section 1a makes one Native Data IR, and
   "No lowest common denominator" is written down. DB0 built the seam:
   `crates/data/src/engine.rs:133` (`trait Engine`), a PostgreSQL stub
   (`crates/data/src/postgres.rs`) and an IR carrying the engine
   (`crates/data/src/ir.rs`). P1 is right that this "needs
   consolidation", for a reason it couldn't see: **the seam exists, but
   the checker, runtime and tools go around it.** Every `sql` block is
   scanned and lowered with a hard-coded `fastc_data::engine("sqlite")`.
   Statements are described by SQLite directly, not through
   `Engine::describe`. Column facts are SQLite storage classes. The
   language's builtins resolve to `std.sqlite` by module name. And
   `fastc.toml` refuses `engine = "postgres"`.
2. **ADR 0083's own Revision 3 ordered a PostgreSQL vertical slice (PG1)
   "after DB2", "to expose mistakes in that interface while they are
   cheap".** That didn't happen: DB3–DB5 landed first, and DB6 is in
   progress the same way. This is the strongest finding. **The next
   phase should be a small engine-seam slice, then PG1, before DB6 and
   DB7 add more SQLite-only paths** (section 4).
3. **P1's MySQL and SQL Server engines are compatible with ADR 0083 in
   principle, but no ADR covers them.** Three of their facts strain ADR
   0083 as written: SQL Server has no read-only transaction mode, MySQL
   commits DDL implicitly, and MySQL and SQL Server parameter
   descriptions are weaker. They are worth a paper check of the
   `Engine` trait now. A driver should wait until PostgreSQL has
   validated the seam.
4. **P2's document layer conflicts with accepted principles and is
   premature.** Its `find { where … }` blocks are a Fastc-embedded query
   language translated to another engine's query language. That is the
   "ORM or query builder" ADR 0083 rejects, and it breaks "the language
   never rewrites SQL" in spirit. Its "DF0 engine-independent IR" would
   be a second representation, which section 1a forbids ("none adds a
   second representation"). Several of its syntax forms don't parse in
   Fastc. Recommendation: reject the DSL as specified, and defer
   document databases to their own ADR after PostgreSQL.

## 1. Overlap map

Legend: **Covered** = an accepted ADR or an implemented phase says this;
**Agrees**, **Departs** or **Conflicts** = the proposal's position
against it.

### 1.1 Proposal 1 (SQL)

| P1 § | Topic | Where it's already decided | Verdict |
| --- | --- | --- | --- |
| 1 | Unified architecture: semantics independent of engine | 0083 §1: "Language (the checker) … Shared by every engine: Yes / Engine (one per database) … No: each engine declares its own"; §1a "The checker lowers every database operation to one HIR node, a statement". DB0: `docs/native-data/db0.md` §1, `crates/data/src/engine.rs` | **Agrees, covered.** The architecture is decided; the wiring is incomplete (section 2) |
| 2 | Same syntax across engines; `import postgres`, `mysql`, `mssql`; `sqlite.open`, `postgres.connect`; `banking.all[Account](sql {…})` | 0083 §2 "Handles are typed by engine"; §10 `db.all[Book](q)` (DB2, implemented); 0084 §1 `import postgres.{Db, PgError}`, §6 `postgres.connect(database:, url: Secret[str])` | **Agrees** for blocks and run methods. **Departs**: `mysql` and `mssql` packages appear in no ADR; `connect(config.ledger)` drops 0084's required `database:` name and `Secret` URL (section 3) |
| 3 | Several databases in `fastc.toml`; queries name their database; wrong handle refused | 0083 §2 `[database.NAME] engine = …`, `sql NAME { … }`, `database NAME`; `WrongDatabase` at run time (DB3, implemented: `std/sqlite.fc:253-256`) | **Agrees, covered.** `schema = "db/core.lock"` departs from 0084 §5's key `catalogue = "db/ledger.lock"`. Engine values other than `sqlite` are refused today (`crates/cli/src/project.rs:150-152`) |
| 4 | Native dialects, no lowest common denominator; `$x` lowered per engine; `RETURNING` and `OUTPUT inserted.id` both validated | 0083 §1 "No lowest common denominator. A block may use anything its engine accepts"; "replacing `$…` with the engine's parameters: `?1` for SQLite, `$1` for PostgreSQL"; `Engine::parameter` (`engine.rs`, `sqlite.rs:35`, `postgres.rs:37`) | **Agrees, covered** for SQLite and PostgreSQL. SQL Server's `OUTPUT` passes through like any engine syntax; "validated" means that engine's description step, which for SQL Server has no ADR |
| 5 | Universal type mapping incl. `decimal[18, 2]`, `uuid`, `datetime`; no implicit decimal→float | 0083 §6 "Each engine has its own type table"; 0084 §4 (PostgreSQL table); 0086 §1 `decimal[P, S]`, §2 "A `float` value is never converted to a `decimal`, or back, implicitly", §5 SQLite mapping; `crates/data/src/types.rs` already lists `Decimal`, `Uuid`, `Date`, `Timestamp`, `DateTime`, `Interval` | **Agrees** on per-engine tables and no silent conversion. **Departs**: one `datetime` where 0084 §4 keeps `timestamp` (instant) and `datetime` (no zone) apart; i32/i64 spelling (section 3). MySQL and SQL Server columns: no ADR |
| 6 | One transaction syntax, engine-specific mechanism; isolation not pretended equal; no cross-connection atomicity | 0083 §8 forms table (SQLite vs PostgreSQL), DB5 implemented (`transaction [read\|serializable] HANDLE as NAME { }`); 0084 §7; 0085 retry | **Agrees, covered.** Example uses `tx.exec(sql {…})?`; `exec` is the several-statement setup form, so a block statement is `tx.run(…)`. SQL Server's lack of read-only transactions conflicts with 0083 §8's "Read-only … enforced by the engine" (section 3.2) |
| 7 | Per-engine verification, e.g. `error[SQL_TYPE_MISMATCH] … Specify an explicit rounding policy` | 0083 §7 (three levels, description plus shape analysis), §13 stable codes `sql.incompatible`, `sql.bound_type`, `sql.engine_feature`; 0084 §5 (offline catalogue); 0086 §3 `.round(scale:, mode:)` with no default mode | **Agrees** in substance. **Departs** in form: Fastc's codes are dotted lower case (`sql.incompatible`) and `--json-v1` diagnostics, not `error[SQL_TYPE_MISMATCH]`. "Incompatible migrations": 0088 |
| 8 | Performance: compile-time analysis, binary codecs, statement caching, typed decoding, streaming, columnar, pooling, managed concurrency, selective driver linking | 0083 §11 (statement slots, DB7), §10 `rows`, DB2 (no `Value` per row, measured); 0084 §1 "linked only when imported", §3 binary format, §6 pools; 0087 (suspension without `async`); 0089 `columns` | **Agrees, covered**, with the 0083/0084 rule "No claims without measurements". "Static driver specialization" has no ADR; 0084 §2 PG6 makes a native driver conditional on beating libpq |
| 9 | Priorities: DB0–DB5 done; DB6–DB7; DB-Core "needs consolidation"; DB-Types; PG; MY and MS later; DB-Verify; DB-Compute; SQL Server first-class beside PostgreSQL | 0083 slices table (DB6 `table` and key operations, DB7 slots); Revision 3 (PG1 after DB2); 0084 PG0–PG8; 0086 DE slices; 0089 | **Agrees** on order up to PG. **Departs**: 0083's Context says "PostgreSQL is the long-term production database"; promoting SQL Server "alongside" it is a new owner decision, not a correction. "DB-Verify cross-engine conformance" departs from 0083 §1 ("Portability between engines is not a goal"); 0084 §2's conformance suite compares *drivers of one engine*, not engines |

### 1.2 Proposal 2 (documents)

| P2 § | Topic | Where it's already decided | Verdict |
| --- | --- | --- | --- |
| 1 | Shared infrastructure for relational and document families | 0083 §1a: one IR, "ADRs 0084–0089 add fields here; none adds a second representation". The IR is SQL-shaped (`ir.rs`: `text`, numbered `parameters`, `result` columns) | **Conflicts** unless the IR is redesigned: a document IR is either a second representation or a generalisation of an SQL statement record that has only one user |
| 2 | Typed documents: `type Customer(id: ObjectId, …) collection customers` | 0083 §10 `type Book(…) table books` (DB6, not in `81fe792`); 0056 typed conversions | **Agrees** with the pattern of a clause after a record. `ObjectId` doesn't exist (section 3) |
| 3 | `db.find[Customer] { active == true … }`, `where`, `select`, `order`, `limit` | 0083 Context: "SQL stays SQL, Fastc stays Fastc … This is not an ORM"; Rejected alternatives: "An ORM or query builder", "A `query` declaration" | **Conflicts.** It is a query language of Fastc's own, compiled to MQL. It also doesn't parse (section 3) |
| 4 | `db.insert(…)`, `db.update[T] { where … set … }`, atomic conditional updates, `db.delete[T] { where … }`; unfiltered writes need explicit intent | 0083 §10 key operations: `update` "sets only the fields named, and needs at least one"; §8's transfer shows the atomic conditional update as one SQL `UPDATE … WHERE balance >= $t.amount` | **Partly agrees.** Key operations by key are covered (DB6). The `where/set` DSL conflicts as in §3. "Unfiltered writes need intent" is a good idea for SQL too, as an advisory finding (section 4) |
| 5 | Strict, extensible and dynamic schemas; a `document` field; `get[str]("country") ?? "Unknown"`; missing vs null | 0083 §6: "An extra column with no field is refused", "A missing column is refused even when the field has a default"; principle 5 "No unchecked dynamic escape hatch" | **Conflicts** for "extensible records (known fields + extra data)", which reverses §6's exact-shape rule; it would need its own rule, at least an explicit `extra` field. `T?` can't tell missing from null; that needs a new type. `??` isn't Fastc |
| 6 | `db.aggregate[Order] { … group … { revenue = sum(amount) } … }` | None. 0089 and 0064 cover columnar analytics on the client | **No ADR.** A second DSL (grouping and aggregation) on top of §3's; defer |
| 7 | Relational and document databases side by side in `fastc.toml` | 0083 §2 named databases | **Agrees** in mechanism (one more `engine` value). Nothing to add until a document engine exists |
| 8 | Shared capabilities table | Mostly 0083–0089 | Informational; "transactions engine-dependent" agrees with 0083 §8 |
| 9 | BSON decoded straight into typed records by a specialized decoder; gains need benchmarks | 0083 §1a "The emitter writes direct calls per statement … decode into the target's fields"; DB2's `from_row`; 0084 PG6 | **Agrees** with the principle and with "needs benchmarks" |
| 10 | Key-value, graph, time series, analytical, vector, embedded storage later | Roadmap: "cache against Redis/Valkey" (benchmark comparisons only); 0064 and 0089 (columnar and vector) | **Defer.** Keeping boundaries open is free. Committing an IR to them now isn't (principle 3: "Features earn their syntax through use cases") |
| Order | DF0 IR, DF1 types/codecs/contracts, DF2 relational, DF3–DF6 documents, DF7 KV, DF8 analytical | DF1 ≈ 0086 + SL6 + 0088; DF2 ≈ 0083 (done to DB5) + 0084; DF8 ≈ 0089 | DF0 **conflicts** (above); DF1/DF2 are **covered**; DF3–DF7 are **new scope with no ADR** |

## 2. SQLite coupling audit

### 2.1 Does an engine-neutral seam exist?

**Yes, on paper and in `crates/data`; mostly unused by the paths that
matter.**

- **Engine descriptor:** `trait Engine` (`crates/data/src/engine.rs:133-157`)
  answers quoting, parameter spelling, native parameter forms, binding
  table, refused statements, transaction and savepoint statements,
  failure classification and description. It is implemented for SQLite
  (`sqlite.rs`) and stubbed for PostgreSQL (`postgres.rs`). The
  selector is `fastc_data::engine(name)` (`lib.rs:32-38`).
- **Dialect enum:** `EngineKind { Sqlite, Postgres }` (`engine.rs`); the
  IR's `Statement.engine` records it (`ir.rs`).
- **Neutral facts:** `DataType` (`types.rs`) and `ColumnDescription.enforced`
  ("`STRICT` in SQLite; every column in PostgreSQL") are neutral by
  design.
- **Per-engine runtime ABI:** **none.** The compiler's builtins name
  `std.sqlite` functions by module (section 2.2, item C5). There is no
  descriptor saying "for engine E, a block lowers to these runtime
  calls".
- **Exercised:** the PostgreSQL stub is called only by
  `crates/data/tests/engines.rs` (the DB0 acceptance, `db0.md` §1). No
  checker path can reach it, because the manifest refuses `postgres`
  (`crates/cli/src/project.rs:151`).

So the answer to P1's "establish the architecture now" is: the
architecture is established. What's needed is to **route the checker,
the schema step, the runtime lowering and the tools through it**, and
to prove that with a second engine before more phases are built.

### 2.2 Coupling points

Effort: **S** = hours, local; **M** = a few days, touches the IR or
tests; **L** = a design decision or public API. Timing: **Now** = before
DB6, DB7 or PG1 add more uses; **PG1** = do it as part of the
PostgreSQL slice; **Later** = harmless until a third engine.

| # | Where | What assumes SQLite | Effort | When |
| --- | --- | --- | --- | --- |
| C1 | `crates/check/src/sql_block.rs:89`, `:204`, `:219`; `crates/check/src/predicate.rs:59`, `:222` | `fastc_data::engine("sqlite")` is hard-coded for scanning, parameter spelling (`engine.parameter(n)`, `predicate.rs:231,236`) and the bind table, although the block's `Database` (and its `engine`) is resolved a few lines earlier (`sql_block.rs:55-88`). A PostgreSQL block would get `?N` and SQLite's refusals | S. Use `db.engine`. Predicates resolve their database first (`predicate.rs:48` already does) | **Now** |
| C2 | `crates/data/src/project.rs:72-80`, `:84-86`; `engine.rs:156`; `sqlite.rs:122-126` | `Database::describe` ignores `self.engine` and always prepares on `SchemaDb` (SQLite). `Engine::describe(&self, text)` has no schema argument, so both engines answer `NotAvailable` and the real path skips the trait. `Database::column` returns a SQLite tuple `(declared, not_null, strict)` | M. Give each engine a schema object (`trait Schema { describe, table, column }`) built from its migrations or catalogue. `Database` holds `Option<Box<dyn Schema>>` | **Now**: DB6's `table` checks add a third direct call (2.3) |
| C3 | `crates/data/src/levels.rs:11-29` (`Class`), `:32` (`strict_class`), `:44` (`cast_class`, "by SQLite's affinity rules"), `:71` (`columns` takes `&Database`), `:157` (`fits`), `:187` (`bound_incompatible`, "where SQLite's STRICT table would refuse") | The three levels are computed from **SQLite storage classes**. `ColumnFacts.class: Result<Class, String>` is the only proven-type fact the checker gets. PostgreSQL's proven type is a catalogue type (`int4`, `numeric(20,4)`), which `Class` can't hold | M. Have the engine answer "proven Fastc `DataType` set and range" per column. Keep `Class` inside the SQLite engine | **Now/PG1**: the IR contract (0088) and decimal (0086) will build on whatever this becomes |
| C4 | `crates/data/src/shape.rs:592` (`sqlite_features`), `:636-640` (`BASE_MINIMUM`, `MIGRATIONS_MINIMUM`), `:643-660`; `project.rs:40-46`, `:170-205` (`build` calls `sqlite_features`; `:201` `modern = minimum >= 3_037_000`); `ir.rs:124-137` (`DatabaseFacts.minimum: i32`, "as SQLite numbers it"); `sql_block.rs:297-304`, `:544-572`; `crates/cli/src/project.rs:143`, `:154-161` (`sqlite_minimum`) | Feature-version gating, the minimum-version fact and its integer encoding are SQLite's; `build` runs them for any engine | S–M. `Engine::features(&[Token]) -> Vec<(String, Version)>` and an opaque per-engine version. The TOML key may stay `sqlite_minimum` (it is engine-named, as 0083 §2 gives PostgreSQL `version = "19"`) | **Now** (cheap; avoids a second encoding later) |
| C5 | `crates/check/src/builtins.rs:176-207` | Every language-level database construct resolves to a `std.sqlite` function **by module name**: `sql_block`, `param_*`, `refused*`, `from_row`, `row_*`, `one`/`maybe`/`all`/`rows`/`run`, `open`, `tx_begin`/`tx_handle`/`tx_commit`, `rows_next`. `sql_block.rs:46-52` and `transaction.rs:50-52` say "needs std.sqlite" | **L.** Needs a decision (section 4.3): where `Sql` lives, and how a handle's type selects its engine's runtime functions. Options: (a) a neutral `std.sql` holding `Sql` plus a per-engine `Known` table keyed by the handle type's module; (b) an engine-runtime interface the checker resolves per handle | **Now** (decide), implement with PG1. Every DB6 key operation and DB7 slot will add entries |
| C6 | `std/sqlite.fc:92` (`Sql … sealed opaque literal`), `:114` (`Value`), `:128-135` (`param_*` building `Value`) | The `Sql` type that `sql { }` builds, and its parameter representation `[Value]`, belong to std.sqlite. `Value` is SQLite's five storage classes (`Null \| Int \| Float \| Text \| Blob`). A `postgres.Db` couldn't take the same `Sql`, and `decimal`/`uuid` have no `Value` case | L (part of C5). 0083 §5 describes `Sql`'s contents but not its module. 0083 §1a says the runtime should see "statement numbers and slot values, nothing generic", so `[Value]` is itself a DB1 interim | **Now** (decide) |
| C7 | `std/sqlite.fc:116-125` (`SqlError`), `:152-176` (`error`/`failure` map SQLite primary codes), `:622` (`retryable`) | One error type with SQLite's kinds (`Busy`, `CantOpen`, `ReadOnly`, `NotText`). `Engine::classify` (`sqlite.rs:114-120`) exists but the runtime doesn't use it: the mapping is written again in Fastc. ADRs disagree with each other: 0083 §8 writes `fails TransferError \| SqlError` and lists `SerializationFailure`, `Deadlock`, `CommitUnknown` "in both engines"; 0084 §1 imports `postgres.{Db, PgError}` | L. Decide: one neutral `SqlError` (engine kinds plus `Other(engine_code)`) or one per engine. This is public API in user signatures | **Now** (decide before Preview); implement with PG1 |
| C8 | `crates/check/src/transaction.rs:55-60` (the handle must be exactly std.sqlite's `Db`), `:65-69` (kind passed as 0/1/2) | A transaction block accepts one handle type | S once C5 is decided: accept any engine handle type with a `tx_begin` | PG1 |
| C9 | `std/sqlite.c:417-427` (`BEGIN DEFERRED`/`BEGIN IMMEDIATE`/`SAVEPOINT fastc_%d`), `:394-400` (rollback) | The transaction statements are written again in C. The comment at `std/sqlite.c:324-325` says "The statements are the engine's (crates/data/src/sqlite.rs …)", but nothing ties them: `Engine::transaction`/`savepoint` are called only by `crates/data/tests/engines.rs:111` | S. Generate them into the program from `Engine::transaction`, or add a test that the two agree | **Now** (a drift trap) |
| C10 | `std/sqlite.c:308-341` (authorizer refusing hand-written `BEGIN`…`RELEASE` in a block), `PRAGMA query_only` for `read` | Run-time guards that only SQLite has. The design is right (engine-enforced), but it is runtime, not checker | — (properly engine-specific) | PG1 must state PostgreSQL's equivalent: server `READ ONLY`, and `PQtransactionStatus` to detect a hand-written `COMMIT` |
| C11 | `crates/data/src/project.rs:216-240` (`fingerprint_sql`: `pragma_table_list`, `pragma_table_xinfo`, `pragma_index_list`, `pragma_foreign_key_list`); `std/sqlite.fc:715` (`sqlite_master`), `:762` (`BEGIN EXCLUSIVE`), `:797-804` | Schema introspection for drift, and migration locking | M. Already listed per engine by 0083 §12 ("PostgreSQL's catalogue", "an advisory lock"); move `fingerprint_sql` behind the engine | PG1/PG5 (no new design) |
| C12 | `crates/emit_c/src/extern_call.rs:190-213`; `std/sqlite.c:275-280` (`struct fastc_database { name; int minimum, exclusive, migrations; … fingerprint, fingerprint_sql }`) | The per-program database table is emitted only when std.sqlite's shim is present (`fastc_database_index`), with a SQLite integer `minimum` | S–M. Neutral already apart from `minimum`; key it on "any engine runtime linked" | PG1 |
| C13 | `crates/cli/src/database_cli.rs:102-130` (generates a std.sqlite program; `:111` `sqlite_master`); capabilities `"db"` scope "through std.sqlite" (`docs/capabilities-v1.json:169`) | `fastc db status`/`migrate` is a SQLite program | M per engine (by design: "one implementation of migrating, on the library the application links", 0083 DB3) | PG1/PG5 |
| C14 | `crates/cli/src/explain_resources/sql.rs:67-69`, `:114`, `:121-126` | Text and `fastc.explain.sql.v1` JSON say "SQLite x.y.z or newer". The JSON has **no `engine` field** on databases or statements, and omits the IR's `effect` and `transaction` | S. Add `engine` (additive within v1) and the missing IR fields | **Now** (agents read this schema) |
| C15 | `crates/check/src/sql_block.rs:273-274` | "SQLite refuses this statement", and help naming the compiler's SQLite version | S. `db.engine.title()` | Now (with C1) |
| C16 | `crates/check/src/sql_block.rs:312`, `:328` | `effect` is `Read` when the shape's first word is `SELECT`, ignoring `Description.read_only` (from `sqlite3_stmt_readonly`), which the engine already gives. A `SELECT` calling a writing function (PostgreSQL) would be called `Read`. ADR 0085 relies on this field | S. Use `desc.read_only`, and fall back to the shape only without a description | **Now** (before 0085 builds on it) |
| C17 | `crates/check/src/sql_block.rs:505-511` (`is_column`), `:488-489` | Row field types are the SQLite column set (`int`, fixed ints, `float`, `bool`, `str`, `[byte]`) | S. Ask `engine.decodes(DataType)` | PG2 (when decimal and time types exist) |
| C18 | `crates/syntax/src/lexer.rs:208-346` | One SQL-mode lexer for all engines (needed: the database isn't known when lexing). It handles `'…'`, `"…"`, backticks, `E'…'`, `$tag$`. Gaps: `/* */` doesn't nest (`:268-277`), though PostgreSQL's does (`postgres.rs` `nested_block_comments: true`); `[…]` identifiers (SQLite, SQL Server) aren't skipped; MySQL's default backslash escapes in `'…'` and `#` comments would be mis-lexed | M for MySQL/SQL Server. For PostgreSQL only nesting matters: a `}` inside a nested comment | Nesting: PG1. Others: Later |
| C19 | `crates/data/src/sqlite.rs:84-85` | Stale help: refusing `BEGIN` points to std.sqlite's `transaction(db, d => …)`, not the DB5 block. PostgreSQL's stub (`postgres.rs`) already says "write `transaction db as tx { … }`" | S | Now (documentation integrity) |
| C20 | `crates/data/src/types.rs` `DataType::name` | `Int { bits: 8, signed: false }` (Fastc's `byte`) prints `u8`, and `Float { bits: 32 }` prints `f32`. Neither is a Fastc type name: `u8` and `f32` are refused with help (`crates/check/src/lib.rs:656-658`) | S | Now (diagnostics and `explain sql` show it) |

Things that are **properly** engine-specific and need no change: the
closed-off compile-time SQLite (`crates/data/src/sqlite_schema.rs`,
`memdb`, `fastc_none`, authorizer, limits). It is the SQLite engine's
description step. 0083's *Compiler size* already says "PostgreSQL adds
nothing to the compiler", because its checks run from a catalogue file.

### 2.3 Work in progress observed (uncommitted, not in `81fe792`)

The working tree had uncommitted DB6 changes when this was written.
`crates/data/src/engine.rs` gains a neutral `TableDescription`/`TableColumn`
(key, default, generated, `assigned` for SQLite's rowid and PostgreSQL's
identity columns), which is good. `crates/data/src/project.rs` gains
`Database::table`, which again goes straight to SQLite's `SchemaDb`
rather than through the engine. This is C2's pattern repeating, and it
shows why the seam fix should come first or alongside: each new phase
adds one more direct call.

### 2.4 Verdict on the audit

- Neutral already: the language syntax (`sql`, `$`, `@{}`, `predicate`,
  `transaction`, `database`), the IR's shape, `DataType`, named
  databases, `WrongDatabase`, the scan's use of `Engine` (`scan.rs:26`,
  `:35`, `:45-46`, `:179`), and the capability names (`sql_blocks`,
  `sql_schemas`, `sql_predicates`, `sql_transactions`).
- Cheap and should be done now: C1, C4, C9, C14, C15, C16, C19, C20.
- Needs a decision now, implemented with PG1: C5, C6 and C7, which are
  the per-engine runtime ABI, the home of `Sql`, and the error type.
  These are the only items that touch user-visible API (`import
  std.sqlite.{Sql, SqlError}`). They will get more expensive with every
  recipe and Preview promotion.
- Should be done before or with DB6: C2 and C3, which are the schema
  object and the column facts.

## 3. Claims to correct

### 3.1 Fastc syntax and types (checked against the compiler and spec)

| Proposal text | Fact in Fastc today | Evidence |
| --- | --- | --- |
| `i32`, `i64` (P1 §5) | `i32` exists. **`i64` is not a type**: "`int` is the 64-bit integer". The unsigned byte is `byte`, not `u8`. `f32` doesn't exist ("use `float`") | `crates/check/src/hir.rs:108-119` (`Fixed`: I8, I16, I32, Byte, U16, U32, U64); `crates/check/src/lib.rs:655-658`; spec line 9 |
| `decimal[18, 2]` (P1 §2, §5) | **Correct spelling; not implemented when this was written (DE1 is since 2026-12-25).** ADR 0086 §1 defines `decimal[P, S]` (accepted direction, "Nothing is implemented"). On SQLite, 0086 §5 maps P ≤ 18 to an `INTEGER` of 10^S units (`sqlite.rs:52-57` already says so) | ADR 0086 |
| `uuid`, `datetime` (P1 §5) | Neither exists (at this review; std.uuid has since landed, ADR 0100 U1 and U2, with its database columns in U4). 0084 §4 plans `uuid` (std.uuid), and keeps `timestamp` (instant, `timestamptz`) apart from `datetime` (no zone), from SL6. P1's single `datetime` loses that distinction | ADR 0084 §4; `types.rs` |
| `ObjectId` (P2 §2) | No such type, and no ADR. It would be a std or package type, not a builtin | — |
| `import postgres`, `import mysql`, `import mssql` (P1 §2) | Module imports exist (`import std.memory` then `memory.alloc`, in examples). **No `postgres` package exists.** 0084 §1 plans `import postgres.{Db, PgError}` as an official package. `mysql` and `mssql` appear in no ADR or roadmap | ADR 0084 §1; `docs/standard-library-roadmap.md` SL11 names SQLite/PostgreSQL only |
| `sqlite.open("local.db")?` beside other databases (P1 §2) | `open(path, database: "")`. **With several databases the name must be given as text**, or it is refused ("this `open` doesn't say which database it opens") | `std/sqlite.fc:186`; `crates/check/src/sql_block.rs:435-460` |
| `postgres.connect(config.ledger)?` | 0084 §6: `postgres.connect(database: "ledger", url: Secret[str])`; `sslmode=verify-full` required | ADR 0084 §6 |
| `transaction serializable banking as tx { tx.exec(sql{…})? }` | The form is right (DB5). `run` is the statement method; `exec` is the setup-script form | ADR 0083 §8, §3 |
| `error[SQL_TYPE_MISMATCH]` | Codes are `sql.incompatible`, `sql.bound_type`, etc., reported through `--json-v1` | ADR 0083 §13 |
| `db.find[Customer] { … }` (P2 §3–6) | **Doesn't parse as intended.** Explicit type arguments are read only "when the `[` touches the name and the matching `]` is followed by `(`, otherwise as indexing" (DB2). A `{` after an expression is a block only in ADR 0082's head-level positions | ADR 0083 DB2 status; ADR 0058 |
| `"premium" in tags` | `in` is a keyword for `for` only, not an operator. Membership is `tags.contains("premium")` | `crates/syntax/src/lexer.rs:84`; capability `array_contains` |
| `?? "Unknown"` | **Refused by the lexer**: "`??` is not an operator in fastc … use `catch`: `x catch fallback`" | `crates/syntax/src/lexer.rs:861` |
| `type … collection customers` | No `collection` clause. The analogous `table NAME` clause is DB6, unreleased | ADR 0083 §10 |
| `metadata: document` / dynamic documents | No dynamic document type; std.json exports no `Value` type today. Principle 5: "No unchecked dynamic escape hatch" | `std/json.fc`; `docs/principles.md` |
| `stock -= quantity` inside a block | `-=` exists as a statement. Inside P2's block it would be new syntax with a different meaning (a server-side update) | `crates/syntax/src/parser/stmt.rs:137` |

### 3.2 Engine facts

Confident:

- **SQL Server has no read-only transaction mode** (T-SQL's `SET
  TRANSACTION` sets only an isolation level; `ApplicationIntent=ReadOnly`
  routes connections and doesn't enforce). 0083 §8's "Read-only means …
  enforced by the engine" would need, on SQL Server, a separate
  read-only login or user, or a checker-only guarantee. Any SQL Server
  ADR must amend §8, not just fill a table.
- **MySQL commits DDL implicitly**, including inside a transaction. 0083
  §12 records `fastc_migrations` "in the same transaction" as the
  migration. On MySQL a failed migration can leave half its DDL and no
  history row. P1's §6 and §7 don't mention it. SQLite, PostgreSQL and,
  for most DDL, SQL Server run DDL inside transactions.
- **Savepoints:** P1's "all" is right in substance. SQL Server spells them
  `SAVE TRANSACTION n` / `ROLLBACK TRANSACTION n` and has no `RELEASE`.
  The `Engine::savepoint` shape (`TransactionStatements` with an empty
  `commit`) can express this.
- **After a failed statement**, PostgreSQL aborts the transaction.
  SQL Server and MySQL usually don't (depending on `XACT_ABORT` and error
  class). Fastc imposes PostgreSQL's rule on every engine at run time
  (0083 §8, DB5 "Only engine errors abort a block"), so this is already
  engine-independent by design. P1 doesn't mention it.
- **Parameter syntax:** PostgreSQL `$1` and MySQL `?` are right. For SQL
  Server, `@p1` is the TDS RPC/`sp_executesql` form; ODBC drivers take
  `?`. The `@name` form is already refused in blocks as a native form
  (`engine.rs` `NativeParameter::At`), so lowering `$x` to `@p1` doesn't
  clash. `@{` is Fastc's splice and isn't valid T-SQL.
- **Retryable errors:** SQL Server's deadlock victim is error 1205.
  MySQL's deadlock is 1213 (SQLSTATE 40001), and its lock-wait timeout
  is also numbered 1205, a different meaning. `Engine::classify` takes
  "code as text", so it can carry both, but per-engine tables are needed.
- **Types:** MySQL has no native UUID type (`BINARY(16)` by convention is
  right; MariaDB is different). SQL Server's `uniqueidentifier` stores
  its first three groups byte-swapped, so a `uuid` codec must account
  for that. MySQL `DECIMAL` allows precision up to 65, SQL Server up to
  38, so both fit 0086's P ≤ 76. MySQL `TIMESTAMP` converts to UTC and
  has a 2038 range limit; `DATETIME` doesn't convert. That matches 0084's
  `timestamp`/`datetime` split, which P1 collapses.
- **MongoDB multi-document transactions** need a replica set or sharded
  cluster. P2 §8's "engine-dependent" understates that it is
  deployment-dependent.

Less certain (verify before an ADR relies on them):

- MySQL's `COM_STMT_PREPARE` reports result-column metadata, but
  parameter types are generally not inferred usefully. If so, "bound
  values compared with the column they meet" (0083 §7) would come only
  from the shape analysis on MySQL.
- SQL Server's `sp_describe_first_result_set` and
  `sp_describe_undeclared_parameters` can serve 0084-style offline
  catalogues. How completely they report nullability for expressions
  needs checking.
- For a "proven driver" for SQL Server, the realistic choices are
  FreeTDS (LGPL) or Microsoft's ODBC Driver plus unixODBC (proprietary
  redistributable). Both affect 0084 §1's "linked only when imported",
  static linking and licensing more than libpq does.

## 4. Recommendation

### 4.1 Adopt, reject, defer

Adopt:

- **P1 §9's point that the engine-independent core must be consolidated
  now**, read as "wire the existing seam", not "design a new one"
  (section 2: C1–C9, C14–C16, C19–C20).
- **Paper-check the `Engine` trait against MySQL and SQL Server** (P1
  §4–§6), as DB0 did with the PostgreSQL stub, but in a table rather
  than code. The cases PostgreSQL doesn't stress: no read-only
  transaction (SQL Server), implicit DDL commit (MySQL), `OUTPUT`
  instead of `RETURNING`, `SAVE TRANSACTION` without release, weak
  parameter description, bracket identifiers, backslash escapes. Each is
  either expressible by the trait, or recorded as needing an amendment.
- **P1 §5's "conversions checked for precision loss, overflow,
  nullability, encoding"**: already the guiding rule of 0083 ("never
  converts silently"). Add "encoding", meaning UTF-16 `NVARCHAR` to
  `str`, to the engine checklist.
- **P2 §4's "unfiltered update/delete need explicit intent"**, for SQL:
  an `explain sql --advice` finding for `UPDATE`/`DELETE` without
  `WHERE` (0083 §13's advisory list), never an error.
- **P2 §9's "specialized decoder, gains need benchmarks"**: already
  0083's rule.

Reject (as specified):

- **P2's query DSL** (`find`/`update`/`delete`/`aggregate` blocks with
  `where`/`select`/`order`/`group`). It conflicts with 0083's "SQL stays
  SQL … not an ORM" and its rejected "query builder". It is a second
  query language for the compiler to own, and it doesn't parse in Fastc.
  If document databases come, the principle-consistent shape is the
  `sql { }` analogue: the engine's own query language with `$` binding
  and typed decoding. For MongoDB that collides with MQL's own `$`
  operators (`$match`, `$gt`), which a future ADR would have to solve
  first.
- **P2's DF0 "engine-independent data semantic IR"** as a new layer. The
  IR exists (0083 §1a) and is deliberately one representation.
  Generalising it for a family with no implementation is speculative.
- **P2 §5's extensible records**, which reverse 0083 §6's exact-shape
  rule without a stated reason. A decision to allow an explicit
  "remaining fields" field would need its own rule.
- **"DB-Verify cross-engine conformance"** as a goal, because 0083 §1
  says "Portability between engines is not a goal". Per-engine driver
  conformance (0084 §2) stays.

Defer:

- **MySQL and SQL Server engines** until PG3: an ADR each when the owner
  asks, using PostgreSQL's driver-first pattern (0084 §2).
  Prioritising SQL Server "alongside PostgreSQL" is a change to the
  owner's stated direction (0083 Context), so it is the owner's call,
  not a review finding. If chosen, it should still come after PG1 has
  validated the seam.
- **Document, key-value, graph, time-series and vector stores** (P2
  §6–§10, DF3–DF7) until PostgreSQL ships and a real program needs them
  (principle 21: "The existing typed HTTP/JSON/SQLite service remains
  the next practical exit milestone"). Analytical and columnar work
  stays with 0089 and 0064.

### 4.2 Revised phase order

DB0–DB5 are done. Reconciling ADR 0083's DB6/DB7, 0083 Revision 3's PG1,
P1's "DB-Core" and P2's "DF0":

| Step | What | Why here | Acceptance (sketch) |
| --- | --- | --- | --- |
| **DB-E** (engine seam; P1's "DB-Core", P2's DF0 reduced to what exists) | C1, C4, C9, C14–C16, C19–C20 now; C2/C3 schema object and engine column facts; decisions on C5–C7 (home of `Sql`, per-engine runtime functions, error type) written into an amendment of 0083 | Every later phase adds direct SQLite calls otherwise (2.3) | No `engine("sqlite")` in `crates/check`; the PostgreSQL stub reaches the checker in a test build (manifest flag or test-only engine) and produces `$N` text and PostgreSQL refusals; `explain sql --json` has `engine`; runtime transaction statements tested equal to `Engine::transaction` |
| **PG1** (0084, as 0083 Revision 3 ordered) | libpq over `extern`, text format, `connect`, `exec`/`one`/`maybe`/`all`/`run`, every column unknown (no catalogue yet) | The cheapest real test of the seam; 0083 says so | 0084's PG1 acceptance; the same goldens' shape checks run on both engines where SQL is common |
| **DB6** | `table`, key operations | Built on the schema object, so `table` checks work for both engines (`TableDescription` is already neutral) | 0083 DB6 acceptance, plus the PostgreSQL stub's key-operation SQL (`RETURNING`) |
| **DB7** | Statement slots and budgets | After PG1, so slots are designed for both `SQLITE_PREPARE_PERSISTENT` and named statements (0083 §11) | 0083: faster than the text cache or withdrawn |
| **DB-Types** | 0086 decimal (DE1–DE2), SL6 `uuid`/`date`/`timestamp`/`datetime`/`interval` | Prerequisite of PG2 (0084 §4) | 0086 acceptance |
| PG2–PG5 | Binary codecs, pools and transactions, slots and pipelining, catalogue | As 0084 | As 0084 |
| 0085, 0088, 0087, 0089 | Effects and retry, contracts, suspension, columns | As their ADRs; 0085 needs C16 | As each ADR |
| Later (owner decides) | SQL Server and MySQL engine ADRs; then any document-store ADR | After PG3, and after the paper check in DB-E | Their own ADRs |

### 4.3 New ADR or amendment?

An **amendment to ADR 0083 (Revision 4, "the engine seam")** is enough
and fits better than a new ADR. 0083 already owns the decision (§1,
§1a). What is missing is three concrete rules it left open, and a
correction of the phase order it set but didn't follow. A separate ADR
is warranted only when a third engine (SQL Server or MySQL) or a
document store is actually chosen.

Sketch of the amendment's decision: *The language layer reaches an
engine only through `fastc_data::Engine` and a per-database schema
object that the engine builds (from migrations for SQLite, from the
catalogue for PostgreSQL). The checker never names an engine. Column
facts given to the three levels are Fastc `DataType`s with proven
ranges, not engine storage classes. `Sql` moves to an engine-neutral
std module (for example `std.sql`), carrying a statement number, a
database index and owned bound values, and each engine's package
provides the run, decode and transaction builtins. The checker selects
them by the handle's type, so `sql { }`, `transaction` and the run
methods have one meaning and a per-engine runtime ABI. `SqlError`
becomes one neutral type, with the kinds of 0083 §8 plus
`Engine(code, message)`, unless the owner prefers per-engine errors, in
which case 0083 §8's examples change. `fastc.explain.sql.v1` gains
`engine`, `effect` and `transaction`. Slice order becomes DB-E, PG1,
DB6, DB7, with PG1's acceptance as the proof that no SQLite assumption
remains in the language layer.* The amendment should also record the
trait paper check against SQL Server (no read-only transactions) and
MySQL (implicit DDL commit). On those two points 0083 §8 and §12 would
need per-engine exceptions.

### 4.4 Documentation integrity items found

These were found during the review, not fixed here; each is for the
batch that changes them:

- ADR 0083 §6's type table says "`int`, `i8`–`i64`, `u8`–`u32`".
  Fastc's names are `int`, `i8`, `i16`, `i32`, `byte`, `u16`, `u32`,
  `u64`. ADR 0084 §4 likewise uses `i64` and `f32`, though it notes
  `f32` is "not yet in Fastc".
- `crates/data/src/sqlite.rs:84-85`: help names std.sqlite's
  `transaction` function, not the DB5 block (C19).
- `std/sqlite.c:324-325`: the comment claims the statements "are the
  engine's", but they are an unchecked copy (C9).
- ADR 0083 Revision 3's "After DB2, PG1 … runs" is unfulfilled. The
  status header should say so, rather than imply the order held.
- ADR 0083 §8 (`SqlError` with `SerializationFailure` etc. "in both
  engines") disagrees with ADR 0084 §1 (`PgError`) (C7).
