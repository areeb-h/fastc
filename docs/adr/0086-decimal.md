# ADR 0086: Exact decimal arithmetic

- **Status:** Proposed 2026-12-14. Nothing is implemented.
- **Date:** 2026-12-14
- **Builds on:**
  - integer arithmetic as it is today: overflow panics, naming the
    operation (`panic at app.fc:3: integer overflow: 9223372036854775807 + 1`);
  - ADR 0009 (division);
  - ADR 0064 (numeric foundations: no silent conversions);
  - ADR 0056 (JSON conversions);
  - ADR 0084 (PostgreSQL `numeric`);
  - the standard-library roadmap, SL10 (`std.decimal`, exact financial
    arithmetic).

## Context

Money and quantities need exact base-10 values. Today Fastc programs use
integer minor units, which works but pushes the scale into every
programmer's head. Using `float` is wrong for them. PostgreSQL's
`numeric` (ADR 0084) must never pass through binary floating point.

The owner asked for decimal as a language capability, not a database
adapter.

## Decision

### 1. The type

`decimal[P, S]` is a built-in type:

- `P` is the precision: 1 to 76 significant digits;
- `S` is the scale: digits after the point, 0 to `P`.

Both are integer literals in the type, as an array's length would be.
They are the one place Fastc types take numbers, and they are limited to
`decimal`. Every value is exact and within its declared range.

```fastc
type Money(amount: decimal[20, 4], currency: Currency)

price: decimal[20, 4] = 149.9500
quantity = 12
total = price * quantity              # decimal[23, 4]: exact
tax = (total * 0.08).round(scale: 2, mode: HalfEven)   # decimal[26, 2]
```

### 2. Literals

- **A number literal with a point, where a `decimal` is expected,** is
  read from its text, exactly. It never goes through `float`. `0.1` is
  exactly one tenth.
- **The literal must fit the expected type.** Too many digits after the
  point is an error that names the scale and shows `.round(…)`. It is
  never rounded silently.
- **Where nothing says decimal,** `1.5` stays a `float`, as now. A
  `float` value is never converted to a `decimal`, or back, implicitly.
  `x.to_decimal(scale:, mode:)` and `d.to_float()` are the explicit
  forms, and the first is checked: NaN and infinity fail.

### 3. Arithmetic

| Operation | Result type | Rule |
| --- | --- | --- |
| `a + b`, `a - b` | scale `max(Sa, Sb)`, precision enough for the carry | Exact |
| `a * b` | scale `Sa + Sb`, precision `Pa + Pb` | Exact |
| `a * n`, `n` an integer | scale `Sa`, precision `Pa + 19` | Exact |
| `a / b` | **refused** | Division can't be exact in general, so it must say how to round: `a.div(b, scale: 4, mode: HalfEven)` |
| `a == b`, `a < b` | `bool` | By value: `1.50 == 1.5` |
| assigning to `decimal[P, S]` | | **Allowed** when the value's scale ≤ `S` and its precision fits, widening exactly. **A narrower scale needs `.round(scale:, mode:)`.** A value that may exceed `P` digits needs `.fit(P, S)` |

- **Overflow panics,** naming the operation, as integer overflow does.
  This can only happen past `P = 76`, or in `.fit` at run time.
  `.checked_fit(P, S)` gives an optional.
- **Rounding modes:** `HalfEven` (banker's), `HalfUp`, `HalfDown`, `Up`,
  `Down`, `Ceiling`, `Floor`. There is no default: every rounding names
  its mode.
- **Results widen by these rules automatically.** Bindings without a
  declared type take the widened type. Fields, parameters and returns
  take their declared one, which is where rounding is required.

### 4. Representation and speed

The compiler chooses the representation from `P`, statically:

| Precision | Stored as | Operations |
| --- | --- | --- |
| P ≤ 18 | `int64`, scaled by 10^S | Native, overflow-checked |
| P ≤ 38 | 128-bit integer (`__int128` in the generated C), scaled | Native or compiler built-ins |
| P ≤ 76 | 256-bit integer, as four 64-bit words | Generated straight-line code |

- **Values stay inline.** A `decimal` is a fixed-size value with no heap
  allocation, so records holding it keep ADR 0080's compact layouts.
- **Scale alignment is done at compile time,** where scales are known:
  multiplying by a constant power of ten.
- **Exactness is checked differentially.** Results are compared with an
  independent big-number implementation (Python's `decimal`, as
  hashlib checks std.crypto) on generated cases at every boundary.

### 5. Conversions

| Target | Rule |
| --- | --- |
| Text | `"{d}"` prints exactly with its scale (`149.9500`). `d.format(scale:)` rounds only through `.round` |
| From text | `decimal.parse[P, S](text)` gives a `ParseError` on too many digits, never rounding |
| JSON | Written as a JSON number with exactly the digits; read from the number's text, never through `float`. Too many digits for the field fails, naming the field |
| PostgreSQL `numeric` | ADR 0084's binary codec (base-10000 digits, weight, sign and scale), checked against `P` and `S` |
| SQLite | `decimal[P, S]` with P ≤ 18 binds and decodes as an `INTEGER` of 10^S units, so ordering and sums in SQL stay correct. The column's scale is part of the schema contract (ADR 0088). Larger precisions are refused for SQLite |

### 6. What isn't included

- **No arbitrary-precision type with no bound.** Every `decimal` has a
  declared `P`. A `BigDecimal` with no bound would allocate and could
  grow without limit.
- **No currency type.** `Money(amount:, currency:)` is an ordinary
  record. Converting currencies is the application's.
- **No `d` suffix on literals.** The expected type decides, as for every
  other literal. `0.08` where a decimal is expected is a decimal.

## Rejected alternatives

- **Decimal as a std record over `int`** (`Decimal(units:, scale:)`).
  It would have no exact literals, the scale would be checked at run
  time, and its arithmetic would need methods.
- **Decimal floating point** (IEEE 754 decimal64 or decimal128). Its
  results are rounded to the type's precision, not exact within a
  declared range. That suits scientific work, not money.
- **A default rounding mode.** Money has rules that vary by law and
  contract, so the code must state them.

## Slices and acceptance criteria

| Slice | What | Acceptance |
| --- | --- | --- |
| DE1 | `decimal[P, S]` up to P = 38; literals; `+`, `-`, `*`, comparisons; `.round`, `.div`, `.fit`; text and parse | Differential tests against an independent implementation at every scale boundary; overflow panics name the operation |
| DE2 | P ≤ 76; JSON; the SQLite mapping | JSON round trip exact for 76-digit values |
| DE3 | PostgreSQL `numeric` codec (with ADR 0084 PG2) | Round trip against PostgreSQL 19 for edge values: zero, negative zero, maximum scale, NaN refused |
| DE4 | Benchmarks against Go's shopspring/decimal, Rust's rust_decimal and C with `__int128` | Numbers with method |
