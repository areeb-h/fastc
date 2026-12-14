# ADR 0083: Native data: SQL blocks, typed rows, schema checking and transaction blocks

- **Status:** Proposed 2026-12-14, for the owner's review. Nothing here is
  implemented; no capability exists for it yet.
- **Date:** 2026-12-14
- **Builds on:** ADR 0045 (`std.sqlite`), ADR 0056 (typed conversions;
  section 3, rows, is accepted and not implemented), ADR 0062 (the `literal`
  type `Sql` and `trusted`), ADR 0055 (named arguments, `with`), ADR 0067
  (escape facts, used for transaction handles), ADR 0072 (the self-hosted
  lexer and parser change with the Rust ones), ADR 0082 (head-level `{`).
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

1. **Parameters are separated from their places.** Each `?` is matched by
   position to a wrapped value in a list below it. Miscounting binds the
   wrong value and nothing says so, unless the count is also wrong.
2. **Rows are `[[Value]]`.** Every query needs a decoder written by hand
   (`count_of`, `page_of_rows`), with a `match` per column.
3. **SQL can't span lines** and is escaped as a Fastc string (`'\\'`).
4. **Nothing can be reused.** The filter is written twice, once for the
   count and once for the page, and the two copies can drift apart.
5. **Mistakes in SQL are found at run time.** A misspelled column is a
   500 on the first request that reaches it.

What already works and stays:

- ADR 0062 makes injection impossible by type: `Sql` accepts only string
  literals without holes, and run-time text needs `trusted(text, reason:)`.
- ADR 0045's connections cache up to 64 prepared statements, keyed by text.

The owner's direction: SQL stays SQL, Fastc stays Fastc, and the compiler
understands the boundary between them. This is not an ORM: no query is
generated that the program didn't write, except the four key-based
operations in section 7, which are named and listed by `fastc explain sql`.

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
  SQL, not Fastc: there are no quotes, and no Fastc escapes apply, so
  `ESCAPE '\'` means one backslash.
- **Lexing.** The lexer reads the body in SQL mode until the `}` that
  balances the opening `{`. It tracks:
  - SQL string literals `'…'`, with `''` as an escaped quote;
  - quoted identifiers `"…"`, `` `…` `` and `[…]`;
  - `--` line comments and `/* … */` comments.

  A brace inside any of these doesn't count, and an unbalanced brace
  outside them is an error naming its line.
- **Indentation.** The body keeps its line breaks. The indentation common
  to its lines is removed, as for raw strings.
- **`sql` stays a contextual word, not a reserved one.** std.sqlite's own
  parameters are named `sql`. `sql {` starts a block anywhere an expression
  starts, except in the head of `if`, `while`, `for` and `match`. There `{`
  belongs to the construct (ADR 0082's head-level rule), so `if sql {` reads
  a variable named `sql`. A block in a head goes in parentheses:
  `if exists(db, (sql { … }))`.
- **Validity.** The checker parses the body with SQLite's own parser (see
  section 5), so a syntax error is reported at its line and column inside
  the block. A block must be exactly one statement. `exec` keeps its
  several-statement form for setup scripts and takes a raw string.

### 2. `$` binds a value; nothing is ever spliced from a value

| Form | Meaning |
| --- | --- |
| `$name`, `$name.field.field` | The value of a Fastc binding or field path, bound as a parameter |
| `$(expr)` | Any Fastc expression, bound as a parameter |
| `$pred(args)` | A `predicate` (section 4): its fixed SQL is spliced in, in parentheses, and its own `$` values are bound |

- **Binding is by type.**

  | Fastc type | SQLite type |
  | --- | --- |
  | `int`, sized integers | `INTEGER` |
  | `float` | `REAL` |
  | `bool` | `0` or `1` |
  | `str` | `TEXT` |
  | `[byte]` | `BLOB` |
  | `T?` | `NULL` when `none`, otherwise as `T` |

  Records, sum types, arrays and maps are refused, with help suggesting a
  field, `json.encode` or section 9's `IN` question.
- **A `Secret` is refused.** `$hash` where `hash` is a `Secret[str]` is an
  error whose help says `$(hash.reveal())`. Storing a secret is a decision
  the code should show.
- **SQLite's own parameter forms are refused** in a block, each with help
  naming `$x`: `?`, `?NNN`, `:name`, `@name` and a `$name` that names no
  binding in scope. The generated statement numbers its parameters `?1`,
  `?2` and so on, in order.
- **Why `$`.** `{x}` would look like string interpolation, which splices
  text, while this binds a value. The two have opposite security meanings,
  so they get different syntax. `$name` is also a parameter form SQLite
  itself accepts, so the SQL a reader sees is close to what runs.
- **`$` never makes text.** Only a predicate splices, and a predicate's
  text is fixed when compiling. Every statement's text is therefore known
  when compiling. That is what lets section 5 check every statement and
  lets ADR 0045's cache prepare each one once per connection.

### 3. Typed results

```fastc
count: int = db.one(sql { SELECT count(*) FROM books })?
book: Book? = db.maybe(sql { SELECT * FROM books WHERE id = $id })?
books: [Book] = db.all(sql { SELECT * FROM books ORDER BY id })?
changed = db.run(sql { UPDATE books SET title = $title WHERE id = $id })?
```

This is ADR 0056 section 3, with its parameters now written in the SQL.

- **Methods.**
  - `one` gives exactly one row. No row fails with `NoRow`, more than one
    with `TooManyRows`.
  - `maybe` gives an optional and fails on more than one row.
  - `all` gives an array.
  - `run` gives the number of rows changed.

  All four are methods of `Db` and take only an `Sql`.
- **The target type picks the decoding.** It comes from where the result
  goes: an annotated binding, a return type, a parameter or a field.
  `db.all[Book](…)` also works, once ADR 0058's explicit type arguments
  ship. With no target, the error shows how to give one.
- **Columns match fields by name.**
  - A one-column result can decode into a scalar.
  - A record field with a default may be missing from the result.
  - A `NULL` decodes only into an optional.
  - With a schema (section 5) these rules are checked when compiling.
    Without one, a mismatch fails at run time with `Column(name:,
    message:)`, naming the column.
- **No `[[Value]]` in between.**
  - Each statement's column indexes are found by name once, when it is
    prepared, and kept with the cached statement.
  - Each row is read straight into the record's fields with
    `sqlite3_column_*`.
  - No `Value` is made, and the only allocations are the record's own
    strings and byte arrays.
- **The old API stays.** `query(db, sql, [Value])` remains for statements
  whose shape is only known at run time, through `trusted`.

### 4. `predicate`: reusable conditions

```fastc
predicate matching(s: Search, like: str) {
    ($s.text = '' OR title LIKE $like ESCAPE '\' OR author LIKE $like ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
    AND year BETWEEN $s.from AND $s.to
}

total: int = db.one(sql { SELECT count(*) FROM books WHERE $matching(s, like) })?
```

- **What it is.** A `predicate` is a top-level declaration with typed
  Fastc parameters and a body that is one SQL expression. It may be
  `export`ed, and it may use other predicates, but not recursively.
- **It is not a value.** It can't be stored, passed or built at run time.
  So the spliced text is always the declared text, and every statement
  that uses it is known when compiling.
- **It is spliced in parentheses,** so `a OR b` placed after `x AND`
  stays `x AND (a OR b)`.
- **Its column names are resolved where it is used.** If it names
  `title`, every statement using it must have a `title` in scope. With a
  schema, a use where `title` doesn't exist is an error at the use,
  noting the predicate's line.
- **Why a declaration and not an `Sql` value spliced with `$`.** A spliced
  value could come from a variable, which could come from anywhere. A
  declaration can only come from source.
- **Why `$pred(…)` and not `@pred(…)`.** `@name` is a parameter in SQLite,
  so `@matching(s)` would read as one. The checker knows a name is a
  predicate, and `$` keeps the rule "everything that isn't SQL starts
  with `$`".

### 5. The schema is the migrations; the compiler checks every statement

- **Where the schema lives.** A project declares its migrations in
  `fastc.toml`:

  ```toml
  [database]
  migrations = "migrations"     # migrations/0001_books.sql, 0002_isbn.sql, …
  ```

  The files are plain SQL, applied in the order of their leading numbers.
  They are the schema; Fastc source doesn't restate it.
- **What `fastc check` (and every build) does.**
  1. Apply the migrations to an in-memory SQLite inside the compiler.
  2. Prepare each `sql { … }` statement against the result, using
     placeholders for each `$` value.
  3. Report, at their place in the block:
     - unknown tables and columns, with "did you mean" from the schema;
     - SQL syntax errors;
     - a statement whose result shape doesn't fit its target: the column
       count, missing record fields, `count(*)` into `str`;
     - a nullable column decoded into a non-optional field;
     - a value bound against a column of another declared type, such as a
       `str` compared with an `INTEGER` column. SQLite allows this, but it
       is nearly always a mistake. Help shows `$(x.to(int))` or the column.
- **Nullability.**
  - A column is non-null when its declaration says `NOT NULL` or it is an
    `INTEGER PRIMARY KEY`. `sqlite3_column_origin_name` and
    `sqlite3_table_column_metadata` give a result column's origin.
  - A column with no origin (an expression, an aggregate, or the
    nullable side of a `LEFT JOIN`) is treated as nullable, except
    `count(…)` and arithmetic on non-null columns. Such a column must
    decode into an optional, or be wrapped in the SQL (`coalesce(x, 0)`).
  - So the checker may ask for `T?` more often than needed, and never
    less.
- **Hermetic.** The checker never opens a database file and never
  connects to a server. The migrations it reads join the build's cache
  key.
- **Without `[database]`,** statements are still parsed for syntax, and
  columns are matched at run time (section 3).
- **At run time, `db.migrate()?`** applies the migrations built into the
  program:
  - each in its own transaction;
  - recorded in `fastc_migrations(version, name, sha256)`;
  - refusing, by name, an applied migration whose file has since changed.
- **Cost.** SQLite's amalgamation is compiled into the compiler. That is
  about 1 MB on today's 6.93 MB binary, to be measured, and stated in the
  footprint before release. Applications still link `libsqlite3` as they
  do now.

### 6. Transaction blocks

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
```

- **What it is.** `transaction db as tx { … }` is a statement, and an
  expression whose value is its block's.
- **Commit and rollback.** It runs `BEGIN IMMEDIATE`, as today's function
  does.
  - Leaving the block normally commits; that includes its value,
    `return`, `break` and `continue`. A failed commit raises `SqlError`.
  - Leaving by failure rolls back: `fail`, or `?` passing an error up.
  - A panic rolls back too. The process ends, and SQLite's journal undoes
    the open transaction.
- **Why a block and not today's closure.** `fail`, `return` and `?` in a
  closure belong to the closure. In a block they belong to the function,
  as written. The closure form also needs a separate function wherever
  the body is more than one call.
- **`tx` is a `Db`,** so helpers taking `db: Db` work inside.
- **The checker refuses:**
  - **Using `db` inside the block.** Its writes would sit outside the
    transaction on the same connection, or in SQLite deadlock against it.
    The help names `tx`.
  - **`tx` escaping the block:** returned, stored, captured by a function
    value or sent. This uses ADR 0067's escape facts, as `region` does.
  - **A nested `transaction tx as inner { … }`** becomes `SAVEPOINT` and
    `RELEASE`, or `ROLLBACK TO` on failure. It is allowed.
- **`std.sqlite.transaction(db, body)`** stays, so existing code compiles.
  The guide moves to the block.

### 7. Records bound to tables, and the four key operations

```fastc
type Book(id: int, title: str, author: str, year: int, genre: str) table books

book: Book = db.get(id)?                         # SELECT … WHERE id = ?, fails NoRow
id = db.insert[Book](title:, author:, year:, genre:)?   # generated columns left out; returns the key
db.update(book with (title: "The Republic, revised"))?  # every non-key column, by key
db.delete[Book](id)?
```

- **`table books` is a clause on a record.** It isn't a schema, and the
  migrations stay the schema. The checker verifies:
  - the record's fields against the table: names, types and nullability;
  - that the table has a single-column primary key.
- **`insert`'s arguments** are the record's fields minus the generated
  ones: `INTEGER PRIMARY KEY`, and columns with a `DEFAULT` that the call
  leaves out. So no placeholder `id` is needed.
- **Only these four are generated.** There are no relations, no lazy
  loading and no query building. `fastc explain sql FILE` prints the
  statement each one runs.
- **Without a schema,** `table` is refused, because what it would generate
  can't be checked.

### 8. Tools

- **`fastc explain sql FILE [--json]`** prints each statement as it will
  run: final text, numbered parameters with their Fastc sources, result
  columns and target type.
- **`fastc fmt`** re-indents a block's lines and otherwise keeps them as
  written.
- **The VS Code grammar** embeds `source.sql` inside `sql { … }` and
  `predicate` bodies, with `$…` highlighted as Fastc. Snippets for
  `sql`, `predicate` and `transaction`.
- **The self-hosted lexer and parser** (ADR 0071, 0072) learn SQL mode,
  and the comparison scripts stay identical.
- **`fastc symbols`** lists predicates.
- **The diagnostics schema** gives these errors stable codes: `sql.syntax`,
  `sql.unknown_column`, `sql.result_shape`, `sql.nullable`,
  `sql.bound_type`, `sql.parameter_form`, `transaction.outer_handle` and
  `transaction.escape`.
- **Every slice also updates:**
  - the guide (a "Databases" topic);
  - the recipes (a `books` recipe with search, paging and a transfer);
  - the mistakes list (`?` in a block, `{x}` in a block, `db` inside
    `transaction`);
  - capabilities;
  - the language spec.

## Worked example

The search from the context, rewritten:

```fastc
predicate matching(s: Search, like: str) {
    ($s.text = '' OR title LIKE $like ESCAPE '\' OR author LIKE $like ESCAPE '\')
    AND ($s.genre = '' OR genre = $s.genre)
    AND year BETWEEN $s.from AND $s.to
}

export fn search_books(lib: Library, s: Search) -> BookPage fails ApiError | SqlError {
    check_search(s)?
    like = sqlite.contains(s.text.trim())        # "%…%", with % _ \ escaped
    total: int = lib.db.one(sql { SELECT count(*) FROM books WHERE $matching(s, like) })?
    books: [Book] = lib.db.all(sql {
        SELECT * FROM books
        WHERE $matching(s, like) AND id > $s.after
        ORDER BY id
        LIMIT $(s.limit + 1)
    })?
    page_of(books, s.limit, total)
}

export fn find_book(lib: Library, id: int) -> Book fails ApiError | SqlError {
    lib.db.get(id) catch e {
        NoRow => fail NotFound(what: "book", id:)
        _ => fail e
    }
}
```

`sqlite.contains(text)` is a new std function. It escapes `%`, `_` and
`\` and adds a `%` at each end, for use with `ESCAPE '\'`. A search for
`50%` then finds `50%`, not everything starting with `50`.

## Performance

- **Statements.** Each block's text is fixed when compiling, so ADR 0045's
  cache always hits after a connection's first use of a statement. Blocks
  get a hash computed when compiling, so the cache doesn't hash text per
  call. A program with more than 64 distinct statements raises the cache
  size, which is reported by `fastc explain sql`. It doesn't thrash.
- **Rows.** There are no `Value` allocations and no per-row name lookups;
  the only allocations are the decoded records' strings and arrays.
- **Must be measured before and after each slice:**
  - `bench/http`'s `/db` route;
  - the books trial's list and search;
  - allocation counts per request;
  - compile time on a project with 200 statements, with and without a
    schema.

  The schema check must add under 10% to a warm `fastc check`.

## Rejected alternatives

- **String literals with `{x}` holes bound as parameters** (the first
  proposal, next-batches 6.2). `{x}` means "splice text" everywhere else
  in Fastc, and here it would mean "bind a value". Text that looks the
  same but is safe in one place and unsafe in another invites the
  mistake ADR 0062 exists to prevent. It also kept SQL inside Fastc
  quoting.
- **`@pred(…)` for composition.** `@name` is an SQLite parameter.
- **A `query` declaration** (`query count_books(…) -> int { … }`). A
  function whose body is `db.one(sql { … })` says the same thing, and
  every rule applies to it. A keyword would add a second way to write a
  function.
- **`table Book { … }` declarations as the schema, with indexes and
  checks.** They restate `CREATE TABLE` in another syntax. The first
  column change then needs a migration system that diffs declarations,
  which is where ORMs grow their hardest problems. Migration files are
  SQL that operators can read and apply.
- **An ORM or query builder** (`db.books.where(genre: g).order(id)`). It
  hides the SQL a program later has to tune, and it is a second query
  language to learn. ADR 0056 already rejected it.
- **Checking against a live database when compiling** (Rust's sqlx).
  Builds would need a running database and network access, and would
  depend on its state. The migrations give the same information
  hermetically.
- **Composing with `trusted(…)` text.** It is the escape hatch for
  statements built at run time, not for everyday reuse.
- **Positional `?` with a value list** (today). Kept for run-time SQL
  only.

## Consequences

- SQL is checked like the rest of the program, and a typo is a compile
  error at its column.
- The compiler grows by SQLite's size; measured and reported in slice DB3.
- `sql` gains a meaning before `{`, and `$` gains a meaning inside blocks.
  Neither changes existing programs: `sql {` is not valid in an
  expression position today, and `$` is not a Fastc token.
- Two ways to run SQL remain: blocks, and `query` with `trusted` text.
  The guide teaches blocks and keeps `query` for statements built at run
  time.
- PostgreSQL (SL11) would reuse the syntax. Its parameters are `$1`,
  `$2`, which the generator writes instead of `?1`. Its schema check
  needs a PostgreSQL parser and is out of scope here.

## Slices

Each slice lands with:

- positive, negative and ambiguity tests;
- goldens under the sanitizers;
- self-host parity;
- guide, recipe, capabilities, grammar and mistakes;
- before-and-after measurements.

| Slice | What | Exit |
| --- | --- | --- |
| DB1 | `sql { … }` blocks, `$name`, `$a.b`, `$(e)`, refused native parameter forms, `Secret` refused; std.sqlite `one`, `maybe`, `all` and `run` taking `Sql` | The books trial rewritten without `Value` lists; self-host lexer parity |
| DB2 | Rows decoded straight into records and scalars, by name, with `Column` errors; `sqlite.contains` | No `Value` allocation per row, measured |
| DB3 | `[database] migrations`; the checker applies them and prepares every block: unknown names, result shape, nullability, bound types; `db.migrate()`; `fastc explain sql` | A misspelled column is a compile error; the compiler's size and check time reported |
| DB4 | `predicate` | The count and page share one filter |
| DB5 | `transaction db as tx { … }`: commit, rollback, savepoints, outer handle and escape refused | Transfer recipe; rollback tested on every exit path |
| DB6 | `table` clause; `get`, `insert`, `update`, `delete` | Generated statements listed by `explain sql` |

## Open questions

1. **`IN` lists.** SQLite can't bind an array. Choices:
   - expand `IN $ids` to `IN (?,?,…)`, which changes the text per length
     and so misses the cache;
   - bind JSON: `IN (SELECT value FROM json_each($(json.encode(ids))))`.

   The second keeps the text fixed. Proposed: refuse `IN $ids`, with help
   that shows the JSON form.
2. **More than one database.** `[database.NAME]` tables, and how a `Db`
   says which schema it follows: a type parameter, or a name given to
   `open`.
3. **Dynamic `ORDER BY`.** Choosing among whole blocks with `if` or
   `match` works today and keeps every statement checked. Is a sort-key
   form needed beyond that?
4. **Sized integers and `REAL` columns.** Is a `u8` field from an
   `INTEGER` column checked by range when compiling (from `CHECK`
   constraints), or only when decoding?
