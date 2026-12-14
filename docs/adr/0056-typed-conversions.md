# ADR 0056 — Typed conversions: rows, JSON and text into records

- **Status:** Accepted 2026-12-12. Slice 1 (JSON) implemented, experimental.
  Rows (section 3) implemented for SQLite by ADR 0083 DB1 and DB2,
  experimental, with ADR 0083's stricter shape rule.
- **Date:** 2026-12-12
- **Builds on:** ADR 0045 (`std.sqlite`), ADR 0046 (`std.http`),
  ADR 0055 (defaults, positional patterns). ADR 0058 later gives these
  functions ordinary generic signatures.

## Context

The compiler knows every record's fields and types; `print(p)` already
uses that. Programs don't get the same help moving data in and out:
`examples/applications/todo_server.fc` decodes each row with a `match` per
column, writes its own JSON string quoting, wraps every SQL parameter in
`Value` (`[Int(v: id)]`), and parses path segments by hand. That's most
of a CRUD program, and each copy is a place to get it wrong.

## Decision

### 1. Data types

A type is **data** when it is `int`, a sized integer, `float`, `bool`,
`str`, `[byte]`, or an array, optional, tuple, map with `str` keys, record
or sum type built only from data types. Function values and C handles
aren't data. The compiler decides this; no annotation declares it.

### 2. The expected type chooses the conversion

```fastc
todo: Todo = db.one("SELECT id, title, done FROM todos WHERE id = ?", id)?
fn list(db: Db) -> [Todo] fails SqlError = db.all("SELECT id, title, done FROM todos")?
input: NewTodo = json.decode(r.body)?
```

- A conversion into a data type takes its target from where the result
  goes: an annotated binding, a return type, a parameter, a field. With
  no target it's an error that says how to give one:
  ``error: say what `decode` produces: `todo: Todo = json.decode(text)?` ``.
- Each conversion is generated at compile time for each type it's used
  with: straight-line C that reads or writes the fields, no reflection
  and no run-time type descriptions. A type used with no conversion
  costs nothing.

### 3. Rows: `std.sqlite`

```fastc
todo: Todo = db.one("SELECT id, title, done FROM todos WHERE id = ?", id)?
todos: [Todo] = db.all("SELECT id, title, done FROM todos ORDER BY id")?
found: Todo? = db.maybe("SELECT … WHERE title = ?", title)?
count: int = db.one("SELECT count(*) FROM todos")?
changed = db.run("UPDATE todos SET done = ? WHERE id = ?", true, id)?
```

- `one` gives exactly one row (none fails with the new `NoRow`, more than
  one with `TooManyRows`); `maybe` gives an optional; `all` an array.
- A record's fields are matched to result columns **by name**, so the
  column order doesn't matter; a missing column or one of the wrong type
  fails with `Column(name: str, message: str)` naming it. A field with a
  default (ADR 0055) may be missing. A one-column result can decode into
  a scalar.
  *Superseded by ADR 0083 section 6 (DB2):* the columns must match the
  fields exactly, so a missing column is refused even for a field with a
  default, and an extra or repeated column is refused too, each naming
  it.
- `bool` is stored as `0` or `1`; `float` reads `INTEGER` columns too.
  `NULL` decodes only into an optional.
- **Parameters are plain values.** `run`, `one`, `maybe` and `all` take
  any number of data values after the SQL, each bound as an SQLite
  parameter (`int`, `float`, `bool`, `str`, `[byte]`, an optional of one,
  `none` as `NULL`). The `[Value]` forms stay for code that builds
  parameters at run time.
- `Value` and `query` stay for queries whose shape is only known at run
  time.

### 4. JSON: `std.json`

```fastc
import std.json

text = json.encode(todos)                 # [{"id":1,"title":"buy milk","done":false}]
input: NewTodo = json.decode(r.body)?      # fails JsonError
```

- `encode(value) -> str` for any data value; `decode(text) -> T fails
  JsonError` for any data type `T`, from `str` or `[byte]`.
- Records are objects keyed by field name. Optionals are `null` or
  absent; a missing non-optional field fails unless it has a default.
  Fields the type doesn't name are ignored.
- Sum types: a variant without fields is its name as a string
  (`"Pending"`); one with fields is an object with a `"type"` key and its
  fields (`{"type": "Circle", "r": 1.5}`).
- Maps with `str` keys are objects; tuples are arrays; `[byte]` is a
  base64 string. Integers out of range, a non-integral number for an
  `int`, a bad escape or invalid UTF-8 fail with
  `JsonError(at: int, message: str)`, `at` being the byte offset.
- A `float` that is NaN or infinite has no JSON form, so `encode`
  fails with `JsonError` rather than writing something that doesn't read
  back. It can fail only for a type that contains a `float`: encoding a
  type without one needs no `?` (amended 2026-12-12 after review; the
  first version wrote `null`).
- Output is compact, keys in field order, numbers printed as `print`
  prints them, so it is byte-identical across runs.

### 5. HTTP: `std.http`

```fastc
json(200, todos)                     # any data value, encoded
input: NewTodo = r.json()?           # the body, decoded; fails JsonError
```

- `json(status, value)` takes any data value instead of a string. A
  string argument still means JSON text already written, so existing
  callers keep working.

### 6. Text: scalars from strings

- `str.to(T)` converts text to `int`, a sized integer, `float` or
  `bool` (`"true"` / `"false"`), failing with the existing parse errors.
  ADR 0057 uses it for path parameters.

### 7. Signatures

These are ordinary generic functions with a `Data` constraint (ADR
0058), which is implemented first, so no temporary compiler-only form is
needed (amended 2026-12-12; the first version planned one):

```fastc
export fn decode[T: Data](text: str) -> T fails JsonError
export fn encode[T: Data](value: T) -> str fails JsonError   # fails only when T holds a float
export fn one[T: Data](db: Db, sql: str, params: Data...) -> T fails SqlError
```

(ADR 0062 since: `Data` is `Encode` and `Decode`, and std.sqlite's SQL
parameters are `Sql`, so `one` would take `[T: Decode]` and `sql: Sql`.)

`params: Data...` takes any number of data values; how a variadic
parameter is written is settled with ADR 0058's implementation.

Amended 2026-12-14 by [ADR 0083](0083-native-data.md) (proposed): section
3's rows are kept, with parameters written in `sql { … }` blocks as `$x`
instead of values after the SQL, and checked against the project's
migrations when compiling.

## Consequences

- With ADR 0055, the todo server's `show` is one line, and it has no
  `quote()`, no `todo_json`, no `Value` wrapping.
- The compiler gains a generator for encoders and decoders per type and a
  `Data` check; `std` gains `json.fc` and C for number formatting and
  base64; `std.sqlite` gains column-name lookup.
- `capabilities-v1.json` lists `std.json` as experimental; `fastc docs`
  and the agent guide show the conversions.

Exit checks:

- goldens: each data type round-tripped through JSON, including nested
  records, sums, optionals, maps, `[byte]`, sized integers at their
  limits and floats printed as `print` prints them; rows decoded by name
  in any column order, into records, scalars and optionals; plain-value
  parameters of each type;
- error goldens: a conversion without a target type; a function value or
  handle in a data type; each `JsonError` and `SqlError` added here,
  located;
- the JSON decoder is fuzzed like the HTTP parser (ADR 0046), under the
  sanitizers;
- a benchmark: encoding and decoding 100k records against hand-written C
  and against `serde_json`, outputs byte-identical.

## Implementation

Slice 1, implemented 2026-12-12, experimental: JSON (sections 1, 2, 4,
5 and 7). `std_modules.json` in `capabilities-v1.json`.

- `Data` is a builtin constraint: no function value, handle or nothing
  inside, and map keys are `str`. A type parameter used only by the
  result is found from where the result goes, through `?` and `catch`;
  with nowhere to go, the call is an error saying what to write.
- `std/json.fc` has `encode`, `decode`, `json_text` and `JsonError`.
  Text is parsed into a tree (`Node`, with each value's offset), then
  read by `from_node[T]`; `encode[T]` and `from_node[T]` are written by
  the compiler (`crates/check/src/derive.rs`) when it copies generic
  functions, from the type's fields, calling the copies for each part
  and std.json's pieces for scalars, arrays, optionals and maps. The
  parser refuses duplicate keys and nesting past 512.
- `encode` can fail only for a type holding a float: elsewhere the call
  needs no `?`. Each copy can fail; the compiler handles that at such a
  call with a panic that can't happen.
- `json(status, value)` in std.http encodes any data value, a `str`
  still being JSON text (`json_text`); `r.json()` decodes the body.
  `problem` quotes with std.json.
- Records whose later field fails after an earlier one was made no
  longer leak the earlier ones (a code generation bug this exposed).
- Goldens `json`, `err_json`, `std_json_fuzz` (3,000 mutated documents
  under the sanitizers: none crashes, each that decodes survives encoding
  again) and `failing_field`.

Differs from the decision: decoding builds a tree before reading it,
not straight-line code over the text; the benchmark decides whether
that changes. Not yet: `str.to(T)` (section 6),
`params: Data...`, and the benchmark against hand-written C and
`serde_json`.

**Rows (amended 2026-12-14, ADR 0083 DB1).** `one`, `maybe` and `all` in
std.sqlite decode each row through a compiler-written `from_row[T]`,
written per type like `from_node`. A record's fields are read from the
columns of their names (not their positions), and the column count,
a missing name and a repeated name fail with `SqlError.Column`; a type
that isn't a record reads the only column. Fixed-width integers are
range-checked (`Range`), and an optional field takes NULL as `none`.
The row type is checked where `one`, `maybe` or `all` is called.

## Rejected alternatives

- **Run-time reflection** (Go's `encoding/json`): slower, and errors
  found at run time that the compiler can find now.
- **Attributes on fields** (`#[serde(rename)]`) in this ADR. Renaming and
  skipping fields are real needs; they come after the defaults are
  settled, as a follow-up.
- **An ORM** (`db.todos.find(id)`): hides the SQL that the program then
  has to tune anyway. Typed SQL results give most of the benefit.
- **Explicit type arguments only** (`decode[Todo](s)`): allowed (since
  ADR 0083 DB2), but the type is usually already written where the
  result goes.
- **Writing NaN as `null`** (the first version): the value doesn't come
  back, and nothing says it was lost.
