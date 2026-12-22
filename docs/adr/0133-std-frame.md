# ADR 0133: std.frame: typed columnar data frames from record types

- **Status:** Proposed 2026-12-22. Nothing here is implemented. This is
  the detailed design that ADR 0064 asks for when its slice 6 (frames
  and CSV) starts. It refines ADR 0064 §6, and changes it only where
  section 13 says so. It also gives ADR 0089's columnar SQL batches the
  frame layout they depend on.
- **Date:** 2026-12-22
- **Builds on:**
  - ADR 0064 (numeric foundations: frames in outline, the differential
    campaign, Helix's algorithms and benchmarks);
  - ADR 0083 (typed rows: `db.all` into `[T]`, columns matched by name,
    `Column(name, message)`), ADR 0084 (PostgreSQL, `COPY`), ADR 0089
    (columnar results);
  - ADR 0056 (typed conversions and JSON), ADR 0062 (`= builtin`
    functions the compiler writes per type);
  - ADR 0086 (exact decimals) and ADR 0003 (insertion-ordered maps);
  - ADR 0067 (ownership facts), ADR 0059 (RI0 counters, RI1 fusion over
    record arrays, RI2 reports);
  - ADR 0117 (std.par), ADR 0132 (std.tensor);
  - ADR 0131 (dependencies: the engine and CSV are Fastc's own, and no
    dataframe library is linked);
  - the [resource exhaustion contract](../resource-exhaustion-contract.md).

## Context

A back end that handles money spends much of its time on tables:
statements to reconcile, transactions to total by account and day, a
CSV export for an auditor, a report grouped by region. Fastc handles a
table today as `[Sale]`, an array of records. That is right for business
logic and wasteful for analysis: summing one field over a million
records reads every record, and an array of records holds strings,
optionals and numbers interleaved in memory.

pandas, Polars and Helix's native engine store a table by column
instead. Each field is one contiguous array, so a sum reads only that
array and a filter compares only the columns it names. They pay for it
in typing: a pandas column's type is found at run time, a misspelled
column name is a `KeyError` at run time, and a missing value is a NaN
that propagates silently.

Fastc can have the columnar layout without giving up its types. A
record type already says each field's name and type, and JSON and SQL
decoding already turn a record type into straight-line code with no
reflection. ADR 0064 §6 accepted that direction. This ADR gives the
details, with what has happened since:

- **Typed rows exist** (ADR 0083): `db.all(sql { … })` into `[T]`,
  columns matched by name, each bad column refused naming it.
- **Columnar SQL results are accepted in direction** (ADR 0089) and wait
  for a frame layout to decode into.
- **Exact decimals are accepted in direction** (ADR 0086), not
  implemented. A frame of money needs decimal columns whose totals are
  exact.
- **std.par** (ADR 0117) gives sums and maps with the same bits at any
  thread count, which group sums can use.
- **Banking batch B9** lists reconciliation (item 9.8) as a library over
  hash maps and std.par. A frame join is its natural core.

## Decision

### 1. The type

```fastc
import std.frame
import std.csv

type Sale(region: str, account: str, amount: decimal[18, 2], at: str, refunded: bool, note: str?)

sales: Frame[Sale] = csv.decode(text)?                      # columns matched by header name
big = sales.filter(s => s.amount > 100.00d and not s.refunded)
by_region = big.group_by(s => s.region).agg(g => Total(region: g.key, sum: g.sum(s => s.amount), n: g.count()))
for t in by_region.rows() {
    print("{t.region}: {t.sum} over {t.n} sales")
}
```

- `Frame[T]` is a std type, `sealed opaque`, for a record type `T`. It
  holds one column per field of `T`, all of the same length, and
  optionally a selection (section 5). **The record type is the schema**:
  there is no schema inference, no untyped cell, and no column looked up
  by a string at run time. `s.amount` in a lambda is a field access the
  checker resolves; a misspelled field is a compile error.
- **Column types** are those a field may have: `int`, the sized
  integers, `byte`, `float` (and `f32` when it exists), `bool`, `str`,
  `decimal[p, s]` when ADR 0086 lands, `uuid`, sums whose cases carry no
  fields (stored as a small integer code), and `T?` of any of these.
  The constraint `Columns` is compiler-declared: a record satisfies it
  when every field has a column type. A record with a nested record or
  an array field is refused, with help to flatten it or keep an array of
  records. Nested columns, as Arrow has, are out of scope (Not decided
  here).
- **Value semantics are the array's.** A verb gives a new frame and
  never changes the one it was given. Columns are counted and shared:
  `filter` on a frame shares the columns it doesn't need to copy, and a
  change copies a shared column first.

### 2. Storage

| Field type | Column | Notes |
|---|---|---|
| numbers, `bool` | `[T]`, packed | `bool` as one byte, as `[bool]` is now |
| `str` | `[str]` to start | each string counted and shared with the rows it came from |
| case-only sum | `[u8]` or `[u16]` of case indices | the sum's own case order |
| `decimal[p, s]` | its fixed-width coefficients, packed | the scale is in the type, so it isn't stored per element |
| `T?` | the column of `T` plus a validity bitmap | a `none` slot holds zero, never read |

- **Strings start as `[str]`**, which already shares each string's
  allocation with any row it came from. Two other layouts are measured
  before either is adopted, against slice F2's benchmark:
  - Arrow's offsets into one byte buffer, which saves one count and
    pointer per string;
  - Helix's dictionary encoding, which moves four-byte codes instead of
    strings and makes grouping by a string column an integer operation.
  The layout is invisible to programs, so changing it later changes no
  program's text or results.
- **Column access, without copying:**
  - `f.column(s => s.amount)` gives the column as a `[T]`. If the frame
    has a selection, the column is gathered once, and RI2 reports it.
  - `f.tensor(s => s.price)` gives a rank-1 `Tensor[T]` (ADR 0132) over
    the same buffer, for numeric columns.
  - `f.columns2(s => s.a, s => s.b)` and similar give several at once.
- The lambda passed to `column` must read exactly one field; anything
  else is refused with help to use `map`.

### 3. Making frames, and getting rows back

| Source | Function | Notes |
|---|---|---|
| records | `frame.from_rows(xs: [T])` | one pass, one allocation per column |
| columns | `frame.from_columns[T](…)` | named arguments, one per field, each a `[F]`; unequal lengths fail with `LengthError` |
| SQL | `db.all(q)` with expected type `Frame[T]` | ADR 0083's decoding into columns instead of records |
| SQL batches | `db.columns[T](q, size: n)` | ADR 0089's batches are `Frame[T]` values |
| CSV | `csv.decode(text)`, `csv.read(path, limit: bytes)` | section 8 |
| JSON | `json.decode` into `Frame[T]` | from an array of objects, or from JSON Lines with `lines: true` |

and back:

- `f.rows()` gives `[T]`;
- `for s in f { … }` iterates rows without making the array. A loop body
  that reads only some fields reads only those columns (RI1's
  condition);
- `f.row(i)` gives one record; `f.count()` the number of rows;
- `csv.encode(f)`, and `json.encode(f)` as an array of objects.

**One decoding machinery.** ADR 0083 and ADR 0056 already choose the
conversion from the expected type. A frame target is one more case of
it, not a second decoder: `db.all` into `Frame[T]` and into `[T]` share
the name matching, the per-column checks and the errors
(`Column(name, message)`, missing, extra and duplicate columns each
refused naming the column). `csv.decode` uses the same matching and the
same error type, with the line number added.

The conversions between a record type and its columns (`from_rows`,
`rows`, the decoders and encoders) are `= builtin` functions that the
compiler writes for each record type used with a frame, through the
registry (ADR 0062 §4), as it does for JSON. They are straight-line C
with no reflection, and a record type used with no frame costs nothing.
Everything else (filter, sort, group, join) is std code written in
Fastc over the generated columns (ADR 0131 §3).

### 4. Verbs

Each takes lambdas over a row `T`. A lambda that only reads fields and
computes from them compiles to a loop over the columns it reads (RI1).
Any other lambda, such as one that calls a function taking the whole
row, makes each row, and RI2 reports that the frame was materialized.

| Verb | Result | Notes |
|---|---|---|
| `filter(p)` | `Frame[T]` | keeps the rows where `p` holds, in order |
| `map(f)` with `f: T -> U` | `Frame[U]` | a new record type per row; covers selecting, renaming and computing fields; `f` usually builds `U(...s, total: s.amount * s.price)` with the record spread `...s` |
| `sort_by(key)` | `Frame[T]` | stable; `key` gives an `Ordered` value, a tuple for several keys; `descending: true`; NaN in a float key panics, as ordered comparison does |
| `group_by(key).agg(f)` | `Frame[U]` | section 6 |
| `join(other, on: (l, r) …)` | `Frame[(T, V)]` and its kinds | section 7 |
| `unique(key)` | `Frame[T]` | the first row of each key, in first-seen order |
| `head(n)`, `tail(n)`, `slice(a..b)` | `Frame[T]` | views: no copy |
| `concat(other)` | `Frame[T]` | same type only |
| `count_where(p)`, `any(p)`, `all(p)` | `int`, `bool` | single pass |
| `sum`, `mean`, `min`, `max` of a field | the field's type | `f.sum(s => s.amount)`; the rules of section 6 |

There is deliberately no `pivot`, no `melt`, and no column added by a
string name. A pivot's columns depend on the data, so its result can't
have a record type that is known when the program is checked. A program
that needs one builds a `{K: {K2: V}}` map, or declares the result
record itself.

### 5. Eager, fused, and no query planner

A verb runs when it is called, and gives a value. There is no lazy query
object and no optimizer that reorders the program's steps:

- **Predictability:** the cost of a line is the cost of that line, and
  `fastc explain resources` (RI2) shows each column a verb allocates,
  gathers or shares.
- **Fusion without a planner:** RI1 already runs a chain of pipeline
  steps over a record array as one loop. It extends to chains of frame
  verbs that do so element by element, for example `filter`, then
  `map`, then a sum. Such a chain is one loop with no intermediate
  frame. A sort, a group or a join ends a chain.
- **Selections instead of copies:** `filter` gives a frame that shares
  every column and holds a selection: the kept row indices, or a bitmap
  when more than an eighth of the rows are kept. Columns are gathered
  only when a verb or an accessor needs them contiguous. A gather
  allocates exactly the columns read afterwards. Whether a frame has a
  selection is invisible to the program.

A lazy API (Polars' `LazyFrame`) remains possible as a later, separate
ADR. It would sit on top of these eager verbs and need a measured case
that fusion doesn't already cover.

### 6. Grouping and aggregation

```fastc
type Total(region: str, sum: decimal[18, 2], n: int, largest: decimal[18, 2])

by_region: Frame[Total] = sales.group_by(s => s.region).agg(g => Total(
    region: g.key,
    sum: g.sum(s => s.amount),
    n: g.count(),
    largest: g.max(s => s.amount)
))
```

- `group_by(key)` gives a `Grouped[K, T]`, which can only be passed to
  `agg` or turned into `{K: Frame[T]}` with `groups()`. `agg`'s lambda
  sees a `Group[K, T]` with the key and the aggregations `count`, `sum`,
  `mean`, `min`, `max`, `first`, `last`, `any` and `all`, each taking a
  field-reading lambda. Each aggregation compiles to one accumulator per
  group, updated in a single pass over the columns it reads. The record
  `agg` builds is the result type, so the result is typed like
  everything else.
- **Groups come out in first-seen order**, given by Fastc's
  insertion-ordered maps (ADR 0003). Keys may be any `Eq` and `Hash`
  value, including tuples for several keys.
- **Sums have one defined order:**
  - integers are exact or panic, as `par.sum` does;
  - decimals are exact (ADR 0086), and overflow of the declared
    precision is refused or panics by ADR 0086's rules;
  - floats are summed left to right in row order within each group, as
    ADR 0064 §6 decided. This makes a grouped sum equal to a loop
    written by hand. A frame-wide float sum without groups,
    `f.sum(s => s.price)`, uses std.par's order (ADR 0117 §3.3) and
    takes `threads:`. Its documentation says that the two orders differ,
    and why.
- **Missing values are refused, not skipped.** `g.sum(s => s.note_amount)`
  over a `decimal?` field doesn't compile, with help to choose:
  - `g.sum(s => s.note_amount or 0.00d)` treats `none` as zero;
  - `g.sum_present(s => s.note_amount)` skips `none`;
  - `g.count_present(…)` counts the values that are there.
  pandas skips NaN silently. That is the three-valued `missing` that
  `design.md` §14 rejected.

### 7. Joins

```fastc
matched = bank.join(ledger, on: (b, l) => b.reference == l.reference)          # Frame[(Bank, Entry)]
left = bank.left_join(ledger, on: (b, l) => b.reference == l.reference)        # Frame[(Bank, Entry?)]
outer = bank.outer_join(ledger, on: (b, l) => b.reference == l.reference)      # Frame[(Bank?, Entry?)]
missing = bank.anti_join(ledger, on: (b, l) => b.reference == l.reference)     # Frame[Bank]
```

- `on` must be an equality of one field or tuple of fields from each
  side, so the join can hash it. Anything else is refused, with help to
  filter after a join or use a cross product.
- The result is a frame of tuples, typed by the join kind: a side that
  may be unmatched is optional, so a program can't read a missing match
  without handling `none`. A `map` afterwards builds the record wanted.
- **Order:** for inner and left joins, rows come in left order, and for
  each left row its matches in right order. Outer joins then add the
  unmatched right rows, in right order. This is Helix's four-kind hash
  join order (ADR 0064 §9), and it doesn't depend on hashing or threads.
- Duplicate keys on both sides give every pair, as SQL does.
  `join(…, expect: OneToOne)` (and `ManyToOne`) fail with `JoinShape`,
  naming the first duplicate key, when the data breaks that expectation.
  Reconciliation (B9 item 9.8) needs that answer.

### 8. CSV

`std.csv` is a new module, used by frames and also usable alone with
`[T]`.

- **RFC 4180** in both directions, UTF-8, header row by default. Fields
  are matched to the record's fields by header name: a missing field is
  refused, and extra columns are refused unless `extra: Ignore`.
  `header: false` matches by position.
- **Typed parsing per column**, with ADR 0083's checks applied to text:
  - integers in range;
  - floats in Fastc's own float syntax, plus `inf` and `nan` only with
    `special_floats: true`;
  - decimals exact, with the scale checked;
  - `bool` from `true`/`false`;
  - an empty field is `none` for a `T?` field and an error otherwise.
- **Errors** are `CsvError(line, column, field, message)`, the earliest
  error in the file, as Helix's reader reports it (ADR 0064 §9).
- **Limits** (resource exhaustion contract): `csv.read(path, limit:
  bytes)` refuses a file over the limit before reading it, a field over
  1 MiB fails unless `max_field:` raises it, and the row count is
  bounded by memory accounting, never by an unchecked product.
- **Reading:** two passes, as ADR 0064 decided. A quote-parity scan
  finds record boundaries, then fields are parsed. The second pass runs
  on std.par's pool when the file is large, and the result is the same
  at any thread count, including which error is reported first.
- **Writing:** quotes a field when RFC 4180 requires it, writes the
  scale of every decimal, and writes floats in shortest round-trip form.
  `csv.encode(f, for_spreadsheets: true)` additionally neutralizes
  fields beginning with `=`, `+`, `-`, `@`, a tab or a carriage return,
  by prefixing `'`. Spreadsheet programs would otherwise run such fields
  as formulas. This is opt-in because it changes the data, and the
  documentation says when to use it: a file a person will open in a
  spreadsheet, such as an export for an auditor.

### 9. Determinism

Every result is defined by the program and the data alone, never by
hashing, thread count, CPU or allocation:

- groups in first-seen order, joins in the order of section 7;
- sorts stable on an index permutation;
- float sums in the order section 6 gives, decimal and integer sums
  exact;
- `unique` keeps the first row of each key;
- parallel passes (CSV parsing, frame-wide sums, filters on large
  frames) use std.par's fixed chunking.

### 10. Memory and performance

- One allocation per column built. Views (`head`, `slice`, a selection)
  allocate nothing.
- ADR 0067's facts extend to frames, as ADR 0132 §9 extends them to
  tensors. `f = f.filter(p)` at `f`'s last use reuses its columns, and
  passing a frame to a function that only reads it adds no retain or
  release.
- ADR 0089's batches reuse their column arrays between batches where O4
  proves the previous batch dead, so a query that only reduces makes one
  set of arrays.
- Each optimization is a switch in `optimization-inventory.md`, with
  engagement and rejection tests and a sabotage check, under the
  inventory's promotion policy.

### 11. Errors

```fastc
type LengthError(field: str, expected: int, got: int)
type JoinShape(key: str, side: str)
```

- `CsvError` (section 8) and std.sql's `Column(name, message)` cover
  input.
- A field-reading lambda that panics, such as a decimal overflow or a
  float NaN in a sort key, panics at the same row as the equivalent loop
  over `[T]` would. Fusion and selections don't change which row fails
  first (ADR 0064 §4's failure-order rule).

### 12. Slices

Each slice is experimental when it ships (`std_frame` and `std_csv` in
`docs/capabilities-v1.json`). Each updates, per the language change
contract:

- the agent guide and `fastc docs std.frame` and `std.csv`;
- the recipes (`csv_report`, then `group_and_join`, then
  `reconcile_statements`);
- the std README, the feature matrix and the roadmap;
- the builtin registry and its copy in the checker port (`known.fc`).

| Slice | Content | Depends on | Exit (deterministic) |
|---|---|---|---|
| F1 | `Frame[T]`, `Columns`, the per-type conversions, `from_rows`, `rows`, `for`, `column`, `filter`, `map`, `head`/`slice`, single-field aggregates | ADR 0062's registry | conversions round-trip every column type including optionals and case-only sums; a field refused for each non-column type; RI0: one allocation per column for `from_rows`, none for views |
| F2 | `std.csv` reading and writing, frames and `[T]` | F1 | RFC 4180 conformance cases (quoted newlines, doubled quotes, CRLF, a missing final newline); each error with its line and column; limits refused before reading; `for_spreadsheets` on every leading character it covers |
| F3 | `sort_by`, `group_by`/`agg`, `unique`, joins with `expect:` | F1 | the differential campaign below |
| F4 | SQL into frames (`db.all`, ADR 0089's `columns`) | F1, ADR 0083 | the same decoding errors as `[T]`, column by column; batch reuse counted by RI0 |
| F5 | Selections, fusion of verb chains, the ownership facts through frames | F3, ADR 0067 | `filter` then `column` allocates only the gathered column; a three-verb chain makes no intermediate frame |
| F6 | Parallel CSV parsing and frame-wide reductions | F2, ADR 0117 | the same frame and the same first error at 1, 2, 4 and 8 threads |
| F7 | Decimal columns | ADR 0086 | exact group sums against a rational oracle; precision overflow refused by ADR 0086's rules |

**The differential campaign** (ADR 0064 §6 and §9, after Helix's
`src/backend/native/tests.rs`). Every verb is compared cell by cell with
an independent reference written in plain Python over the same CSV. The
data is generated and includes:

- empty frames and frames of one row;
- columns that are all `none`;
- duplicate keys on both sides of a join;
- NaN in float columns, and the panic it causes in `sort_by`;
- quoted fields containing newlines.

Differences that are decided, such as Fastc refusing a NaN sort key that
Python orders, are asserted as differences, so that an accidental
difference can't hide among them.

Targets (reported under ADR 0064 §10, never asserted): on Helix's
`bench/df` verbs at 5M rows, peak RSS and CPU time no worse than Helix's
native engine at the pinned revision and within 2× of Polars in eager
mode, single-threaded, with the phases (startup, read, query) timed
separately.

### 13. Changes to ADR 0064 §6

- `map` with a new record type replaces a separate `select`, and
  aggregation goes through `agg` with a result record (section 6), so a
  grouped result is a typed frame rather than a map.
- Joins are typed by kind, with optional sides (section 7).
- A frame-wide float sum uses std.par's order, while grouped float sums
  keep row order (section 6). ADR 0064 had only the grouped rule.
- `filter` keeps a selection rather than copying (section 5).
- CSV gains limits, the spreadsheet option and position matching
  (section 8).

## Not decided here

- Parquet, Arrow IPC and the Arrow C data interface. Each would need a
  dependency or its own implementation, and ADR 0131 asks for a measured
  case first.
- Nested columns (records or arrays inside a column).
- A lazy query API and a query optimizer (section 5).
- Window functions (running totals, ranks over partitions) and time
  resampling. They are likely next, in their own ADR, once F3's verbs
  are in use.
- Frames larger than memory, and streaming verbs beyond ADR 0089's
  batches.
- `fastc repl` integration (ADR 0064 §8).

## Consequences

- Fastc programs get columnar tables whose schema is a record type, so a
  misspelled column, a mistyped value or an unhandled missing value is a
  compile error, not a run-time `KeyError` or a silent NaN.
- Results are deterministic by construction, and exact for decimal and
  integer sums, which suits reconciliation and reporting in finance.
- The engine is Fastc code over compiler-written conversions: no
  dataframe library is linked, and a program without frames compiles to
  the same C.
- Some pandas programs have no direct equivalent, such as a pivot with
  data-dependent columns or a column added by a string name. They are
  written with maps or with declared result types instead.
- ADR 0089's columnar SQL batches become implementable, since they
  decode into this layout.
