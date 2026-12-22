# ADR 0089: Columnar results

- **Status:** Accepted in direction 2026-12-14 (the owner's review).
  Depends on ADR 0064's typed columnar
  frames and vector work, which are accepted as a direction and not
  implemented. Nothing here is implemented.
  The frame layout batches decode into is proposed in ADR 0133
  (2026-12-22).
- **Date:** 2026-12-14
- **Builds on:**
  - ADR 0083 (`rows`, typed decoding);
  - ADR 0064 (numeric foundations: typed columnar frames, `std.tensor`,
    strict kernels);
  - ADR 0084 (binary codecs, `COPY`);
  - ADR 0086 (decimal).

## Context

ADR 0083 gives two ways to read results:

- records (`all`), for APIs and business logic;
- streamed records (`rows`), for exports.

Analytical work, such as sums over millions of trades, pays for making a
record per row and then reading one field from each. The owner asked for
a third way: columns in contiguous arrays, which suit the cache and
vector instructions.

## Decision

### 1. `columns`: batches of columns, for `for` only

```fastc
type Trade(price: decimal[18, 6], quantity: int, at: timestamp)

for batch in db.columns[Trade](sql {
    SELECT price, quantity, at FROM trades WHERE day = $day ORDER BY at
}, size: 8192)? {
    notional = batch.price.mul_each(batch.quantity)    # ADR 0064's element-wise operations
    total += notional.sum()
}
```

- **`columns[T]`** decodes up to `size` rows at a time into a **batch**.
  A batch has one array per field of `T`, all the same length, with the
  last batch shorter. Optional fields come as an array of values plus a
  validity mask (ADR 0064's frame layout).
- **It obeys `rows`' rules** (ADR 0083 section 10):
  - only the iterable of a `for`;
  - the statement released on every exit;
  - writes on the connection refused while the loop runs.
- **Batch arrays are reused between batches** where ADR 0067's O4 facts
  prove the previous batch isn't kept. A batch that is kept (appended
  elsewhere) is copied, as any value is. So a loop that only reduces
  makes one set of arrays for the whole query.
- **Decoding is per column, not per row.** For PostgreSQL's binary
  format, each column's codec runs in a tight loop over the batch's
  rows. For `COPY … TO STDOUT (FORMAT binary)`, the same decoding reads
  the copy stream, chosen by `columns(…, copy: true)` where the
  statement is a plain `SELECT`.

### 2. What it doesn't do

- **The database still returns rows.** Neither SQLite nor PostgreSQL
  sends columns. The gain is in Fastc's decoding and in what follows it,
  not in transfer, and that is measured.
- **No query engine in Fastc.** Filtering and grouping stay in SQL,
  where the database's indexes and planner are.

## Rejected alternatives

- **A dataframe library with its own query language.** It duplicates
  SQL.
- **Decoding records, then transposing them.** It makes every record
  first, which is the cost this avoids.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| CO1 | After ADR 0064's frames: `columns` for SQLite, numeric and text fields | Summing a column over 10 million rows: time and allocations against `rows`, measured |
| CO2 | PostgreSQL binary, then `COPY` binary | The same, against PostgreSQL 19; against pgx and asyncpg's record readers |
| CO3 | Decimal and time columns | Exact sums checked against `rows` |

## Revision 1 (2026-12-14, after the owner's review)

**Apache Arrow compatibility is investigated in CO2,** without Arrow as
a dependency. Where a batch's layout can match Arrow's columnar format
at no cost, it should, so a batch could later be handed to Arrow-based
tools without copying:

- validity bitmaps;
- 64-byte-aligned buffers;
- offsets plus data for strings.

The investigation:

- compares ADR 0064's frame layout with Arrow's for each type;
- lists where they differ (decimal widths, timestamps' units);
- measures the cost of matching.

Matching is adopted only where it costs nothing measurable. Exporting
to Arrow, such as the C data interface, would be a later ADR.
