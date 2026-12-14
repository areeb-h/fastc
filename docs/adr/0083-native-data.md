# ADR 0083: Native data: SQL blocks, typed rows, schema checking and transaction blocks

- **Status:** Proposed 2026-12-14. Revised the same day after the owner's
  review: see *Revision 1* at the end. Nothing here is implemented, and no
  capability exists for it yet. DB0 (baselines and semantic rules) comes
  before any code.
- **Date:** 2026-12-14
- **Builds on:**
  - ADR 0045 (`std.sqlite` and its statement cache);
  - ADR 0056 (typed conversions; section 3, rows, is accepted and not
    implemented);
  - ADR 0058 (explicit type arguments, accepted and not implemented: DB2
    implements them);
  - ADR 0062 (the `literal` type `Sql` and `trusted`);
  - ADR 0055 (named arguments);
  - ADR 0067 (aliasing and escape facts);
  - ADR 0072 (the self-hosted lexer and parser change with the Rust
    ones);
  - ADR 0082 (head-level `{`).
- **Replaces:** next-batches items 6.2 (SQL values bound by
  interpolation), 6.3 (typed rows) and, for SQL, 6.5 (long literals).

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

1. **Parameters are separated from their places.** Each `?` matches a
   wrapped value in the list below it by position. Miscounting binds the
   wrong value, and nothing says so unless the count is also wrong.
2. **Rows are `[[Value]]`.** Every query needs a decoder written by hand,
   with a `match` per column.
3. **SQL can't span lines,** and it is escaped as a Fastc string.
4. **Nothing can be reused.** The filter is written twice and can drift.
5. **Mistakes in SQL are found at run time.**

What already works and stays:

- ADR 0062 makes injection impossible by type: `Sql` accepts only string
  literals without holes, and run-time text needs
  `trusted(text, reason:)`.
- ADR 0045's connections cache up to 64 prepared statements, keyed by
  their text.

The owner's direction: SQL stays SQL, Fastc stays Fastc, and the compiler
understands the boundary between them. This is not an ORM. No query is
generated that the program didn't write, except the key-based operations
in section 9, and `fastc explain sql` lists those.

**Guiding rule.** Where the compiler can't prove something about a value
from the database, it checks it when decoding. It never assumes it and
never converts the value silently.

## Decision

### 1. `sql { … }` blocks

```fastc
books: [Book] = db.all(sql {
    SELECT id, title, author, year, genre
    FROM books
    WHERE genre = $genre AND year >= $(from - 1)
    ORDER BY id
    LIMIT $limit
})?
```

- **What it is.** `sql { … }` is an expression of type `Sql`. Its body is
  SQL, not Fastc: there are no quotes and no Fastc escapes, so
  `ESCAPE '\'` means one backslash.
- **Lexing.** The lexer reads the body in SQL mode until the `}` that
  balances the opening `{`. It tracks:
  - SQL string literals `'…'`, with `''` as an escaped quote;
  - quoted identifiers `"…"`, `` `…` `` and `[…]`;
  - `--` line comments and `/* … */` comments.

  A brace inside any of these doesn't count. An unbalanced brace outside
  them is an error naming its line.
- **Indentation.** The body keeps its line breaks. The indentation common
  to its lines is removed.
- **`sql` stays a contextual word.** std.sqlite's parameters are named
  `sql`. `sql {` starts a block wherever an expression starts, except in
  the head of `if`, `while`, `for` and `match`. There `{` belongs to the
  construct (ADR 0082), and a block in a head goes in parentheses.
- **One statement per block.** It is parsed with SQLite's parser when
  compiling (section 6), so a syntax error is reported at its line and
  column inside the block. `exec` keeps its several-statement form for
  setup scripts.
- **Transaction-control statements are refused** in a block: `BEGIN`,
  `COMMIT`, `END`, `ROLLBACK`, `SAVEPOINT` and `RELEASE`, with help
  naming section 7. So are `ATTACH`, `DETACH` and `VACUUM INTO`, which
  reach other files. `exec` and `trusted` text are checked for the same
  statements when they run (section 7).

### 2. Binding values: `$`

| Form | Meaning |
| --- | --- |
| `$name`, `$name.field.field` | A Fastc binding or field path, bound as a parameter |
| `$(expr)` | Any Fastc expression, bound as a parameter |

- **Evaluation.** Each `$` value is evaluated once, left to right in the
  order the values appear, before the statement runs. It is then bound
  as a numbered parameter, `?1`, `?2` and so on. A path or expression
  that appears twice is still evaluated twice, because the program wrote
  it twice; the generator may share one parameter only when it is a pure
  path.
- **SQLite's own parameter forms are refused** in a block, each with help
  naming `$x`: `?`, `?NNN`, `:name`, `@name` and a `$name` that names no
  binding in scope.
- **Why `$`.** `{x}` means "splice text" in Fastc strings, while this
  binds a value. The two have opposite security meanings, so they get
  different syntax.
- **`$` never makes text.** Only `@{…}` (section 4) splices, and only
  fixed text. Every statement's text is therefore known when compiling.

### 3. Values crossing the boundary

Binding (Fastc to SQLite):

| Fastc type | Bound as | Rule |
| --- | --- | --- |
| `int`, `i8`–`i64` | `INTEGER` | Exact |
| `u8`–`u32` | `INTEGER` | Exact |
| `u64` | `INTEGER` | Above 2⁶³−1 fails with `Range(name:, value:)`; SQLite's integers are signed 64-bit |
| `bool` | `0` or `1` | |
| `float` | `REAL` | NaN fails with `Range`: SQLite would store `NULL` and the value would be lost. ±infinity are stored |
| `str` | `TEXT` | Bound with its byte length, so an embedded NUL is kept |
| `[byte]` | `BLOB` | Bound with its length; an empty array is an empty blob, not `NULL` |
| `T?` | `NULL` when `none`, else as `T` | |
| `Secret[T]` | refused | Help: `$(x.reveal())`. Storing a secret is shown in the code |
| records, sum types, arrays, maps | refused | Help: a field, `json.encode`, or section 11's `IN` |

Decoding (SQLite to Fastc) checks the value's storage class on every read.
It never uses SQLite's conversions (`sqlite3_column_int64` on `TEXT`
parses it).

| Target | Accepts | Otherwise |
| --- | --- | --- |
| `int`, sized integers | `INTEGER` within the type's range | `Column(name:, message:)` naming the column, the value and the type: `risk_score = 300` into `u8` fails, never truncates |
| `bool` | `INTEGER` 0 or 1 | `Column` |
| `float` | `REAL`; `INTEGER` when exactly representable (\|v\| ≤ 2⁵³) | `Column` |
| `str` | `TEXT` that is valid UTF-8 | `Column`: SQLite doesn't check UTF-8 |
| `[byte]` | `BLOB` | `Column` |
| `T?` | `NULL` as `none`, else as `T` | |
| non-optional `T` | not `NULL` | `Column(name:, message: "is NULL")` |

The guide recommends `STRICT` tables for new schemas. With them, column
types are enforced by SQLite and become proven (section 6).

### 4. Composition: `predicate` and `@{…}`

```fastc
predicate matching(s: Search, pattern: str) {
    ($s.text = '' OR title LIKE $pattern ESCAPE '\' OR author LIKE $pattern ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
}

total: int = db.one(sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} })?
```

- **What a predicate is.**
  - A top-level declaration with typed Fastc parameters and a body that
    is one SQL expression.
  - It may be `export`ed, and it may use other predicates, but not
    recursively.
  - It isn't a value: it can't be stored, passed or built at run time.
    So the spliced text is always the declared text.
- **`@{pred(args)}` splices its text in parentheses,** so `a OR b` after
  `x AND` stays `x AND (a OR b)`. Binding with `$` and splicing with
  `@{…}` are different operations, so they look different. `@{` is not
  an SQLite parameter form, unlike `@name`.
- **Arguments are evaluated once,** left to right, at the place of the
  `@{…}`, however often the body uses them. A parameter used twice
  binds one numbered parameter twice (`?3 … ?3`).
- **Column names resolve where the predicate is used.** With a schema,
  an unknown column is an error at the `@{…}`, noting the predicate's
  line.

### 5. Typed results and streaming

```fastc
count: int = db.one(sql { SELECT count(*) FROM books })?
book: Book? = db.maybe(sql { SELECT * FROM books WHERE id = $id })?
books: [Book] = db.all(sql { SELECT * FROM books ORDER BY id })?
changed = db.run(sql { UPDATE books SET title = $title WHERE id = $id })?

for entry in db.rows[Entry](sql { SELECT * FROM ledger WHERE day >= $from ORDER BY id })? {
    export(entry)?
}
```

- **`one`, `maybe`, `all` and `run`.**
  - `one` gives exactly one row: none fails with `NoRow`, more than one
    with `TooManyRows`.
  - `maybe` gives an optional and fails on more than one row.
  - `all` gives an array.
  - `run` gives the number of rows changed.
- **The target type picks the decoding.** The target is where the result
  goes (an annotated binding, return type, parameter or field), or an
  explicit type argument, `db.all[Book](…)`. DB2 implements ADR 0058's
  explicit type arguments for this.
- **Columns match fields by name.**
  - A one-column result can decode into a scalar.
  - A field with a default may be missing from the result.
  - Each column follows section 3.
- **`rows` streams.** It may appear only as the iterable of a `for`,
  never bound to a name. So the cursor can't outlive the loop, the
  connection or the statement.
  - The `?` after `rows(…)` covers preparing and every step.
  - A step or decode failure leaves the loop and passes the error on.
  - The statement is reset on every exit from the loop: normal end,
    `break`, `return`, failure, panic.
  - Rows are decoded one at a time, into the loop variable, with no
    array.
- **Writes during a `rows` loop.** While the loop runs, writing through
  the same connection fails with `CursorOpen`: SQLite leaves the cursor's
  results undefined when its tables change under it. The checker refuses
  this where the facts show the connection (section 7's identity rule),
  and the connection's state refuses it otherwise. Reading is allowed.
- **No `Value` in between.** Column indexes are resolved by name once per
  prepared statement and kept with it. Each row is read straight into the
  fields.
- **The old API stays.** `query(db, sql, [Value])` remains for
  statements built at run time with `trusted`.

### 6. The schema is the migrations; three levels of knowledge

- **Where the schema lives.** A project declares its migrations in
  `fastc.toml`:

  ```toml
  [database]
  migrations = "migrations"     # migrations/0001_books.sql, 0002_isbn.sql, …
  ```

  The files are plain SQL, applied in the order of their leading numbers.
  Duplicate or missing numbers are errors. They are the schema; Fastc
  source doesn't restate it.
- **What `fastc check` (and every build) does.**
  1. Apply the migrations to an in-memory SQLite inside the compiler.
  2. Prepare each statement against the result, with placeholders for
     `$` values and predicates spliced in.
  3. Classify every result column and every bound value at one of three
     levels:

  | Level | Meaning | Compiler |
  | --- | --- | --- |
  | **Proven** | The type, or that it is not `NULL`, holds for every row | Accepts; the decoder still checks (a corrupt file is possible), at no extra cost |
  | **Incompatible** | The column can never fit the target | Error at the column, when compiling |
  | **Unknown** | Neither can be shown | Accepts; the decoder checks every row, failing with `Column`. `fastc explain sql` lists each unknown column and why |

- **Proven types** come only from:
  - a column of a `STRICT` table, or an `INTEGER PRIMARY KEY`, read
    directly;
  - a small table of SQL forms with fixed result types:
    - `count(…)` is a non-null integer;
    - `length(…)`, `typeof(…)` and `quote(…)` have fixed types;
    - `CAST(x AS INTEGER)` and similar casts have the type cast to.

  Any other expression, `CASE` included, is unknown.
- **Incompatible** needs proof of the opposite: a proven `INTEGER`
  column into `str`, `count(*)` into `str`, or a result with fewer
  columns than the record's fields without defaults.
- **Proven not-null** needs all of:
  1. The column is a direct reference to a `NOT NULL` column, or an
     `INTEGER PRIMARY KEY`, found with `sqlite3_column_origin_name` and
     `sqlite3_table_column_metadata`.
  2. The statement has no `LEFT`, `RIGHT` or `FULL` join, no compound
     (`UNION` …) and no subquery in its `FROM` clause. These come from
     the compiler's own walk of the statement's syntax, since the origin
     metadata can't see the nullable side of an outer join.
  3. It is not inside an expression.

  Otherwise it is unknown, and decoding into a non-optional checks
  every row.
- **Bound values** are compared with the column they meet, where the
  statement shows it (`col = $x`, `INSERT … (col) VALUES ($x)`). Against
  a proven type of a different kind it is an error, with help showing
  the conversion. Otherwise it is unknown and accepted.
- **Compile-time safety: the schema database is closed off.** Migrations
  are code from the project, and compiling must not let them reach
  anything else. The compiler's SQLite is built with
  `SQLITE_OMIT_LOAD_EXTENSION` and run on a memory database with:
  - an authorizer refusing `ATTACH`, `DETACH`, `PRAGMA`s other than a
    fixed list, and `VACUUM`;
  - `SQLITE_LIMIT_ATTACHED` 0;
  - `SQLITE_DBCONFIG_DEFENSIVE` on and `trusted_schema` off;
  - a heap limit (`sqlite3_hard_heap_limit64`, 256 MiB);
  - a progress handler stopping a migration or prepare after 10 seconds,
    reported as an error naming the file.

  The checker never opens a file or a network connection. The migration
  files join the build's cache key.
- **Without `[database]`,** statements are still parsed for syntax, and
  every column is unknown.

### 7. Transactions

```fastc
fn transfer(db: Db, t: Transfer) fails TransferError | SqlError {
    transaction db as tx {
        source: Account = tx.one(sql { SELECT * FROM accounts WHERE id = $t.from })?
        if source.balance < t.amount {
            fail InsufficientFunds
        }
        tx.run(sql { UPDATE accounts SET balance = balance - $t.amount WHERE id = $t.from })?
        tx.run(sql { UPDATE accounts SET balance = balance + $t.amount WHERE id = $t.to })?
    }
}

page: BookPage = transaction read db as tx {
    total: int = tx.one(sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} })?
    books: [Book] = tx.all(sql { … })?
    page_of(books, s.limit, total)
}
```

**Forms.**

- `transaction db as tx { … }` writes: it starts with `BEGIN IMMEDIATE`,
  so it takes the write lock first.
- `transaction read db as tx { … }` reads: it starts with
  `BEGIN DEFERRED`. Every statement in it must be read-only, checked
  with `sqlite3_stmt_readonly` when compiling and again when running. It
  gives the block one consistent snapshot: in WAL mode by design, and in
  rollback-journal mode by holding the shared lock to its end.
- Both are expressions; their value is the block's value.

**Exits.**

| Leaving the block by | Result |
| --- | --- |
| Reaching its end, with or without a value | Commit. A failed commit is followed by `ROLLBACK`, and the `SqlError` passes on |
| `fail`, or `?` passing an error | Rollback, then the error passes on |
| `return`, `break`, `continue` | **Refused when compiling** |
| Panic | No commit. The process ends, and SQLite's journal undoes the transaction when the file is next opened |

Why early jumps are refused instead of given a meaning:

- **Committing on `return`** keeps half of the work. In the transfer, a
  `return` after the debit would keep the debit without the credit.
- **Rolling back on `return`** loses work that the function then reports
  as done: `id = tx.insert…; return id` would return an id that doesn't
  exist.

Either default is wrong somewhere, silently. Refusing makes the writer say
what they mean: a value from the block, or `fail`. Jumps that stay inside
the block, such as a `break` in a loop inside it, are ordinary.

**Nested transactions.** `transaction tx as inner { … }` runs
`SAVEPOINT fastc_N`, then `RELEASE fastc_N` on commit. On failure it runs
`ROLLBACK TO fastc_N; RELEASE fastc_N`, so the savepoint never outlives
its block. `read` inside a write transaction is allowed; a write inside
`read` is refused.

**The handle is the connection's only user.**

- **Each connection has an identity and a state in the runtime:**
  - whether a managed transaction is open, its depth and the token of
    the handle that owns it;
  - whether a `rows` cursor is open.
- **`tx` is a `Db` for the same connection, carrying its token.** So
  helpers taking `db: Db` work inside.
- **When compiling, the checker refuses** (with ADR 0067's aliasing and
  escape facts):
  - using `db`, or any binding the facts show may alias its connection,
    inside the block. That includes copies such as `other = db` and
    fields holding it;
  - `tx` escaping the block: returned, stored in a record or collection,
    captured by a function value, or given to `serve`-style deferred
    work;
  - dropping or closing the connection in the block.
- **When running, every statement on a connection with an open managed
  transaction must come through the owning handle's token.** Any other
  use fails with `InTransaction`, and the transaction is untouched. This
  catches aliases the facts can't see, such as two parameters for one
  connection.
- **Manual transaction statements on a connection in a managed
  transaction fail with `InTransaction`,** before they run: `BEGIN`,
  `COMMIT`, `ROLLBACK`, `SAVEPOINT` and `RELEASE` through `exec` or
  `trusted`. In blocks they are refused when compiling (section 1).
- **No concurrency question arises.** A Fastc process runs one thread
  (workers are processes, each with its own connections), so two uses of
  one connection can't be concurrent. If threads arrive, this rule is
  revisited with them.

`std.sqlite.transaction(db, body)` stays, so existing code compiles. Its
closure can't `return` from the caller, so the problem above doesn't
arise. The guide moves to the block.

### 8. Migrations at run time and the `fastc db` command

- **The migrations are built into the program.** Two calls use them:
  - `db.migrate()?` applies the missing ones;
  - `db.require_schema()?` only checks, and fails with
    `SchemaMismatch(applied:, expected:)` unless the database is exactly
    at the program's version.

  A server should call `require_schema` and migrate as a separate
  deployment step. The guide says so.
- **Each migration:**
  - runs in its own `BEGIN EXCLUSIVE` transaction, so two processes
    starting together apply it once (the second sees it done);
  - is recorded in `fastc_migrations(version, name, sha256, applied_at)`
    in the same transaction.
- **Refused, by name:**
  - an applied migration whose file has since changed (its checksum);
  - a database with migrations the program doesn't have (an older
    program against a newer schema).
- **Destructive migrations are marked.** `fastc check` refuses
  `DROP TABLE`, `DROP COLUMN` and a table rebuild in a migration unless
  the file says `-- fastc: destructive (reason)`. The point is to make
  the decision visible in review.
- **The `fastc db` command:**
  - `fastc db status FILE.db` lists applied and pending migrations;
  - `fastc db validate` checks the migration files;
  - `fastc db migrate FILE.db` applies them, as `db.migrate()` would;
  - `fastc db schema` prints the schema the checker uses.

### 9. Records bound to tables, and the key operations

```fastc
type Book(id: int, title: str, author: str, year: int, genre: str) table books

book: Book? = db.get[Book](id)?
book: Book = db.require[Book](id)?               # fails NoRow
id = db.insert[Book](title:, author:, year:, genre:)?
found: bool = db.update[Book](id, title: "The Republic, revised")?
found: bool = db.delete[Book](id)?
```

- **`table books` is a clause on a record, not a schema.** With a schema,
  the checker verifies the fields against the table: names, types (with
  section 6's levels) and nullability. Without one, `table` is refused.
- **The operations:**
  - `get` gives an optional, and `require` fails with `NoRow`.
  - `insert` takes the fields minus the generated ones (an
    `INTEGER PRIMARY KEY`, or a column with a `DEFAULT` the call leaves
    out) and returns the key.
  - `update` sets **only the fields named in the call**, so two requests
    changing different fields don't overwrite each other. It returns
    whether a row had the key.
  - `delete` returns whether a row had the key.
- **A full-record update isn't offered.** It writes back fields the
  program never changed, so it loses concurrent updates.
- **Keys.** DB6 handles tables whose primary key is one column. The
  key's form in the API (`id` as one value) is chosen so that a record
  key, `db.get[Line]((order:, line:))`, can follow without changing it.
- **Nothing else is generated.** There are no relations, no lazy loading
  and no query building. `fastc explain sql` prints each operation's
  statement.

### 10. Statements: identifiers, slots and a budget

- **Statement identifiers.** The compiler numbers every distinct
  statement in the program, including each key operation. The
  generated code passes the number, not text.
- **Slots.**
  - Each connection has a slot per statement, prepared at first use with
    `sqlite3_prepare_v3(SQLITE_PREPARE_PERSISTENT)` and reused directly.
  - After each use the statement is reset and its bindings cleared, on
    every path, failure included.
  - SQLite re-prepares a statement itself when the schema changes.
  - Closing the connection finalizes every slot.
- **Budget.** At most 128 prepared statements per connection by default
  (`[database] statements`), with the least recently used idle one
  finalized past it. A program with 1,000 statements and 32 connections
  therefore holds at most 4,096 statements, not 32,000.
- **Reentrancy.** A slot in use, such as a `rows` loop whose body runs
  the same statement, is not reused. A second statement is prepared for
  the inner use and finalized after it.
- **Run-time text** (`trusted`) keeps ADR 0045's cache keyed by text.
- **Prove the speed first.** DB0 measures today's 64-entry text cache. If
  the slots aren't measurably faster in DB7, the text cache stays and
  this section is withdrawn.

### 11. Tools

- **`fastc explain sql FILE [--json]`** prints, for each statement:
  - its number and final text;
  - its numbered parameters, with their Fastc sources;
  - its result columns, with section 6's level and reason for each;
  - its target type.
- **`fastc fmt`** re-indents a block's lines and otherwise keeps them.
- **The VS Code grammar** embeds `source.sql` in `sql { … }` and
  predicate bodies, with `$…` and `@{…}` highlighted as Fastc. Snippets
  for `sql`, `predicate`, `transaction` and `rows`.
- **The self-hosted lexer and parser** (ADR 0071, 0072) learn SQL mode,
  and the comparison scripts stay identical.
- **`fastc symbols`** lists predicates and table-bound records.
- **Stable diagnostic codes:**
  - `sql.syntax`, `sql.unknown_column`, `sql.incompatible`;
  - `sql.bound_type`, `sql.parameter_form`, `sql.control_statement`;
  - `transaction.outer_handle`, `transaction.escape`,
    `transaction.early_exit`, `transaction.read_only`;
  - `migration.destructive`.
- **Every slice also updates:**
  - the guide (a "Databases" topic);
  - the recipes (books with search and paging, a transfer, a streaming
    export);
  - the mistakes list;
  - capabilities;
  - the language spec.

## Worked example

```fastc
import std.sqlite.{Db, SqlError, contains}

type Book(id: int, title: str, author: str, year: int, genre: str) table books

predicate matching(s: Search, pattern: str) {
    ($s.text = '' OR title LIKE $pattern ESCAPE '\' OR author LIKE $pattern ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
}

export fn search(db: Db, s: Search) -> BookPage fails SqlError | ApiError {
    check_search(s)?
    pattern = contains(s.text.trim())       # "%…%", with % _ \ escaped
    transaction read db as tx {
        total: int = tx.one(sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} })?
        books: [Book] = tx.all(sql {
            SELECT * FROM books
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

- **`contains(text)`** escapes `%`, `_` and `\` and adds `%` at each end,
  for use with `ESCAPE '\'`.
- **The read transaction** makes the count and the page agree under
  concurrent writes.

## Performance

- **No claims without measurements.** DB0 records baselines, and each
  slice reports before and after, with method and machine. Informal
  numbers are labelled so.
- **Baselines:**
  - `bench/http`'s `/db` route;
  - the books trial's list and search, at 1, 4 and 8 workers, with a
    multi-threaded load generator as well as `ab`;
  - allocations per request;
  - today's statement-cache hit rate;
  - a warm `fastc check` on a project with 200 statements.
- **Bounds:**
  - DB2 makes no `Value` allocation per row, counted.
  - DB3's schema check adds under 10% to a warm `fastc check`.
  - DB7's slots must beat the text cache, or are withdrawn (section 10).

## Compiler size

The schema checker needs SQLite in the compiler.

- **DB0 measures before anything ships:** SQLite's amalgamation built
  with `-Os` and the `OMIT` options for what the checker doesn't use
  (extension loading, FTS, R-tree, the shared cache, deprecated APIs),
  linked into the compiler. JSON functions stay in, for `json_each`.
- **The bound:** under 1.0 MB more installed and under 0.4 MB more
  download, today 6.93 MB and 2.83 MB. The measured figures go into the
  footprint and README with the release.
- **Over the bound:** a separately shipped, version-matched checker
  component is then designed in its own ADR.
- **Why not start with a separate component.** The compiler is one static
  binary that also builds with musl. A component loaded at run time
  brings version matching, a search path, and a mode where `fastc check`
  silently checks less. It must earn that cost, not be the default.
- **Using the system's SQLite is rejected.** The checker's verdict would
  depend on the machine's SQLite version.

## Rejected alternatives

- **String literals with `{x}` holes bound as parameters** (the first
  proposal, next-batches 6.2). It looks like interpolation, which splices
  text.
- **`$pred(…)` for composition** (this ADR's first draft). It uses one
  symbol for binding and splicing, which are different operations.
- **`@pred(…)`.** `@name` is an SQLite parameter.
- **A `query` declaration.** A function whose body is `db.one(sql { … })`
  says the same thing.
- **`table Book { … }` declarations as the schema.** They restate
  `CREATE TABLE` and need a migration system that diffs declarations.
- **An ORM or query builder.** It hides the SQL; ADR 0056 rejected it.
- **Checking against a live database when compiling** (sqlx). That isn't
  hermetic.
- **Committing, or rolling back, on `return` from a transaction.** Each
  is wrong somewhere, silently (section 7).
- **Full-record `update`.** It loses concurrent updates.
- **Trusting SQLite's declared column types without `STRICT`.** A
  non-`STRICT` column can hold any type.
- **A cursor value that can be stored** (`rows = db.rows(…)`). It could
  outlive the loop that needs it, and a write in between invalidates it.
  Only the `for` form is offered until a case needs more.

## Consequences

- **SQL is checked like the rest of the program** wherever it can be
  proven, and checked on every row where it can't. A typo in a column
  name is a compile error at its column.
- **Syntax:** `sql` gains a meaning before `{`, `$` and `@{` gain
  meanings inside blocks, and `transaction`, `read` (after
  `transaction`), `predicate` and `table` (after a record) are
  contextual. Existing programs keep their meaning.
- **Two ways to run SQL remain:** blocks, and `query` with `trusted`
  text for SQL built at run time.
- **PostgreSQL (SL11)** would reuse the syntax, with `$1`, `$2` written
  for parameters. Its schema check needs its own parser and is out of
  scope.

## Slices and acceptance criteria

Every slice:

- lands with positive, negative and ambiguity tests;
- passes goldens under GCC and Clang, with the sanitizers;
- keeps the self-hosted lexer and parser identical;
- updates the guide, recipes, capabilities, grammar and mistakes list;
- reports measurements against DB0.

| Slice | What | Acceptance |
| --- | --- | --- |
| DB0 | Baselines; SQLite in the compiler measured; this ADR's semantic rules turned into a test list | Numbers recorded with method; the size within section *Compiler size*'s bound, or the component ADR written |
| DB1 | `sql { … }`; `$name`, `$a.b` and `$(e)` evaluated once, left to right; refused parameter, control and file statements; the binding rules of section 3 (`u64` range, NaN, `Secret`); `one`, `maybe`, `all` and `run` | The books trial rewritten without `Value` lists; a test for each refused form; NaN and `u64` range tested |
| DB2 | Explicit type arguments (ADR 0058); decoding by name with every check of section 3; `rows` loops with reset on every exit and `CursorOpen`; `contains` | No `Value` allocation per row, counted; `300` into `u8`, invalid UTF-8, `NULL` into non-optional and `REAL` into `int` each fail naming the column; a `rows` loop left by each exit releases its statement (sanitizers) |
| DB3 | `[database]`; the closed-off schema database; the three levels; `fastc explain sql`; `db.migrate()`, `require_schema()`, checksums, exclusive migration, refused newer schema, destructive marking; `fastc db` | An outer join's column is unknown, never proven; a migration that tries `ATTACH`, `load_extension` or an endless recursive query fails within the limits; two processes migrating at once apply each migration once |
| DB4 | `predicate` and `@{…}`, arguments evaluated once | Splicing keeps precedence; arguments with side effects run once, in order |
| DB5 | `transaction` and `transaction read`; savepoints with release; early jumps refused; aliases and escape refused; the run-time owner token and `InTransaction`; commit failure rolls back | Each exit path tested for commit or rollback; an alias the checker can't see is refused at run time; a manual `COMMIT` inside is refused |
| DB6 | `table`; `get`, `require`, `insert`, `update` naming fields, `delete` | Two concurrent field updates both survive; generated statements listed |
| DB7 | Statement numbers, slots, the budget | Faster than the text cache by measurement, or withdrawn |
| DB8 | More than one database; PostgreSQL preparation | Its own revision of this ADR |

## Open questions

1. **`IN` lists.** SQLite can't bind an array. Proposed: refuse `IN $ids`,
   with help showing
   `IN (SELECT value FROM json_each($(json.encode(ids))))`, which keeps
   the text fixed.
2. **More than one database.** How a `Db` says which schema it follows
   (DB8).
3. **Dynamic `ORDER BY`.** Choosing among whole blocks with `if` or
   `match` keeps every statement checked. Is more needed?
4. **Proven types for non-`STRICT` tables.** Should the checker ask for
   `STRICT` (a warning), or only list such columns as unknown in
   `explain sql`?

## Revision 1 (2026-12-14, after the owner's review)

Accepted from the review:

- three levels of type knowledge, with every unknown checked when
  decoding (section 6);
- transaction ownership by connection identity, checked when compiling
  where the facts show it and when running otherwise, with manual control
  statements refused (section 7);
- savepoints released after `ROLLBACK TO`, and commit failure rolling
  back;
- `@{…}` for composition, with arguments evaluated once (section 4);
- checked numeric, boolean, text, NaN and `NULL` rules (section 3);
- `update` naming fields (section 9);
- statement identifiers with a per-connection budget, reentrancy and
  cleanup (section 10);
- the closed-off compile-time database, migration locking, checksums,
  refused newer schemas, destructive marking, `require_schema` and
  `fastc db` (sections 6 and 8);
- `rows` streaming (section 5);
- `transaction read` (section 7);
- DB0 baselines first.

Changed from the review:

- **Early `return`, `break` and `continue` out of a transaction are
  refused, not given rollback.** Rollback on `return` turns
  `id = insert…; return id` into a reported success with no row.
- **SQLite in the compiler is measured against a bound first.** A
  separately loaded component would be the fallback, not the start,
  because it breaks the single static binary.
- **`rows` is a `for`-only form,** not a storable cursor, until a case
  needs more.

Corrected from the first draft:

- "the checker asks for `T?` more often than needed, and never less"
  wasn't justified: origin metadata can't see an outer join's nullable
  side;
- writes through another handle inside a transaction don't deadlock in
  SQLite; they join it, which is why identity, not names, is checked.
