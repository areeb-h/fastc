# ADR 0083: Native data: SQL blocks, typed rows, schema checking and transaction blocks

- **Status:** Accepted in direction 2026-12-14 by the owner, after
  three reviews (*Revisions 1 to 3* at the end). *Revision 4* (the
  engine seam, DB-E) is implemented, and the owner accepted its three
  decisions on 2026-12-15: std.sql holds `Sql` and `SqlError`. DB0 is done
  (`docs/native-data/db0.md`). DB1 and DB2 are implemented, experimental, as the
  capability `sql_blocks`, DB3 as `sql_schemas`, DB4 as
  `sql_predicates`, DB5 as `sql_transactions` and DB6 as
  `sql_table_records` (*Implementation status* below, which records
  where DB3 to DB6 depart from this text); DB7 is not.
- **Date:** 2026-12-14
- **Companions (all proposed 2026-12-14):**
  - [0084](0084-postgresql.md): PostgreSQL protocol and driver;
  - [0085](0085-database-effects.md): database effects and transaction
    retry;
  - [0086](0086-decimal.md): exact decimal arithmetic;
  - [0087](0087-database-concurrency.md): database calls and concurrency;
  - [0088](0088-schema-contracts.md): schema contracts and rolling
    deployments;
  - [0089](0089-columnar-results.md): columnar results.

  This ADR is the foundation they share: the database-neutral language
  layer, the Native Data IR (section 1a) and the first engine, SQLite. Its
  rules are written so that PostgreSQL needs no redesign.
- **Builds on:**
  - ADR 0045 (`std.sqlite` and its statement cache);
  - ADR 0056 (typed conversions; section 3, rows, implemented by DB1
    and DB2);
  - ADR 0058 (explicit type arguments, implemented by DB2 for functions
    and methods);
  - ADR 0062 (the `literal` type `Sql` and `trusted`);
  - ADR 0055 (named arguments);
  - ADR 0067 (aliasing and escape facts);
  - ADR 0072 (the self-hosted lexer and parser change with the Rust
    ones);
  - ADR 0082 (head-level `{`);
  - the concurrency contract (gate 4, readiness I/O and blocking calls);
  - the standard-library roadmap (SL6 time and UUID, SL10 decimal, SL11
    integrations).
- **Replaces:** next-batches items 6.2, 6.3 and, for SQL, 6.5.

## Context

A trial application's search reads like this today (v0.2.3):

```fastc
pattern = "%{like_escape(text)}%"
total = count_of(lib.db.query("SELECT COUNT(*) FROM books WHERE (? = '' OR title LIKE ? ESCAPE '\\' OR author LIKE ? ESCAPE '\\') AND (? = '' OR genre = ?) AND year BETWEEN ? AND ?", [
    Text(text), Text(pattern), Text(pattern), Text(s.genre), Text(s.genre), Int(from), Int(to)
])?)?
rows = lib.db.query("SELECT id, title, author, year, genre FROM books WHERE (? = '' OR title LIKE ? ESCAPE '\\' OR author LIKE ? ESCAPE '\\') AND (? = '' OR genre = ?) AND year BETWEEN ? AND ? AND id > ? ORDER BY id LIMIT ?", [
    Text(text), Text(pattern), Text(pattern), Text(s.genre), Text(s.genre), Int(from), Int(to), Int(s.after), Int(s.limit + 1)
])?
page_of_rows(rows, s.limit, total)?
```

What goes wrong:

1. **Parameters are separated from their places.** Each value is matched
   by position, so miscounting binds the wrong value.
2. **Rows are `[[Value]]`,** decoded by hand.
3. **SQL can't span lines,** and is escaped as a Fastc string.
4. **Nothing can be reused.** The filter is written twice.
5. **Mistakes in SQL are found at run time.**

What already works and stays:

- ADR 0062 makes injection impossible by type: `Sql` accepts only string
  literals without holes, and text built at run time needs
  `trusted(text, reason:)`.
- ADR 0045's connections cache up to 64 prepared statements, keyed by
  text.

The owner's direction:

- SQL stays SQL, Fastc stays Fastc, and the compiler understands the
  boundary between them.
- This is not an ORM. Nothing is generated that the program didn't write,
  except the key operations in section 10, which `fastc explain sql`
  lists.
- PostgreSQL is the long-term production database. SQLite is a
  first-class embedded database and the first engine built.

**Guiding rule.** What the compiler can't prove about a database value, it
checks when decoding. It never assumes it and never converts silently.

## Decision

### 1. Two layers: the language and the engines

| Layer | Owns | Shared by every engine |
| --- | --- | --- |
| **Language** (the checker) | `sql { … }`, `$` binding, `@{…}` composition, `predicate`, `transaction`, `rows`, `table`, typed decoding rules, the three levels of knowledge, statement identities, transaction ownership | Yes |
| **Engine** (one per database: `sqlite` here, `postgres` in ADR 0084) | Its SQL dialect, parameter syntax, Fastc-to-database type mapping, codecs, how statements are described when compiling (section 7), transaction isolation and failure states, connection handling | No: each engine declares its own |

- **Every `sql` block belongs to one database, so to one engine.** The
  checker hands the block to that engine.
- **The language never rewrites SQL** beyond replacing `$…` with the
  engine's parameters: `?1` for SQLite, `$1` for PostgreSQL. It never
  splices anything but a predicate's fixed text. Each engine's own syntax
  (PostgreSQL's `ON CONFLICT … DO …`, `RETURNING`, `COPY`, array
  operators) passes through unchanged, and is checked by that engine's
  description step.
- **No lowest common denominator.** A block may use anything its engine
  accepts. Portability between engines is not a goal; correctness
  against the engine named is.

### 1a. The Native Data IR

The checker lowers every database operation to one HIR node, a
**statement**. It is the single description that tools, effects,
contracts and engines read, and it is fixed when compiling:

| Field | Holds |
| --- | --- |
| identity | database name, engine, statement number |
| text | the final SQL with numbered parameter slots, spliced predicates and the engine minimum it needs |
| parameters | each slot's Fastc type, source span and engine type |
| result | columns with names, Fastc targets and section 7's level and reason |
| cardinality | `one`, `maybe`, `all`, `rows`, `run` (count) or a key operation |
| effect | `read`, `write`, `schema` (DDL) or `unknown`, from the description and refined by ADR 0085 |
| transaction | the enclosing transaction's kind (none, write, read, serializable), and its handle |
| ownership | direct (no `Sql` value made, section 5) or an `Sql` value's lifetime |
| contract | the tables, columns, types and constraints it relies on (ADR 0088) |

- **No run-time abstraction is made from it.** The emitter writes direct
  calls per statement: bind each slot with its codec, step, and decode
  into the target's fields. The engine's runtime sees statement numbers
  and slot values, nothing generic.
- **`fastc explain sql` prints these nodes,** and `--json` gives them as
  a versioned format.
- **ADRs 0084–0089 add fields here; none adds a second representation.**

### 2. Databases are named

```toml
# fastc.toml
[database.main]
engine = "sqlite"
migrations = "migrations/main"

[database.ledger]                 # ADR 0084
engine = "postgres"
version = "19"
migrations = "migrations/ledger"
catalogue = "db/ledger.lock"
```

- **Which database a block uses.**
  - With one database, every block uses it.
  - With several, a module names its default with a top-level
    `database ledger` declaration. A block can name another:
    `sql main { … }`.
  - A predicate and a `table` record belong to their module's database.
  - A block, predicate or record whose database can't be determined is
    an error naming the choices.
- **Handles are typed by engine and checked by name.**
  - `sqlite.open(database: "main", path:)` gives a `sqlite.Db`; ADR
    0084's `connect` gives a `postgres.Db`.
  - The checker refuses passing a block to a handle of the wrong engine.
  - Each handle carries its database's name. Running a statement checked
    against `ledger` on a handle opened as another database fails with
    `WrongDatabase` before it runs: a small integer compare, the same
    check as section 8's owner token.
- **`[database]` without a name** (Revision 1's form) means one database
  named `main`.

### 3. `sql { … }` blocks

```fastc
books: [Book] = db.all(sql {
    SELECT id, title, author, year, genre
    FROM books
    WHERE genre = $genre AND year >= $(from - 1)
    ORDER BY id
    LIMIT $limit
})?
```

- **What it is.** `sql { … }` (or `sql NAME { … }`) is an expression of
  type `Sql`. Its body is SQL with no quotes and no Fastc escapes.
- **Lexing.** The lexer reads the body in SQL mode up to the balancing
  `}`. It tracks:
  - string literals `'…'`, with `''` as an escaped quote;
  - the engine's other quoted forms: `"…"` identifiers, and for
    PostgreSQL, `E'…'` strings and `$tag$…$tag$` dollar quoting;
  - comments: `--` to the end of the line, and `/* … */`.

  A brace inside any of these doesn't count.
- **`sql` stays contextual,** with ADR 0082's head-level rule.
- **One statement per block.** `exec` keeps the several-statement form
  for setup scripts.
- **Refused in a block, when compiling:**
  - transaction control (`BEGIN`, `COMMIT`, `END`, `ROLLBACK`,
    `SAVEPOINT`, `RELEASE`, `SET TRANSACTION`), with help naming
    section 8;
  - statements reaching other files or sessions: SQLite's `ATTACH`,
    `DETACH` and `VACUUM INTO`; PostgreSQL's `COPY … TO/FROM` a file and
    `SET SESSION AUTHORIZATION`.

### 4. Binding values: `$`

| Form | Meaning |
| --- | --- |
| `$name`, `$name.field.field` | A Fastc binding or field path, bound as a parameter |
| `$(expr)` | Any Fastc expression, bound as a parameter |

- **Evaluation.** Each `$` value is evaluated once, left to right, when
  the `sql` block is evaluated (section 5), then bound as the engine's
  numbered parameter.
- **Refused:** an engine's native parameter forms (`?`, `?NNN`, `:name`,
  `@name`, and `$1` in PostgreSQL), and a `$name` naming no binding.
  Each comes with help naming `$x`.
- **`$` never makes text.** Only `@{…}` splices, and only fixed text.

### 5. `Sql` values: what they hold and how long

- **An `Sql` value is immutable.** It holds:
  - its statement's identity (database, statement number, text);
  - the values bound to it, as **owned** Fastc values.

  The values are captured when the block is evaluated, not when the
  statement runs:

  ```fastc
  fn by_title(title: str) -> Sql = sql { SELECT * FROM books WHERE title = $title }
  q = by_title("Dune")       # holds "Dune"
  books: [Book] = db.all(q)? # runs with "Dune", whatever happens to other bindings
  ```

  Strings and byte arrays are retained, as any Fastc value is (no copy).
  An `Sql` can be returned, stored and run more than once.
- **Run straight away, nothing is made.** A block written directly as
  the argument of `one`, `maybe`, `all`, `run` or `rows`, or in a
  predicate, builds no `Sql` value. Its values are evaluated into
  temporaries and bound directly. This is an optimization with no change
  in meaning, verified by an allocation count in DB1.
- **An `Sql` is not `Log` and not `Encode`.** Printing one shows its text
  with numbered parameters and no values (`Sql(SELECT … WHERE title =
  ?1)`), since bound values may be personal data. `fastc explain sql`
  shows sources, not values.
- **An `Sql` from `trusted(text, reason:)`** has no statement number and
  no bound values. It uses `query(db, sql, [Value])` as today.

### 6. Values crossing the boundary

Each engine has its own type table; ADR 0084 gives PostgreSQL's. SQLite's:

| Fastc type | Bound as | Rule |
| --- | --- | --- |
| `int`, `i8`–`i64`, `u8`–`u32` | `INTEGER` | Exact |
| `u64` | `INTEGER` | Above 2⁶³−1 fails with `Range(name:, value:)` |
| `bool` | `0` or `1` | |
| `float` | `REAL` | NaN fails with `Range`, since SQLite stores it as `NULL`; ±infinity kept |
| `str` | `TEXT` | Bound with its byte length |
| `[byte]` | `BLOB` | Empty is an empty blob, not `NULL` |
| `T?` | `NULL` when `none` | |
| `Secret[T]` | refused | `$(x.reveal())` |
| records, sums, arrays, maps | refused | A field, `json.encode`, or open question 1 |

**Decoding** checks the storage class of every value read and never uses
SQLite's conversions:

| Target | Accepts | Otherwise |
| --- | --- | --- |
| integers | `INTEGER` in range | `Column(name:, message:)` naming the value and the type |
| `bool` | `INTEGER` 0 or 1 | `Column` |
| `float` | `REAL`; `INTEGER` with \|v\| ≤ 2⁵³ | `Column` |
| `str` | `TEXT`, valid UTF-8 | `Column` |
| `[byte]` | `BLOB` | `Column` |
| `T?` | `NULL` as `none` | |
| non-optional | not `NULL` | `Column(…, "is NULL")` |

**Result shape:**

- **Columns map to fields by name, exactly.**
- **Duplicate result names are refused,** when compiling where the
  description shows them and when decoding otherwise. For example,
  `SELECT users.id, accounts.id` gives two `id`s, and the help shows
  `AS user_id`.
- **An extra column** with no field is refused, both when compiling and
  when decoding. A record missing a column the query returns is likely a
  mistake.
- **A missing column** is refused even when the field has a default. A
  misspelled alias must not quietly fall back to the default. (This
  withdraws ADR 0056's "a field with a default may be missing".)
- **A one-column result** may decode into a scalar.

New SQLite schemas should use `STRICT` tables (section 7). Exact
financial values belong in integer minor units on SQLite. `NUMERIC` and a
`decimal` type are PostgreSQL's (ADR 0084), and SQLite's `NUMERIC`
affinity is refused for `decimal`.

### 7. What the compiler knows: describing a statement

**The three levels.**

| Level | Meaning | Compiler |
| --- | --- | --- |
| **Proven** | Holds for every row | Accepted; the decoder still checks, at no extra cost |
| **Incompatible** | Can never fit | Error when compiling, at the column |
| **Unknown** | Neither can be shown | Accepted; every row is checked when decoding. `explain sql` lists it and why |

**How an engine describes a statement.** Each engine gives the checker:

- the result columns and their names;
- for each column, its origin (table and column) where the engine
  reports one, and its declared type;
- the parameters, with the types the engine expects;
- whether the statement only reads.

SQLite does this by preparing the statement on the schema database
(below), using `sqlite3_column_name`, `sqlite3_column_origin_name`,
`sqlite3_column_decltype`, `sqlite3_table_column_metadata`,
`sqlite3_bind_parameter_count` and `sqlite3_stmt_readonly`. PostgreSQL
does it with the protocol's Describe, recorded in a catalogue (ADR 0084).

**The shape analysis: what the engine can't say.** Neither engine exposes
its syntax tree. Fastc doesn't build a full parser for either dialect.
Instead the checker runs a **conservative shape analysis** on the block's
tokens, which:

- finds the top-level `SELECT … FROM … [JOIN …] [WHERE …]` clauses by
  keywords at parenthesis depth zero;
- marks the statement as having an outer join (`LEFT`, `RIGHT`, `FULL`),
  a compound (`UNION`, `INTERSECT`, `EXCEPT`), a `FROM` subquery, a
  `WITH`, or `DISTINCT ON`;
- splits the select list at top-level commas, and classifies each item
  as one of:
  - a plain column reference (`col`, `t.col`), optionally `AS name`;
  - one of a short list of forms with known types: `count(…)`,
    `CAST(x AS type)`, `length(…)`, `typeof(…)`, `coalesce(col, literal)`;
  - other.

Anything it doesn't recognise makes the affected columns **unknown**. It
never makes them proven. The analysis is small and conservative, and
shared by the engines through a token interface each engine fills. Its
behaviour is listed by test in DB0.

**Proven type:**

- a column of a `STRICT` table (SQLite) or any typed column (PostgreSQL),
  read as a plain reference;
- one of the forms with known types.

**Proven not null** needs all three:

1. A plain reference to a `NOT NULL` or primary-key column.
2. No outer join, compound, `FROM` subquery or `WITH` in the statement.
3. Not inside an expression.

Otherwise the column is unknown. **Incompatible** needs proof of the
opposite.

**Bound values** are compared with the column they meet where the shape
analysis shows the pairing (`col = $x`, `INSERT … (col) VALUES ($x)`).
Otherwise they are unknown.

**Without a schema** (no migrations for that database), the compiler
claims only what it checked:

1. **Its own lexical and structural checks, always run:**
   - quotes, comments and parentheses balanced;
   - one statement;
   - refused statements and parameter forms;
   - `$` names resolved.
2. **The engine's parse,** run as far as it goes. SQLite stops preparing
   at the first unresolved table or column. So an error about an unknown
   table or column is reported as **unresolved without a schema**, not
   as an error. A syntax error found before that point is an error. A
   statement that stops early is reported as "checked up to the first
   name it couldn't resolve", in `explain sql`, never as valid.
3. **Every column is unknown.**

**The schema database is closed off.** Migrations run when compiling,
and must reach nothing else:

- SQLite inside the compiler is built with `SQLITE_OMIT_LOAD_EXTENSION`,
  `SQLITE_OMIT_SHARED_CACHE` and `SQLITE_OMIT_DEPRECATED`, with only
  the `memdb` VFS registered, so no path on disk can be opened.
- It runs with:
  - an authorizer refusing `ATTACH`, `DETACH`, `VACUUM` and `PRAGMA`s
    outside a fixed list;
  - `SQLITE_LIMIT_ATTACHED` 0;
  - `SQLITE_DBCONFIG_DEFENSIVE` on, `trusted_schema` off, and
    `SQLITE_DBCONFIG_ENABLE_TRIGGER` and `SQLITE_DBCONFIG_ENABLE_VIEW`
    left on (needed by schemas);
  - only SQLite's built-in functions, with no application functions
    registered;
  - a heap limit of 256 MiB, and a progress handler stopping work after
    10 seconds, reported naming the file.
- No file, network or process is reachable. The migration files join the
  build's cache key.

**Run-time connections are closed off too** (security amendment, after
v0.2.7). `std.sqlite`'s `open` sets `SQLITE_DBCONFIG_DEFENSIVE` on,
`trusted_schema` off, extension loading off and `SQLITE_LIMIT_ATTACHED` 0,
and its authorizer refuses `ATTACH` and `DETACH`, which also refuses
`VACUUM INTO`, for every statement, `trusted` text and string literals
included. A name starting with `file:` is opened as that relative file,
not read as a URI, whatever the system library's build. To copy a
database, copy its file. The compile-time refusal of `VACUUM INTO` also
covers `VACUUM schema INTO`.

**Engine versions differ between compile time and run time.** The
compiler's SQLite has one version. Applications link the system's
`libsqlite3`, which may be older and lack features that passed the check
(`STRICT` 3.37, `RETURNING` 3.35, `->>` 3.38). Therefore:

- **When compiling, each database records `sqlite_minimum`.** It
  defaults to the compiler's SQLite version, and `fastc.toml` may lower
  it.
- **At run time, `open` refuses an older library** with
  `EngineVersion(found:, needed:)`. It checks `sqlite3_libversion_number`
  once per connection.
- **Lowering `sqlite_minimum`** is the project's statement that its SQL
  doesn't need newer features. `explain sql` warns where the checker's
  SQLite accepted a feature newer than that minimum, for features in a
  known table: `STRICT`, `RETURNING`, `->`, `->>`, `UPDATE FROM` and
  window-function forms.
- **DB0 also measures building SQLite from source into applications**
  that use `[database]`, so both sides run the same version. This would
  remove the question entirely, at the cost of application size.

### 8. Transactions

```fastc
fn transfer(db: Db, t: Transfer) fails TransferError | SqlError {
    transaction db as tx {
        changed = tx.run(sql {
            UPDATE accounts SET balance = balance - $t.amount
            WHERE id = $t.from AND balance >= $t.amount
        })?
        if changed != 1 {
            fail InsufficientFunds
        }
        tx.run(sql { UPDATE accounts SET balance = balance + $t.amount WHERE id = $t.to })?
    }
}
```

**Forms.**

| Form | SQLite | PostgreSQL (ADR 0084) |
| --- | --- | --- |
| `transaction db as tx` | `BEGIN IMMEDIATE` (serializable in effect: one writer) | `BEGIN ISOLATION LEVEL READ COMMITTED` |
| `transaction read db as tx` | `BEGIN DEFERRED` with `PRAGMA query_only = 1` until it ends | `BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY` |
| `transaction serializable db as tx` | as `transaction` | `BEGIN ISOLATION LEVEL SERIALIZABLE` |

`read` and `serializable` are contextual after `transaction`. ADR 0084's
*Revision 2* adds `snapshot` and `read serializable` (implemented
2026-12-15, on both engines: see ADR 0084's *PG3a as built*), a
per-transaction `lock_timeout` and `statement_timeout` (PG3c: SQLite
takes `lock_timeout` as its busy timeout for the block and refuses
`statement_timeout`), and row locks (`FOR UPDATE` and the others)
checked to be inside a write transaction (PG3b).

**Exits.**

| Leaving by | Result |
| --- | --- |
| The end, with or without a value | Commit. If the commit fails, `ROLLBACK`, then the error passes on |
| `fail`, or `?` passing an error | Rollback, then the error passes on |
| `return`, `break`, `continue` leaving the block | **Refused when compiling** |
| Panic | No commit; the engine undoes the transaction |

Early jumps are refused because both possible meanings are wrong
somewhere, silently. A `return` that commits keeps half a transfer. A
`return` that rolls back reports `id = tx.insert…; return id` as done when
it isn't.

**Read-only means the database is not changed through this connection,
enforced by the engine:**

- in SQLite, `PRAGMA query_only`, which refuses every write;
- in PostgreSQL, a `READ ONLY` transaction, which the server enforces.

It is also checked with the statement's description when compiling, and
when running. Fastc gives programs no way to register database
functions, so no Fastc-defined function runs inside a statement.
Server-side functions that act outside the database, such as
PostgreSQL extensions sending mail, are outside what a transaction can
promise, and the guide says so.

**A failed statement inside a transaction.** After a failed statement,
PostgreSQL refuses everything until rollback. So in both engines:

- Catching a statement's error inside a transaction block
  (`tx.run(…) catch …`) is refused when compiling, unless the statement
  is in a nested `transaction tx as inner { … }`. That nested block is a
  savepoint the failure rolls back to.
- When running, a connection whose statement failed in a transaction is
  marked aborted. Every later statement fails with
  `TransactionAborted(first:)` naming the first error, until the block
  ends with a rollback.

**Failure kinds the engine reports, as typed errors:**

| Error | Meaning |
| --- | --- |
| `Busy` | SQLite only |
| `SerializationFailure` and `Deadlock` | **Retryable**: the transaction did nothing |
| `CommitUnknown` | The connection was lost during `COMMIT`; whether it committed is unknown |

Fastc never retries a transaction by itself, because a body may have done
something outside the database. ADR 0085 proposes
`transaction serializable db as tx retry 3 { … }`, allowed only where the
body's inferred effects are proven safe to repeat, and never after
`CommitUnknown`. `std.sqlite` and the PostgreSQL package
give `retryable(e) -> bool` for the program's own loop. The guide's
transfer recipe shows an idempotency key (std.sqlite's `claim`) for
`CommitUnknown`.

**Nesting.** `transaction tx as inner { … }` runs
`SAVEPOINT fastc_N`, then `RELEASE fastc_N` on success, or
`ROLLBACK TO fastc_N; RELEASE fastc_N` on failure. A write nested in
`read` is refused.

**The handle is the connection's only user.**

- **Each connection's runtime state:**
  - its database name;
  - whether a managed transaction is open, its depth and its owner
    token;
  - whether it is aborted;
  - whether a `rows` cursor is open.
- **`tx` is a `Db` for the same connection with the owner token.** In a
  pool (ADR 0084), the connection is pinned to `tx` until the block ends.
- **Refused when compiling,** using ADR 0067's facts:
  - using `db`, or any binding that may alias its connection, inside the
    block;
  - `tx` escaping the block: returned, stored, captured or deferred;
  - closing the connection in the block;
  - a call that may suspend (ADR 0107) inside the block: while its task
    waits, the transaction holds the connection, and every other task
    using it would fail with `InTransaction`.
- **Refused when running:**
  - any statement that doesn't come through the owner token, with
    `InTransaction`;
  - manual transaction statements through `exec` or `trusted`.
- **No concurrency.** A Fastc process runs one thread, so one connection
  isn't used concurrently.

`std.sqlite.transaction(db, body)` stays; the guide moves to the block.

### 9. Composition: `predicate` and `@{…}`

```fastc
predicate matching(s: Search, pattern: str) {
    ($s.text = '' OR title LIKE $pattern ESCAPE '\' OR author LIKE $pattern ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
}

total: int = db.one(sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} })?
```

- **What a predicate is.**
  - A top-level declaration with typed Fastc parameters and one SQL
    expression as its body.
  - It belongs to its module's database.
  - It may use other predicates, but not recursively.
  - It isn't a value.
- **`@{pred(args)}` splices its fixed text in parentheses.** The
  arguments are evaluated once, left to right, and a parameter the body
  uses twice binds one numbered parameter twice.
- **Column names resolve where it is used.** An unknown column is an
  error at the `@{…}`, noting the predicate's line.

### 10. Typed results, streaming and records bound to tables

```fastc
count: int = db.one(sql { SELECT count(*) FROM books })?
book: Book? = db.maybe(sql { SELECT * FROM books WHERE id = $id })?
books: [Book] = db.all(sql { SELECT * FROM books ORDER BY id })?
changed = db.run(sql { UPDATE books SET title = $title WHERE id = $id })?
for entry in db.rows[Entry](sql { SELECT * FROM ledger WHERE day >= $from ORDER BY id })? {
    export(entry)?
}

type Book(id: int, title: str, author: str, year: int, genre: str) table books
book: Book? = db.get[Book](id)?
book: Book = db.require[Book](id)?
id = db.insert[Book](title:, author:, year:, genre:)?
found = db.update[Book](id, title: "The Republic, revised")?
found = db.delete[Book](id)?
```

- **Reading results.**
  - `one` gives exactly one row (`NoRow`, `TooManyRows`).
  - `maybe` gives an optional; `all` an array; `run` a count of changed
    rows.
  - The target type comes from where the result goes, or from an
    explicit type argument.
- **`rows` is only the iterable of a `for`.**
  - Its `?` covers preparing and every step.
  - The statement is reset on every exit from the loop.
  - A write through the same connection during the loop fails with
    `CursorOpen`.
- **`table` binds a record to a table of its module's database.** The
  checker verifies the record against the table, and refuses:
  - a primary key that may be `NULL` (in SQLite, a non-`INTEGER`
    primary key of a table without `STRICT` or `WITHOUT ROWID` can be);
  - a composite primary key, until DB6's follow-up. The key is passed as
    one value, so a record key `((order:, line:))` can follow without
    changing the API.
- **The key operations.**
  - **`insert`** takes the fields minus generated ones (identity and
    `INTEGER PRIMARY KEY`, `GENERATED` columns, and `DEFAULT` columns
    the call leaves out) and returns the key. Naming a `GENERATED`
    column is refused.
  - **`update`** sets **only the fields named**, and needs at least one.
    `update[Book](id)` is refused when compiling. Naming a `GENERATED`
    or key column is refused.
  - `get`, `require` and `delete` read or remove by key.
  - Each is listed by `explain sql`, with the SQL it runs.

### 11. Statements: numbers, slots and budgets

- **Numbers and slots.** The compiler numbers each distinct statement per
  database. Each connection has a slot per number, prepared at first use
  (SQLite: `SQLITE_PREPARE_PERSISTENT`; PostgreSQL: a named prepared
  statement). After every use, failure included, a slot is reset and its
  bindings cleared.
- **Two budgets per connection,** whichever is reached first evicts the
  least recently used idle statement:

  ```toml
  [database.main]
  statements = 128              # defaults set by DB0's measurements
  statement_memory = "4MiB"
  ```

  Memory is the engine's own figure where it has one (SQLite's
  `SQLITE_STMTSTATUS_MEMUSED`). Statements prepared for re-entrant use
  (a slot busy in an enclosing `rows` loop) count against both, and are
  finalized when done.
- **Text built at run time** keeps ADR 0045's cache.
- **Slots must beat the text cache in DB7's measurements,** or this
  section is withdrawn.

### 12. Migrations, schema drift and `fastc db`

- **The migrations are built into the program.**
  - `db.migrate()?` applies missing ones. Each takes the engine's
    exclusive lock (SQLite `BEGIN EXCLUSIVE`; PostgreSQL an advisory lock)
    and records `fastc_migrations(version, name, sha256, applied_at)` in
    the same transaction.
  - `db.require_schema()?` changes nothing.
- **`require_schema` checks history and the schema itself.**
  - **History:** every migration the program has is applied with the
    same checksum, and none it doesn't have is.
  - **Actual schema:** the compiler records a fingerprint of the schema
    its migrations produce. That is a normalized list of each table's
    columns (name, declared type, not-null, default, primary key and
    generated), indexes, unique and check constraints, and foreign keys.
    `require_schema` reads the same from the live database (`pragma
    table_xinfo` and its siblings; PostgreSQL's catalogue) and compares.
  - **A mismatch fails with `SchemaDrift`,** naming each difference: a
    column dropped by hand, a type changed, an index missing. Objects the
    migrations don't mention (another application's tables) are ignored
    unless `[database.NAME] exclusive = true`.
- **`schema_policy`.** `exact`, the default, requires history and
  fingerprint to match. `compatible` (ADR 0088) accepts any schema that
  satisfies the program's contract, for rolling deployments.
- **Destructive migrations are marked.** `DROP TABLE`, `DROP COLUMN`
  and table rebuilds need `-- fastc: destructive (reason)` in the file.
- **The `fastc db` command:**
  - `status DATABASE TARGET`, listing applied, pending and drift;
  - `validate`;
  - `migrate DATABASE TARGET`;
  - `schema DATABASE` (and, for PostgreSQL, `--refresh` in ADR 0084).

### 13. Tools

- **`fastc explain sql FILE [--json]`** prints, for each statement:
  - its database and number;
  - its final text and numbered parameters with their sources;
  - its result columns, with their levels and the reasons;
  - its target, and any features newer than the engine minimum.
- **`fastc explain sql --advice`** gives advisory findings, which are
  never errors and never on by default in `fastc check`:
  - `all` with no `LIMIT` on a table not known to be small;
  - a statement inside a loop over another statement's rows (N+1);
  - a read followed by a write of the same row outside a transaction;
  - selected columns no field reads.

  Plans themselves (`fastc db inspect --plans`, ADR 0084) need a database
  given explicitly.
- **`fastc fmt`** re-indents a block's lines and otherwise keeps them.
- **The VS Code grammar** embeds `source.sql` per engine, highlighting
  `$…` and `@{…}` as Fastc.
- **The self-hosted lexer and parser** learn SQL mode.
- **`fastc symbols`** lists predicates and table records.
- **Stable diagnostic codes:**
  - `sql.syntax`, `sql.unresolved`, `sql.unknown_column`,
    `sql.incompatible`, `sql.duplicate_column`, `sql.extra_column`,
    `sql.missing_column`, `sql.bound_type`, `sql.parameter_form`,
    `sql.control_statement`, `sql.database`, `sql.engine_feature`;
  - `transaction.outer_handle`, `transaction.escape`,
    `transaction.early_exit`, `transaction.read_only`,
    `transaction.caught_statement`, `transaction.suspends`;
  - `migration.destructive`.
- **Every slice also updates** the guide's "Databases" topic, the
  recipes, the mistakes list, capabilities and the spec.

## Worked example

```fastc
import std.sqlite.{Db}
import std.sql.{SqlError, contains}

type Book(id: int, title: str, author: str, year: int, genre: str) table books

predicate matching(s: Search, pattern: str) {
    ($s.text = '' OR title LIKE $pattern ESCAPE '\' OR author LIKE $pattern ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
}

export fn search(db: Db, s: Search) -> BookPage fails SqlError | ApiError {
    check_search(s)?
    pattern = contains(s.text.trim())
    transaction read db as tx {
        total: int = tx.one(sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} })?
        books: [Book] = tx.all(sql {
            SELECT id, title, author, year, genre FROM books
            WHERE @{matching(s, pattern)} AND id > $s.after
            ORDER BY id
            LIMIT $(s.limit + 1)
        })?
        page_of(books, s.limit, total)
    }
}

export fn rename(db: Db, id: int, title: str) fails SqlError | ApiError {
    if not db.update[Book](id, title:)? {
        fail NotFound(id:)
    }
}
```

## Performance

- **No claims without measurements.** DB0 records baselines:
  - `bench/http`'s `/db` route;
  - the books trial at 1, 4 and 8 workers, with `ab` and a
    multi-threaded load generator;
  - allocations per request;
  - the statement-cache hit rate;
  - a warm `fastc check` on 200 statements.
- **Bounds:**
  - DB1 makes no `Sql` allocation for blocks run straight away (counted);
  - DB2 makes no `Value` per row (counted);
  - DB3's checks add under 10% to a warm `fastc check`;
  - DB7's slots must beat the text cache.
- ADR 0084 compares the PostgreSQL work against Rust's SQLx, Go's pgx and
  libpq with equivalent queries, connection counts, durability and
  hardware.

## Compiler size

- **DB0 measures** SQLite's amalgamation built with `-Os` and the `OMIT`
  options in the compiler.
- **The bound:** under 1.0 MB more installed and under 0.4 MB more
  download (v0.2.4: 6.96 MB and 2.84 MB).
- **Measured in DB0** ([db0-size.md](../native-data/db0-size.md)):
  +0.708 MB installed and +0.389 MB download, within the bound, with
  `SQLITE_OMIT_UTF16`, `_COMPLETE`, `_GET_TABLE`, `_TRACE`, `_WAL` and
  `SQLITE_UNTESTABLE` added to the section 7 options; none changes the
  SQL accepted. Without them the download was 4,880 bytes over.
- **Measured again at DB3:** SQLite as DB3 links it adds +0.718 MB
  installed and +0.392 MB download, still within the bound. The whole
  compiler grew more than that since v0.2.4, but the rest is compiler
  code, which the bound doesn't cover.
- **If it's exceeded,** a version-matched separate checker component is
  designed in its own ADR.
- **Using the system's SQLite in the compiler is rejected,** because the
  verdict would depend on the machine.
- **PostgreSQL adds nothing to the compiler.** ADR 0084 checks offline
  against a catalogue file.

## Rejected alternatives

- **`{x}` holes in string literals.** They look like interpolation.
- **`$pred(…)`.** It uses one symbol for binding and splicing.
- **`@pred(…)`.** That is an SQLite parameter form.
- **A `query` declaration.** It is a function with a block.
- **`table Book { … }` as the schema.** It restates DDL and needs
  declaration diffing.
- **An ORM or query builder.**
- **A lowest-common-denominator SQL.** It would give up PostgreSQL's
  features for portability nobody asked for.
- **Committing or rolling back on early exits.**
- **Full-record updates.**
- **Trusting declared types without `STRICT`.**
- **A storable cursor.**
- **Defaults filling missing columns.** They hide misspelled aliases.
- **A full SQL parser per dialect in the compiler.** It is large, and it
  drifts behind each engine's releases. The engine's own description,
  plus a conservative shape analysis, gives the needed facts. Where they
  can't, the answer is "unknown".
- **Automatic retry of retryable transactions.** A body may have done
  something outside the database.

## Consequences

- **SQL is checked like the rest of the program** where it can be proven,
  and checked on every row where it can't. PostgreSQL's rules shaped
  these from the start: aborted transactions, isolation, retryable
  failures, uncertain commits and named databases.
- **Syntax:** `sql`, `database`, `predicate`, `transaction` (with `read`
  and `serializable`) and `table` (after a record) are contextual, and
  `$` and `@{` have meanings inside blocks. Existing programs keep their
  meaning.
- **Two ways to run SQL remain:** blocks, and `query` with `trusted`
  text.

## Slices and acceptance criteria

Every slice:

- lands with positive, negative and ambiguity tests;
- passes goldens under GCC and Clang with the sanitizers;
- keeps the self-hosted lexer and parser identical;
- updates the guide, recipes, capabilities, grammar and mistakes list;
- reports measurements against DB0.

| Slice | What | Acceptance |
| --- | --- | --- |
| DB0 | Baselines; SQLite in the compiler measured; vendored SQLite in applications measured; the engine interface (dialect, parameters, type table, description, transactions) written down with SQLite and a PostgreSQL stub; the shape analysis's recognised forms as a test list; how databases are named (section 2) settled | Numbers recorded with method; size within the bound or the component ADR written; the PostgreSQL stub type-checks every DB1 test's engine calls |
| DB1 | `sql { … }` and `sql NAME { … }`; `$` evaluated once; refused forms; `Sql` values owning their parameters; no value made for blocks run straight away; the binding table; `one`, `maybe`, `all`, `run` | The books trial without `Value` lists; NaN, `u64` and `Secret` refused; allocation count for direct blocks; a stored `Sql` keeps its values |
| DB2 | Explicit type arguments; decoding with every check and shape rule; `rows`; `contains` | `300` into `u8`, invalid UTF-8, `NULL`, duplicate, extra and missing columns each refused naming the column; `rows` releases on every exit |
| DB3 | Named databases; the closed-off schema database; description and shape analysis; three levels; behaviour without a schema; `sqlite_minimum` and `EngineVersion`; `explain sql`; migrations with locking, checksums and drift fingerprints; `fastc db` | An outer join's column is unknown; a migration trying `ATTACH`, `load_extension` or an endless query fails within the limits; a column dropped by hand fails `require_schema`; an older library is refused at `open` |
| DB4 | `predicate`, `@{…}` | Precedence kept; arguments evaluated once, in order |
| DB5 | `transaction`, `read`, `serializable`; savepoints; early jumps refused; aliases and escapes refused; owner token; aborted state; caught statements refused; typed retryable and uncertain-commit errors | Each exit path tested; `query_only` refuses a write in `read`; a statement after a failure fails with `TransactionAborted` |
| DB6 | `table`; `get`, `require`, `insert`, `update` (fields named, not empty), `delete` | Two concurrent field updates survive; generated and key columns refused in `update` |
| DB7 | Statement numbers, slots, both budgets | Faster than the text cache, or withdrawn |
| PG0–PG8 | ADR 0084, with 0085–0089 at their own slices | Each ADR's acceptance |

## Implementation status

**DB1 (2026-12-14, unreleased).** `sql { … }` lexes as one token in the
Rust lexer and its Fastc port (ADR 0072), with ADR 0082's head rule: in
the head of `if`, `while`, `for` or `match`, and after `catch`, `sql`
is a name. A block lowers to `sql_block(text with ?N, [Value…],
refused)`; each `$` value is bound once, in order, where the block is
written, so a stored `Sql` keeps the values it was made with
(`sql_values` golden). Refused when compiling, through `fastc_data`'s
scan and binding table: Secret, record, sum, array and nested optional
values, native parameters, a second statement, transaction statements,
an empty block and `sql NAME { … }` (only `main` exists until DB3). A
`u64` above the int range or a NaN can only be known at run time: the
block carries it, and running fails with `SqlError.Range` before SQLite
sees the statement. `one`, `maybe` and `all` decode rows through a
compiler-written `from_row` (ADR 0056 section 3): a record reads each
field from the column of its name, checking the column count, missing
and repeated names; a scalar reads one column; fixed-width integers are
range-checked and optional fields take NULL. The row type comes from
the annotation; `all[Book](…)` waits for ADR 0058 in DB2 (done, below).

Measured against the bound in *Performance*: a block run straight away
makes no `Sql` allocation. Each query still makes two runtime
allocations, the bound values' array and the statement handle, against
six for v0.2.4's `query(db, text, [Value…])`; `crates/cli/tests/sql_blocks.rs`
counts them (2 × 1,000 more for 1,000 more queries, each freed).
Removing those two is DB7's work (prepared slots). Tests: goldens
`sql_blocks`, `sql_values`, `err_sql_blocks`; the self-hosting comparisons
(`tests/self-host/lexer/sql_*.fc`, `tests/self-host/parser/sql.frag`); lexer tests
`sql_block_head_rule` and `sql_block_pieces`; `fastc_data` scan tests;
the `library_api` recipe.

**DB2 (2026-12-14, unreleased).** Explicit type arguments (ADR 0058):
`all[Book](db, q)`, `db.one[int](q)`, read speculatively by the parser
when the `[` touches the name and the matching `]` is followed by `(`,
otherwise as indexing; ported to the Fastc parser (`type_args.frag`).
Constructors, extern functions, function values and built-in methods
refuse them, and a type parameter used by neither the parameters nor
the result is asked for at the call (`` say which type `T` is in this
call to `rows` ``) instead of refused at the declaration. The shape is
checked once per statement, before any row is read, even when none
comes back: a record's fields and the result's columns must match by
name exactly, and a missing (even with a default), repeated or extra
column fails with `Column` naming it; a scalar needs one column. Each
field then finds its column by name once per row, guessing its own
position first, so swapped columns read correctly. Values are checked
naming the column (a scalar's errors name its column): NULL into a
field that isn't optional, a value out of a fixed-width integer's
range, text that isn't UTF-8. `rows` is only a `for`'s iterable: the
loop lowers to a scope holding the `Rows` value, whose drop resets the
statement and ends the cursor, with `rows_next` called each step under
the `?`; so the end, `break`, `return` and a failed row all release it.
While a cursor is open, `exec` and any statement SQLite doesn't call
read-only fail with `CursorOpen`; reads, nested `rows` loops included,
still work. `contains(text)` builds a `LIKE … ESCAPE '\'` pattern.

Measured: a `rows` loop over a record of two ints makes the same number
of runtime allocations for 10 rows as for 5,000 (`crates/cli/tests/sql_blocks.rs`),
so no `Value` and no column-name copy is made per row; column names
pass to C as borrowed `cstr`. Tests: goldens `sql_decoding`, `sql_rows`,
`err_type_args`; `err_generics` and `err_json` updated; the self-hosting
parser comparison (`tests/self-host/parser/type_args.frag`).

**DB3 (2026-12-14, unreleased).** The compiler vendors SQLite 3.55.0
(`crates/data/sqlite`, from the libsqlite3-sys crate DB0 measured) and
builds it `-Os` with DB0's trimmed options, plus `SQLITE_OS_OTHER` and
a file system of its own, `fastc_none`, that opens nothing: the schema
database lives in `memdb`, so no statement or migration can reach a
file, and `ATTACH` is refused twice (limit 0 and the authorizer, which
also refuses every pragma but the schema-reading ones). SQLite is built
`THREADSAFE=0` and every call holds one process-wide lock in Rust,
which the language server's threads share. The 256 MiB heap limit and
a 10-second deadline (a progress handler) bound each migration and each
description; `load_extension` is compiled out. `crates/data/tests/schema.rs`
tests each limit.

`fastc.toml`'s `[database.NAME]` tables (`engine`, `migrations`,
`sqlite_minimum`, `exclusive`, `schema_policy = "exact"`) are read at
the start of every compiling command; each migrations folder's
`NNNN_name.sql` files run in order on a schema database, `DROP TABLE`
and `DROP COLUMN` need `-- fastc: destructive (reason)`, and a failure
names the file. Each block is prepared there (`sqlite3_prepare_v3`, no
step): SQLite's refusal is `sql.syntax`, an unknown name with a schema
is an error naming the database, and without a schema a statement is
checked up to the first name it can't resolve. A token-level shape
analysis (`crates/data/src/shape.rs`) pairs result columns with their
origin and values with the columns they meet, and finds what can't be
proven (outer joins, compounds, subqueries in `FROM`, `WITH`); column
facts give each result column its two levels (`crates/data/src/levels.rs`):
TEXT into `str` is proven, INTEGER into a narrow integer is unknown and
checked per row, TEXT into `int` is incompatible and an error. The
statement record (the Native Data IR) is in `HProgram.statements`;
`fastc explain sql [--json]` prints it (schema `fastc.explain.sql.v1`).

At run time: `open(path, database: "")` (the only database when the
name is left out; a literal name is checked when compiling), `Db` and
`Sql` carry the database's index and running a block on another
database's handle fails with `WrongDatabase` before it is prepared;
`migrate` applies the migrations the compiler wrote into the program
(a table after std.sqlite's C shim), each in its own `BEGIN EXCLUSIVE`
transaction with its `fastc_migrations` row; `require_schema` checks the
history and then compares the live fingerprint, read with the same
query, line by line. A top-level `database NAME` sets a module's
default; the Fastc parser port does not cover top-level declarations
yet (ADR 0072 SH2c), so nothing in `compiler/` changes.

Where DB3 departs from sections 7 and 12, and why:

- **The minimum is derived, not the compiler's version.** Defaulting
  `sqlite_minimum` to 3.55.0 would refuse every program at `open` on
  today's distributions (Ubuntu 24.04 ships 3.45.1). Each database's
  minimum is instead the newest version among the features its
  migrations and the program's statements use, from a table of syntax
  (`RETURNING`, `STRICT`, `->>`, window functions, `RIGHT JOIN`,
  `UPDATE FROM`, upsert, generated columns, `DROP COLUMN` and others)
  and built-in functions by name (`unistr` 3.50, `concat` 3.44, …),
  never older than std.sqlite's own needs (3.8.7, and 3.26 with
  migrations). `sqlite_minimum` becomes the project's promise: any
  feature newer than it is an error (`sql.engine_version`) when
  compiling, in a migration or a statement. A feature outside the table
  still fails loudly, when SQLite prepares it, not silently.
- **`fastc db status` and `migrate` run std.sqlite.** The compiler's
  SQLite opens no files, by design, so the command builds a small
  program with std.sqlite (cached like any other) and runs it on the
  target: one implementation of migrating, on the library the
  application links.
- **Fingerprints below 3.37** read `sqlite_master` instead of
  `pragma_table_list`, so they can't see `STRICT` and `WITHOUT ROWID`;
  a database that uses `STRICT` has a minimum of 3.37 anyway.
- **`require_schema` compares the schema only when no migration is
  pending**: a pending migration's changes are missing by definition.
- Not in DB3: `fastc explain sql --advice`, `fmt` of block bodies, the
  VS Code grammar's SQL embedding, `table` records and predicates (DB4
  onward), statement budgets (DB7) and `schema_policy = "compatible"`
  (ADR 0088). Diagnostic codes are named in each error's help.

Tests: `crates/cli/tests/databases.rs` holds the four DB3 acceptance
cases (an outer join's column unknown; `ATTACH`, `load_extension`, a
pragma and an endless query failing within the limits, naming the file;
a column dropped by hand failing `require_schema`; a library older than
the database needs refused at `open`), plus checksums, `sqlite_minimum`,
destructive migrations, several databases, `fastc db` and a migration
changed after a cached build; `crates/data/tests/schema.rs`; shape and
feature unit tests.

**DB4 (2026-12-15, unreleased).** A top-level `predicate NAME(params)`
starting its line makes the lexer read the following `{ … }` in SQL
mode, as a block's body is read, and `@{…}` in SQL text is a splice
piece; the Fastc lexer and parser ports (ADR 0072) do the same, and
`tests/self-host` compares both (`lexer/sql_predicates.fc`, two
unclosed cases, five `parser/files.frag` cases). The parser keeps
`Program.predicates`; a parameter with a default, `borrow` or `mut`, an
empty body, a second declaration of a name and text after the closing
`}` are refused there.

When a module's declarations are collected, the checker resolves each
predicate's parameter types; runs `fastc_data::scan::predicate`, which
refuses what a block refuses plus a `;` and a parenthesis closing one
the body didn't open or left open, so the text can't escape the
parentheses it is spliced in; requires every `$` path to start at a
parameter; checks that each nested `@{…}` names a predicate of the
module with the right number of arguments; refuses a predicate that
uses itself, through any chain (`a → b → a`), naming the chain; and
fixes its database: the module's `database NAME`, or the project's only
database, else an error at the first predicate, as for a block.

At `@{name(args)}`, in a block or in another predicate's expansion, the
arguments are evaluated once, left to right, into locals named after
the parameters (`sql_predicates` traces this), and the body is checked
with the function's scopes replaced by those locals alone, so a
predicate sees nothing of the function using it ("predicate `p` sees
only its parameters"). Its text is added as `(` body `\n)`: the closing
parenthesis starts a line, so a `--` comment ending the body can't
swallow it. Within one expansion an identical `$path` binds one
numbered parameter, as section 9 says; `fastc explain sql` shows the
spliced text with its slots. The statement is then described against
the block's database like any other, so an unknown column is an error at
the `@{…}`, with the note "the statement includes predicate `x` (line
N)"; a predicate's database must be the block's. `fastc symbols` lists
predicates (`predicates` in `fastc.symbols.v1`: name, line, parameters,
database); the VS Code grammar embeds SQL in a predicate's body and
highlights `@{…}` as Fastc.

Where DB4 departs from or adds to section 9, and why:

- **A predicate is local to its module; `export predicate` is
  refused.** Section 9 ties a predicate to its module's database but
  says nothing of other modules. Exporting one would make a module's
  SQL depend on another module's columns and database without either
  saying so; a module that needs the condition declares its own. It
  can be allowed later without breaking a program.
- **`$(…)` values in a body are checked where it is spliced**, since
  their types come from the parameters' arguments there; an unused
  predicate gets the declaration checks only, as an unused function
  is allowed. A diagnostic that a later splice of the same predicate
  would repeat is reported once.
- **The parenthesis and `;` check** is what makes "precedence kept"
  hold for every body, not only well-written ones: without it,
  `a = 1) OR (b = 2` would turn `x AND @{p()}` into `x AND (a = 1) OR
  (b = 2)`.
- Not in DB4: predicates over a `table` record's columns (DB6), and a
  predicate's own diagnostic code; its errors use the block codes
  (`sql.syntax`, `sql.unknown_column`, `sql.database`, …).

Tests: goldens `sql_predicates` (precedence kept, arguments once and in
order, a reused slot, nesting, a `$(…)` value, a trailing `--`
comment), `err_sql_predicates` (13 refusals when checking) and
`err_sql_predicate_syntax` (6 when parsing);
`crates/cli/tests/databases.rs`'s
`predicates_resolve_columns_where_they_are_spliced` (an unknown column
with a schema, a predicate of another database, several databases and
none named); unit tests for the scan, the lexer and `fastc symbols`.

**DB5 (2026-12-15, unreleased).** `transaction [read | serializable]
HANDLE as NAME { … }` is a primary expression: the word `transaction`
followed by a name, outside the head of `if`, `while`, `for` and
`match` at the head's own nesting (so `transaction(db, f)` is still a
call and `transaction = 3` a binding). `read` and `serializable` are a
mode only when another name, not `as`, follows them, so a handle may be
called `read`. The handle is a name or a field path (`app.db`). The
Fastc parser port does the same; `tests/self-host/parser/transactions.frag`
compares both, the three parse errors included. The formatter is
token-based and needed no change.

The checker writes the block as a new fallible expression,
`Fallible { body, value }`, of type `T fails E`:

```
let _tx = tx_begin(db, kind)?      # kind: 0 write, 1 read, 2 serializable
let tx = tx_handle(_tx)
…the body…
let _tx_value = the last line      # when the block has a value
tx_commit(_tx)?
```

A `?` or `fail` inside the body goes to the end of the innermost
fallible block, not out of the function; the C emitter jumps there,
releasing what the body holds, and `_tx`'s drop rolls the transaction
back unless the commit kept it. The block's errors are inferred as a
lambda's are: an open set the body's `?`, `fail` and catches add to,
always with `SqlError`. Where the block's value is used, its errors
pass on, as with `?`; `catch` after it handles them instead. The
liveness model (`ownership/lower.rs`) and the linear check of owned
blocks follow the same edges: a failure inside the block leads to what
follows the block, so a value read only by a `catch` handler after it
stays live, and a block of memory made inside it must be freed before
the failure. std.sqlite's `tx_begin`, `tx_handle` and `tx_commit` are
`builtin` functions, and its `transaction` function is rewritten on
them, so both forms share one runtime.

The runtime (`std/sqlite.c`) keeps, per connection, the open block's
depth, an owner token per depth, whether it is aborted and the first
failure's message. `tx_begin` runs `BEGIN IMMEDIATE`, or `BEGIN
DEFERRED` with `PRAGMA query_only = 1` for `read`, at depth 0, and
`SAVEPOINT fastc_N` inside a block; commit runs `COMMIT` or `RELEASE`,
and the guard's drop `ROLLBACK`, or `ROLLBACK TO` then `RELEASE`
(the statements `fastc_data`'s SQLite engine lists). Every statement
checks its handle's owner token first: a handle whose token isn't the
innermost open one fails with `InTransaction`, and an authorizer
installed by `open` refuses transaction statements written by the
program while a block is open (`InTransaction`). A failure inside a
block marks it aborted, and its commit then rolls back and fails with
`TransactionAborted(first:)`.

Refused when compiling (each help names its code):

| Code | Refused |
| --- | --- |
| `transaction.early_exit` | `return`, `break` or `continue` leaving the block; `?` on an optional inside it |
| `transaction.outer_handle` | the handle's root name, or a path through the same fields, used inside the block; `app.name` beside `app.db` is allowed |
| `transaction.escape` | the handle, or a value holding it, assigned or stored in a variable declared before the block, given to a `mut` parameter that is such a variable, captured by a function value, raised, or given as the block's value; every binding declared inside the block whose type can hold a `Db` (by `=`, a pattern, `if let`, a `for` variable, a `catch` binding or a lambda's parameter) counts as holding the handle (`err_sql_transaction_escapes.fc`) |
| `transaction.suspends` | a call inside the block that may suspend, one that can reach std.time's `sleep` (ADR 0107): while it waits the transaction holds the connection, and every other task using it fails with `InTransaction` (`err_sql_transaction_suspends.fc`) |
| `transaction.caught_statement` | `catch` inside a block on what can fail with `SqlError`, unless it is a nested block |
| `transaction.read_only` | a `sql` block that inserts, updates or deletes, written inside a `read` block |

A redundant `?` after a block is refused too ("a `transaction` block
passes its errors on by itself"). Each statement written inside a block
records its kind in `Statement.transaction`.

Where DB5 departs from or adds to section 8, and why:

- **SQLite gives no `SerializationFailure`, `Deadlock` or
  `CommitUnknown`.** With one writer and a local file, a transaction
  never loses a serialization race and a commit's outcome is always
  known. They arrive with PostgreSQL (ADR 0084); `retryable(e)` is true
  for `Busy` now.
- **Aliases are refused when running, not compiling.** The handle's own
  name and any path through the same fields are refused when compiling;
  another binding holding the same connection (`alias = db`) or one
  reached through a call is refused by the owner token with
  `InTransaction`, because ADR 0067's alias facts are per function and
  don't follow a connection through records built elsewhere.
- **Only engine errors abort a block.** A program's own `fail` inside a
  nested block rolls back to its savepoint and leaves the outer block
  usable; only a failed statement marks the connection aborted, as
  PostgreSQL does.
- **The read-only check when compiling is lexical.** A `sql` block that
  writes, written inside a `read` block, is refused even if it is run
  on another database's connection; one written elsewhere and run
  through the handle is refused by `PRAGMA query_only` when running
  (`ReadOnly`).
- **A block caught on a line of its own is a statement**, so its last
  line is no value: `transaction db as tx { tx.run(…)? } catch e => …`
  needs no fallback value.
- Not in DB5: `retry` (ADR 0085), pooled connections (ADR 0084), and
  closing the connection in a block, which std.sqlite can't do (a
  connection is closed when its last handle is dropped).

Tests: goldens `sql_transactions` (commit, rollback by `fail` and by a
failed statement, a value, a savepoint undone by a caught failure,
`TransactionAborted` after a helper caught a failure, `InTransaction`
through an alias and through `COMMIT`, `ReadOnly` through a `read`
block, a failed statement in a nested block undone alone) and `err_sql_transactions` (10 refusals); the recipe `transfer`
(an idempotency key with `claim`, two tests); the VS Code grammar test
`transaction.test.js`; and the self-host parser cases.

**DB6 (2026-12-15, unreleased).** `type Book(…) table books` follows a
record's fields like `sealed`; `table` is a word only there, followed by
a name, in the Rust parser and its Fastc port. The checker reads the
table from the schema database (an engine-neutral `TableDescription`:
each column's declared type, `NOT NULL`, place in the key, `DEFAULT`,
generated, and whether the engine assigns it) and refuses: a sum type
or generic record; no schema; no such table (a view included); no
primary key; a key of several columns; a key that may be `NULL`; a
field that isn't a column; a field whose column's enforced type it
can't be read as or written from; and a record without the key as a
field. Each key operation is a `sql` block the compiler writes and
runs through the existing paths, so binding, description, decoding and
`explain sql` are a block's:

| Call | Statement | Run as | Gives |
| --- | --- | --- | --- |
| `db.get[Book](id)` | `SELECT` the fields `WHERE` key `= $id` | `maybe` | `Book?` |
| `db.require[Book](id)` | the same | `one` | `Book`, `NoRow` when absent |
| `db.insert[Book](title:, …)` | `INSERT … RETURNING` the key | `one` | the key |
| `db.update[Book](id, title:)` | `UPDATE … SET` the fields named `WHERE` key | changed rows | whether a row had the key |
| `db.delete[Book](id)` | `DELETE … WHERE` key | changed rows | whether a row had the key |

Refused when compiling, with codes in the help: an update naming no
field (`sql.empty_update`), the key (`sql.key_column`) or a generated
column (`sql.generated_column`, in `insert` too); a field named twice or
not in the record; an `insert` leaving out a column it must give
(`sql.missing_column`); arguments in the wrong form; a value of the
wrong type for its field or key; a type argument that isn't a `table`
record (`sql.table`); and, through the block's own check, an `insert`,
`update` or `delete` written inside a `read` transaction block. `explain
sql` names each (`run as insert`), and `fastc symbols --json` gives a
`table` record's `table: {database, name, key}`.

Where DB6 departs from or adds to section 10, and why:

- **A `table` record needs its database's schema.** Without migrations
  the compiler can't know the key, the generated columns or the
  defaults, so it refuses the record rather than guess.
- **A nullable column without a `DEFAULT` is named in `insert`**, as
  `note: none`: leaving it out would write `NULL` without the program
  saying so. Columns with a `DEFAULT`, generated columns and SQLite's
  `INTEGER PRIMARY KEY` may be left out.
- **`insert` uses `RETURNING`,** so a program using it needs SQLite
  3.35, which `explain sql` and the database's minimum show; a key the
  engine assigns comes back the same way as one the program gives, and
  PostgreSQL has the same clause.
- **`update` evaluates its key first,** as written, although the key is
  bound after the fields in the statement.
- **Names are always quoted** in the statements the compiler writes, so
  a column called `order` or `group` works.
- Not in DB6: composite keys (refused, as section 10 planned), the
  predicates over a record's columns mentioned in DB4's notes, and an
  embedded recipe: recipes are single files, without the migrations a
  `table` record needs, so DB6's examples are its tests.

Tests: `crates/cli/tests/table_records.rs` (the five operations; two
connections updating different fields of one row both keeping their
change, DB6's acceptance; the key evaluated first; operations in
transaction blocks; `explain sql`; 8 refused declarations, 15 refused
calls and the record without a schema); the VS Code grammar test
`tables.test.js`; and the self-host parser cases `tables.frag`.

## Open questions

1. **`IN` lists in SQLite:** `json_each($(json.encode(ids)))`, or refuse.
   PostgreSQL binds arrays (`= ANY($ids)`), so this is SQLite only.
2. **Dynamic `ORDER BY`:** choosing among whole blocks for now.
3. **`STRICT`:** warn for non-`STRICT` tables, or only list them as
   unknown?
4. **Vendored SQLite in applications** (section 7): adopt it if DB0's
   size measurements allow.

## Revision 1 (2026-12-14, after the owner's first review)

Accepted:

- the three levels of knowledge;
- connection identity for transactions;
- `@{…}` with arguments evaluated once;
- checked numeric and text rules;
- updates naming their fields;
- statement numbers with a budget;
- the closed-off schema database;
- migration locking, checksums and `fastc db`;
- `rows`;
- `transaction read`;
- DB0 baselines.

Changed from the review:

- early exits from a transaction are refused, not rolled back;
- SQLite in the compiler is measured against a bound first;
- `rows` is for `for` loops only.

Corrected from the first draft:

- the claim that the checker never asks for `T?` less than needed;
- the claim that writes through an alias inside a transaction deadlock.

## Revision 2 (2026-12-14, after the owner's second and third reviews)

Clarified from the second review:

- how statements are described without a syntax tree (section 7: the
  engine's description plus a conservative shape analysis, never a full
  parser);
- what is claimed without a schema (section 7);
- `Sql` values owning their bound values, captured when evaluated, with
  no value made for blocks run straight away (section 5);
- read-only enforced by the engine (`query_only`, `READ ONLY`), with no
  application database functions (section 8);
- schema drift fingerprints in `require_schema` (section 12);
- statement count and memory budgets, with re-entrant statements counted
  (section 11);
- duplicate, extra and missing columns refused, and defaults no longer
  filling missing columns (section 6);
- generated, key and empty updates refused, and nullable primary keys
  refused (section 10);
- the closed-off compile-time SQLite: only the `memdb` VFS, no
  application functions, limits (section 7);
- compile-time and run-time engine versions (section 7).

From the third review, PostgreSQL is the production target from DB0:

- a language layer and engines (section 1);
- named databases (section 2);
- no lowest common denominator;
- each engine's own type table;
- isolation levels;
- aborted transactions, with caught statements needing a savepoint;
- retryable and uncertain-commit errors, never retried automatically;
- connection pinning;
- the engine interface written and stubbed for PostgreSQL in DB0.

The driver, types, catalogue, pooling, security and benchmarks are in
[ADR 0084](0084-postgresql.md).

From the fourth review (the long-term direction):

- the Native Data IR as the one representation (section 1a);
- advisory performance findings (section 13);
- `schema_policy` (section 12).

The rest is in separate ADRs:

- effects and retry (0085);
- decimal (0086);
- concurrency (0087);
- schema contracts (0088);
- columnar results (0089).

Not adopted:

- **A `batch` keyword for pipelining.** ADR 0084 measures pipelining
  first, and ADR 0087's suspension may give it without syntax.
- **Retry without proof.** ADR 0085 allows `retry` only where effects
  are proven.

## Revision 3 (2026-12-14, after the owner's fourth review)

- **The direction is accepted.** The remaining correctness points are
  acceptance tests in the companion ADRs' revisions, not a redesign:
  - 0084: bounded libpq results, statement slots cleared by
    `DISCARD ALL`, cancellation over TLS and its races;
  - 0085: server volatility isn't proof, four separate properties, and
    outside mutation refusing `retry`;
  - 0086: a consistent multiplication rule, wide intermediates, negative
    rounding, hashing, out-of-range values;
  - 0087: no automatic pipelining;
  - 0088: views, row-level security, collations, extensions and
    constraint changes;
  - 0089: an Arrow layout investigation.
- **An early PostgreSQL slice.** PostgreSQL connectivity doesn't wait
  for every SQLite slice. After DB2, PG1 (libpq, text format, `one`,
  `maybe`, `all`, `run`) runs against the same engine interface as a
  vertical slice. It is meant to expose mistakes in that interface while
  they are cheap to fix. DB0 therefore stubs the PostgreSQL engine with
  enough detail to compile against.

## Revision 4 (2026-12-15, the engine seam, DB-E)

Proposed after `docs/research/data-foundation-review.md` (items C1 to
C20). The language layer reaches an engine only through
`fastc_data::Engine` and a schema object the engine builds; the checker
never names an engine.

### Implemented

| Item | Change | Test |
| --- | --- | --- |
| C1 | The checker takes a block's, a predicate's and a value's engine from its database (`Databases::engine_of`): parameters, bindings, refusals and scanning. No `engine("sqlite")` is left in `crates/check` | `crates/check/tests/engine_seam.rs`: a PostgreSQL `main`, set directly because the manifest still refuses it (ADR 0084), gets `$1`/`$2` text, PostgreSQL's `SET SESSION` refusal and its native-parameter refusal |
| C2 | `trait Schema` (`describe`, `table`, `column`); `Engine::build_schema(migrations, minimum)` builds it and the fingerprint; `Database.schema` is `Option<Mutex<Box<dyn Schema>>>`. SQLite's closed-off schema database implements it; PostgreSQL returns none, since its schema comes from the catalogue lock (PG5). The fingerprint query moved to `sqlite_schema.rs` | `crates/data/tests/engines.rs`, `schemas_are_built_by_their_engine` |
| C4 | `Engine::features(text)` gives the versioned features a statement or migration uses; `project::build` and the checker call it, not `shape::sqlite_features` | the DB3 tests in `crates/cli/tests/databases.rs` |
| C14 | `fastc explain sql --json` gives each database's `engine`, and each statement's `engine`, `effect` and `transaction` (`write`, `read`, `serializable` or null). Additive within `fastc.explain.sql.v1` | `explain_sql_gives_levels_and_minimum` |
| C15 | Messages name `engine.title()`: "SQLite refuses this statement", "which SQLite doesn't bind", the feature-version error; `Engine::library_version` gives the checking library's version for the syntax help | existing message tests, unchanged text |
| C16 | A statement's effect is the engine's description (`read_only`), else its leading words: `Read`, `Write` or `Unknown` (it was `Unknown` for every statement that isn't a `SELECT`) | as C14 |
| C19 | Refusing `BEGIN` in SQLite points to `transaction db as tx { … }`, not std.sqlite's removed function form | `crates/data` unit tests |
| C20 | `DataType::name` prints `byte` for the unsigned 8-bit integer, not `u8`, and "a 32-bit float" for ADR 0064's `f32`, which Fastc doesn't spell yet | `types_are_named_as_fastc_writes_them` |
| C9 | A test reads `std/sqlite.c` and requires every statement of `Engine::transaction` and `savepoint` among its literals, so the C runtime and the engine can't drift | `std_sqlite_runs_the_engines_transaction_statements` |

`Engine::describe` without a schema is now the engine's own: SQLite
prepares on an empty database (syntax checked, names unresolved), as
`Database::describe` already did; PostgreSQL still answers
`NotAvailable`.

### Deferred, with reasons

- **C3, column facts as SQLite storage classes.** `levels` still
  computes the three levels from SQLite's classes and affinity. Only
  SQLite reaches the checker, so a neutral fact type would have one
  implementation and no test that it fits PostgreSQL's catalogue types
  (`int4`, `numeric(20,4)`). It is designed with PG1, whose catalogue
  lock is its second implementation and its acceptance test; `Class`
  then stays inside the SQLite engine.
- **C8, the transaction handle**, follows C5.

### Decisions (C5 to C7), accepted by the owner on 2026-12-15

The owner accepted each recommendation. 1 and 2 are implemented (see
*std.sql* below); 3 is the slice order.

1. **Where `Sql` and its values live (C5, C6).** (a) A neutral
   `std.sql` holds `Sql` and an engine-neutral value representation;
   each engine's std module (`std.sqlite`, later `std.postgres`)
   provides the run, decode and transaction builtins, which the checker
   picks by the handle's type. (b) Each engine keeps its own `Sql`
   type, and a block's type depends on its database's engine.
   *Recommendation: (a).* One `sql { }` meaning, one `predicate`
   meaning, and the per-engine part is the runtime ABI ADR 0083 §1a
   already describes (statement numbers and slot values).
2. **The error type (C7).** (a) One neutral `SqlError`, with the kinds
   of §8 (`Busy`, `Constraint`, `SerializationFailure`, `Deadlock`,
   `CommitUnknown`, …) and `Engine(code, message)` for the rest,
   classified by `Engine::classify`. (b) One error type per engine
   (`SqlError`, `PgError`), as ADR 0084 §1 writes. *Recommendation:
   (a)*, so a function written against `sql { }` and `transaction`
   keeps its signature when its database's engine changes; §8's
   examples already assume it, and ADR 0084 §1 would change.
3. **Slice order.** DB-E, then PG1 as the proof that no SQLite
   assumption remains in the language layer, then DB7.

A paper check of the trait against SQL Server (no read-only
transactions) and MySQL (DDL commits implicitly) found §8's `read`
transactions and §12's transactional migrations would need per-engine
exceptions there; neither engine is planned (the review defers both).

### std.sql (decisions 1 and 2, implemented)

- **The module.** `std/sql.fc` holds `Sql`, `Value`, `SqlError`,
  `trusted`, `contains` and `retryable`, and the builtins a block is
  lowered to (`sql_block`, `param_*`, `refused*`). std.sqlite imports
  them and keeps what runs statements: `Db`, `open`, `exec`, `one`,
  `maybe`, `all`, `rows`, `run`, `query`, `last_id`, `claim`,
  `transaction`, `migrate` and `require_schema`. A program imports
  `std.sql.{Sql, SqlError}` beside `std.sqlite.{Db, open}`; importing a
  moved name from std.sqlite is refused with help naming std.sql.
- **One library.** An engine's module reads inside std.sql's opaque
  `Sql`: the std modules are one library for `sealed` and `opaque`
  (ADR 0062), so a std type is never outside std. A program sees no
  change: outside std, the rules are as before.
- **One error.** `SqlError` gains `SerializationFailure(message)` and
  `Deadlock(message)`, and `Other(code: int, message)` becomes
  `Engine(code: str, message)`, the engine's own code as text (SQLite's
  extended result code, PostgreSQL's SQLSTATE). `retryable` is true for
  `Busy`, `SerializationFailure` and `Deadlock`. `CommitUnknown` comes
  with PostgreSQL's transactions (ADR 0084 PG3), the first engine that
  can give it.
- **Tests.** Every SQL golden test, recipe and CLI test imports from
  std.sql; `std_docs` lists std.sql's exports and checks std.sqlite no
  longer has `Value`.

