# ADR 0086: Exact decimal arithmetic

- **Status:** Accepted in direction 2026-12-14 (the owner's review),
  with *Revision 1*'s rules as acceptance tests. *Revision 2*
  (2026-12-20, banking) and *Revision 3* (2026-12-21, contracts and
  remaining gaps) are Proposed. Slice DE1 is implemented, experimental
  (2026-12-25), and so is DE2's JSON: see *DE1 as built* and *DE2: JSON
  as built* at the end. The rest of DE2, DE3 and DE4 are not.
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
total = price * quantity              # decimal[22, 4]: `quantity` is bound to 12, two digits
tax = (total * 0.08).round(scale: 2, mode: HalfEven)   # decimal[24, 6] rounded to decimal[21, 2]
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
| `a * n`, `n` an integer | scale `Sa`, precision `Pa + D(n)` | Exact. `D(n)` is the digits of `n`'s range: 19 for `int` and `i64`, 3 for `u8`, 10 for `i32`. For a literal, or an immutable binding of one, it is the digits of the value |
| `a.round(scale: T, mode:)` | scale `T`, precision `(Pa - Sa) + 1 + T` | The `+ 1` holds a carry: `9.99` rounded to one place is `10.0` |
| `a / b` | **refused** | Division can't be exact in general, so it must say how to round: `a.div(b, scale: 4, mode: HalfEven)` |
| `a == b`, `a < b` | `bool` | By value: `1.50 == 1.5` |
| assigning to `decimal[P, S]` | | **Allowed** when the value's scale ≤ `S` and its integer digits fit (`Pa − Sa ≤ P − S`), widening exactly (corrected after a sixth review: `decimal[5, 2]` into `decimal[5, 4]` is refused, since `999.99` doesn't fit in `9.9999`). **A narrower scale needs `.round(scale:, mode:)`.** A value that may exceed `P` digits needs `.fit(P, S)` |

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
- **No `d` suffix on literals** (superseded 2026-12-21: the owner added
  one, see *Owner decision: the `d` suffix* below). The expected type decides, as for every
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

## Revision 1 (2026-12-14, after the owner's review)

- **The multiplication rule was inconsistent** with the worked example,
  which used 3 extra digits where the table said 19. `D(n)` above fixes
  it with the integer's range, and the example now follows it. The
  `round` row gives the rounded type's rule, which was missing.
- **Intermediates are wider than results.** A product or quotient is
  computed in the next representation up (64-bit operands in 128 bits,
  128 in 256), then checked against its result type. So an intermediate
  never overflows when the result fits.
- **Negative values round by these definitions:**
  - `Up` is away from zero, and `Down` toward zero;
  - `Ceiling` is toward +∞, and `Floor` toward −∞;
  - the `Half` modes compare the discarded part's magnitude with one
    half.

  For example, `-2.5` rounds `HalfEven` to `-2`, `HalfUp` to `-3`,
  `Ceiling` to `-2` and `Floor` to `-3`.
- **Equal values hash equally,** whatever their scales: `1.50` and `1.5`
  hash after trailing zeros are removed, so `decimal` keys in maps agree
  with `==`.
- **Values out of range from PostgreSQL** fail with `Column`, naming the
  value's digits and the target's `P` and `S`. That covers more than 76
  digits, more digits than the target allows, `NaN`, and `±Infinity`
  (PostgreSQL 14 and later). They are never rounded.
- **SQLite arithmetic on scaled integers** happens in the database,
  outside Fastc. If it overflows 64 bits, SQLite gives a `REAL`. Decoding
  a `REAL` into a `decimal` fails with `Column`, so the overflow is
  reported, never silently rounded. The guide recommends `STRICT` tables
  with `INTEGER` columns, and aggregating in Fastc when a sum may exceed
  about 9.2 × 10¹⁸ units.
- **A literal suffix is left open.** It would be needed only where the
  expected type doesn't reach a literal. If cases show up in DE1's tests
  or in trials, a suffix is added by amendment.

Each item is an acceptance test in DE1 to DE3.

## Revision 2 (2026-12-20, proposed: banking needs)

B9 in [next-batches](../next-batches.md) starts with this ADR. A review
against payment and accounting code found these gaps. Nothing above
changes; each item adds to it.

- **Splitting an amount exactly.** `a.split(n)` gives `n` values of
  `a`'s type that sum to `a` exactly: the remainder goes one unit
  (10^-S) at a time to the first parts. `a.allocate([3, 1, 1])` splits by
  integer weights in the same way. Dividing a bill or an interest
  payment then never loses or invents a unit, and code doesn't need
  `.div` and a correction step.
- **Minor units.** `d.units() -> int` (for P ≤ 18) and
  `decimal[P, S].from_units(n)` convert to and from the integer count of
  10^-S, for card networks and messages that carry amounts in cents.
  `from_units` panics when `n` exceeds `P` digits.
- **Overflow as a value.** Besides `.checked_fit`, `a.checked_add(b)`,
  `checked_sub` and `checked_mul` return an optional instead of
  panicking. That matters only past the representations' limits, but
  limit checks in payment code need it.
- **Aggregates.** `xs.sum()`, `min` and `max` over `[decimal[P, S]]` are
  exact. `sum` has type `decimal[min(P + 19, 76), S]` and panics past
  76 digits. Exact addition is associative, so a std.par reduction
  (ADR 0117) gives the sequential result bit for bit.
- **JSON amounts as strings.** Many payment APIs send `"amount":
  "149.95"`. Decoding a `decimal` field accepts a JSON string holding a
  plain decimal number (sign, digits, optional point, no exponent), with
  the same digit checks as a number. The `json(...)` clause gains
  `decimals: string` to encode them as strings. The default stays a
  number.
- **Formatting.** `d.format(group: ",")` adds thousands separators.
  Locale formats stay in the application.
- **Money.** Section 6 keeps `Money` an ordinary record. B9.3 asks for
  currencies in the type (`Money[MVR]`, refusing a sum across
  currencies). That needs B8.2's decision on `Self` or generic
  operators, so it will be a separate ADR, and it may amend section 6.

After an outside review (same day):

- **The addition rule, exactly.** For `a + b` and `a - b`:
  `S = max(Sa, Sb)` and `P = max(Pa - Sa, Pb - Sb) + S + 1`. The `+ 1`
  holds the carry: `decimal[5, 2] + decimal[5, 2]` is `decimal[6, 2]`
  (999.99 + 999.99 = 1999.98). That replaces section 3's "precision
  enough for the carry".
- **Products past 76 digits are refused when compiling.** When
  `Pa + Pb > 76` (or `Pa + D(n)` for an integer), `a * b` is a compile
  error. It names the would-be precision and shows the form that says
  the result's type:

  ```fastc
  r = a.mul(b, precision: 38, scale: 8, mode: HalfEven)
  ```

  `mul` computes the exact product in a wide enough intermediate (up to
  152 digits, 512 bits) and rounds once. If the rounded value still
  doesn't fit `precision`, it panics; `checked_mul(b, precision:, scale:,
  mode:)` returns an optional instead. Likewise a sum past 76 digits
  is refused when compiling and needs `.fit`. Section 3's "overflow can
  only happen past `P = 76`" is withdrawn: past 76, the program doesn't
  compile.
- **Division by zero.** `a.div(b, …)` panics on a zero divisor, naming
  the operation, as integer `//` does. `a.checked_div(b, …)` returns
  `none` for a zero divisor or a quotient that doesn't fit.
- **Recoverable forms, collected.** The `checked_` forms are
  `checked_add`, `checked_sub`, `checked_mul`, `checked_div`,
  `checked_fit` and `checked_round`. Each returns an optional and never
  panics. A typed error enum instead of an optional is left to the
  first trials.
- **XML.** ADR 0125's Revision 1 maps `decimal[P, S]` from element and
  attribute text, with the JSON rules.

After a third outside review (same day):

- **Remainder policy is stated, never assumed.** `split` and `allocate`
  take `remainder:`, with no default, as rounding takes `mode:`:

  ```fastc
  parts = amount.split(3, remainder: First)                       # 33.34, 33.33, 33.33
  shares = amount.allocate([3, 1, 1], remainder: LargestFraction)
  ```

  - `First` and `Last` give the leftover units (10^-S each) one at a
    time in input order or in reverse.
  - `LargestFraction` gives them to the largest fractional entitlements,
    ties in input order. `LargestWeight` gives them to the largest
    weights, ties in input order.
  - A negative amount is split as its magnitude, then every part takes
    the sign. A zero weight gets zero.
  - `n <= 0`, an empty weight list, a negative weight and weights summing
    to zero panic, naming the call; `checked_split` and
    `checked_allocate` return `none` instead.
  - The result has `n` (or the weights' count) parts. Parts may be zero
    when there are more parts than units.
- **Sums don't depend on order.** `sum` and std.par reductions add into
  an accumulator at least 64 bits wider than the representation (128 bits
  for P ≤ 18, 192 for P ≤ 38, 320 for P ≤ 76), so no array that fits in
  memory can overflow it. Only the final value is checked against the
  result type. The same input then gives the same value, or the same
  panic, in any order and on any number of threads, and
  `[max, max, -max].sum()` is `max`.
- **Additions past 76 digits** are refused when compiling, like products,
  and need a stated result type: `a.add(b, precision: 76, scale: 20)`,
  `a.sub(…)`, or `checked_add` and `checked_sub` with the same
  arguments. The earlier text pointing to `.fit` is withdrawn, since the
  addition couldn't compile for `.fit` to apply.
- **Division, exactly** (corrected after a fourth review). `a.div(b,
  scale: T, mode:)` computes the exact quotient and rounds it once:
  - With `e = T − Sa + Sb`: if `e ≥ 0`, it divides `a × 10^e` by `b`;
    if `e < 0`, it divides `a` by `b × 10^(−e)`. Either way the quotient
    and remainder are exact integers, and `mode` rounds using the
    remainder.
  - The intermediate's width is computed when compiling from the
    operands' precisions and the exponent (a numerator of up to 76 + 152
    = 228 digits, about 760 bits). The runtime does long division over
    as many 64-bit words as that needs. No fixed width such as 512 bits
    is assumed.
  - The result type is `decimal[(Pa − Sa) + Sb + T + 1, T]`. The `+ 1`
    holds a carry from rounding: `9.99.div(1, scale: 0, mode: HalfEven)`
    is `10`, which `decimal[2, 0]` holds and the earlier formula's
    `decimal[1, 0]` didn't. When that precision exceeds 76,
    `precision:` must be given, and a quotient that doesn't fit panics
    (`checked_div` returns `none`; `try_div` fails, see below).
  - Acceptance tests: the carry case above, every `e` sign, the widest
    numerator, and a zero divisor.

Readability (same day):

- **Rounding policies are values.** `std.decimal`'s
  `Rounding(scale: int, mode: RoundingMode)` names a policy once, as a
  `const`. `round`, `div`, `mul`, `add`, `split` and `allocate` take it
  in place of `scale:` and `mode:` (`split` and `allocate` don't: see
  below):

  ```fastc
  const cents = Rounding(scale: 2, mode: HalfEven)

  tax = (total * rate).round(cents)
  share = amount.div(3, cents)
  ```

  The scale decides the result type, so the policy must be a `const` or
  a literal (gap G3); a policy value computed at run time is refused.
  Every rounding still names its rule, now by the constant's name. The
  spelled-out form, `round(scale: 2, mode: HalfEven)`, stays for one-off
  calculations.
- **Names for decimal types.** ADR 0127's aliases
  (`alias Amount = decimal[18, 2]`) give a repeated type one name.

After a fourth outside review (same day):

- **`split` and `allocate` keep the amount's scale.** They take only
  `remainder:`, never a rounding policy: the parts always have the
  amount's type and add up to it exactly. To split at a smaller scale,
  round the amount first.
- **Errors that say what went wrong.** Beside the `checked_` forms
  (optional results), `try_add`, `try_sub`, `try_mul`, `try_div`,
  `try_fit` and `try_round` fail with
  `DecimalError = Overflow(operation: str) | DivisionByZero | Inexact(digits: int, allowed: int)`,
  so a service can tell bad data from an arithmetic limit. Scale and
  precision mistakes stay compile errors, so they aren't variants.
- **Reading decimal text, exactly:**
  - Leading zeros don't count as digits: `007.50` is `7.50`.
  - Trailing zeros past the scale are accepted when they are zeros:
    `1.2300` reads into `decimal[18, 2]` as `1.23`. `1.2301` is
    `Inexact`. A format that requires an exact scale says so
    (`json { decimals exact }`, `xml` the same).
  - Exponents are accepted in JSON numbers and XML text when the value
    is exact at the scale (`1.5e2` is `150.00`), and refused otherwise.
    `decimal.parse` takes no exponent.
  - Negative zero reads as zero and prints as `0.00`.
  - Whitespace follows the format: JSON allows none inside a number,
    XML trims it (ADR 0125 section 1), `decimal.parse` allows none.
- **`fit` and `round` stated.** `fit(P, S)` panics when the value
  doesn't fit; `checked_fit` gives `none` and `try_fit` fails with
  `Inexact` or `Overflow`. `round(s)` with `s` larger than the value's
  scale is refused when compiling: assignment already widens exactly.
- **A literal suffix.** The fourth review recommends one before decimals
  reach Preview, for constants without an expected type
  (`rate = 0.075` is a `float`). Still open (question 2), now with that
  recommendation; the mixed-type refusal's help will point at the
  declaration either way.

After a fifth outside review (same day):

- **More recoverable forms:** `try_split`, `try_allocate` and `try_sum`
  fail with `DecimalError` where `split`, `allocate` and `sum` would
  panic.
- **Exponents depend on the format.** JSON numbers may use one when the
  value is exact at the scale. XML decimal text may not, since XML
  Schema's `decimal` has none; `decimals exponent` allows it for
  documents that aren't schema-checked (ADR 0125 section 7). The
  exponent's size is checked before any power of ten is computed, so
  `1e999999999` fails at once.
- **Format options compose:** `decimals string`, `decimals exact` and
  `decimals exponent` may be combined (`decimals string exact`). String
  is about how a value is written; exact and exponent are about what is
  accepted.
- **The suffix recommendation, made concrete** (adopted 2026-12-21): `0.075d` would be an
  exact decimal literal whose type is the smallest that holds it
  (`decimal[3, 3]`; corrected after the sixth review, below), usable where no decimal type is expected. A declared
  type still decides when there is one. This remains the owner's
  decision (question 2).


After a sixth outside review (same day):

- **Widening checks integer digits.** The assignment rule in section 3
  now says so: a value fits `decimal[P, S]` when `Sa ≤ S` and
  `Pa − Sa ≤ P − S`. Equal precision with a larger scale is narrowing,
  not widening. Acceptance: `decimal[5, 2]` into `decimal[5, 4]` is
  refused with `.fit` in the help.
- **A suffixed literal's type keeps its written scale,** and a leading
  zero is not a digit:

  | Literal | Type |
  | --- | --- |
  | `0.075d` | `decimal[3, 3]` |
  | `0.01d` | `decimal[2, 2]` |
  | `1.25d` | `decimal[3, 2]` |
  | `149.9500d` | `decimal[7, 4]` |
  | `12345.67d` | `decimal[7, 2]` |

  The table becomes compiler acceptance cases. The literal never passes
  through binary floating point. The sixth review also recommends the
  suffix; it remains the owner's decision (question 2).
- **Intermediate widths, stated.** Storage width is not working width:
  two 38-digit coefficients multiply to 76 digits even when the rounded
  result fits in 38. Conservative working widths:

  | Largest operand precision | Stored in | Exact product | Division numerator |
  | --- | --- | --- | --- |
  | 18 | 64 bits | 128 bits | up to 192 bits |
  | 38 | 128 bits | 256 bits | up to 384 bits |
  | 76 | 256 bits | 512 bits | up to about 768 bits |

  One shared multiword library over unsigned 64-bit words provides
  checked add and subtract, full multiplication, division with
  remainder, powers of ten, scale adjustment, comparison and overflow
  detection, with straight-line forms for 64 and 128 bits. Allocation,
  wide sums and later big integers reuse it (gap G14).
- **`InvalidArgument` joins `DecimalError`:**
  `DecimalError = Overflow(operation: str) | DivisionByZero | Inexact(digits: int, allowed: int) | InvalidArgument(reason: str)`.
  It covers a split count of zero or less, an empty weights array,
  a negative weight, a zero total weight, and a part count above
  `max_parts:` (default 1,048,576), so a count read from untrusted input
  can't request an unbounded allocation. `split` and `allocate` panic
  in the same cases, naming the call; `try_split` and `try_allocate`
  fail with `InvalidArgument`.
- **Allocation's invariants are acceptance tests,** over generated
  cases: the parts add up to the amount; a zero weight gets zero; every
  part has the amount's scale; a negative amount gives parts of its
  sign; equal fractions are broken by the `remainder:` rule, then by
  position, deterministically; `amount × weight` and the weight total
  are computed in the multiword library, so no intermediate overflows
  silently even when each part fits the amount's type.
- **Accumulator and result are distinct.** A sum's accumulator is wider
  than its result type (as above); only the returned value is checked
  against the declared type. Acceptance includes
  `[max, max, -max].sum()` giving `max`, and the same value, or the same
  failure, on 1, 2 and 64 threads.

## Revision 3 (2026-12-21, proposed: contracts and remaining gaps)

Written with ADR 0128 (contracts, proposed). Nothing above changes;
each item adds to it.

- **Integer literals where a decimal is expected.** `0`, `100` and
  `-5` are exact decimals there, with scale 0, so `amount > 0` and
  `balance >= 100` need no point. A float value is still never
  converted.
- **Decimals in contracts.** ADR 0128's clauses may compare and do
  exact arithmetic on decimals; a clause may not call `round`, `div` or
  `mul` with a policy (a clause states a rule, it doesn't choose one),
  but may call a pure function that does. Because `+`, `-` and `*` are
  exact, an `ensures` such as `result + amount == balance` is a true
  statement about the values, with no rounding to argue about.

  ```fastc
  # Proposed syntax (ADR 0086, ADR 0128): not implemented.
  alias Amount = decimal[18, 2]

  fn debit(balance: Amount, amount: Amount) -> Amount
      requires amount > 0
      requires balance >= amount
      ensures result >= 0
      ensures result + amount == balance
  {
      return (balance - amount).fit(18, 2)
  }

  type Account(balance: Amount, limit: Amount)
      where limit >= 0
      where balance >= -limit
  ```

  Here `balance - amount` has type `decimal[19, 2]` (the carry digit)
  and `.fit` narrows it. With the requirements as facts, the prover
  knows the difference lies in `[0, balance]`, so the `.fit` check is
  proved and dropped.
- **Decimal facts for the prover.** For P ≤ 18 a decimal is a scaled
  `int64` (section 4), so ADR 0128 section 6's interval rules apply to
  its units unchanged, after aligning scales at compile time.
  Comparisons and `+`, `-` of decimals of P ≤ 18 give facts, and so does
  their result even when it is wider: the prover keeps decimal bounds as
  128-bit integers, so `balance - amount` above (`decimal[19, 2]`, past
  `int64`'s range) gets the interval `[0, balance]` and its `.fit(18, 2)`
  is proved. Other wider decimals give facts only from literals and
  `requires` clauses. A fact that isn't proved is checked, as for every
  other clause. **Acceptance test:** the `debit` example above compiles
  with no check at its `.fit` (shown by ADR 0129's `fastc explain
  checks`), and the same function without its `requires` keeps the
  check.
- **What `fit` and `checked_fit` mean under contracts.** A `fit` the
  prover proves can't fail costs nothing; one it can't prove is checked
  as now. Contracts never turn a `fit` into an assumption.
- **No `pow` or compounding function.** Interest compounding rounds at
  each period by the account's contract (daily, monthly, at a stated
  scale), so the rule belongs in the code: a loop that multiplies and
  rounds with a named policy each period. A built-in `pow` would have
  to pick a rounding point and hide it. Left out; reconsidered only for
  a case a loop can't express.
- **Logs and secrets.** A decimal logs and prints exactly at its scale,
  like text. A `Secret[decimal[…]]` (a salary, say) keeps std.secret's
  rules: it isn't printed or logged without `.reveal()`.
- **Forms and query strings.** `r.form()` and route query parameters
  decode a decimal field by `decimal.parse`'s rules (no exponent, no
  whitespace); a value with too many digits is a 400 naming the field,
  as a bad integer is.

Acceptance tests for Revision 3: integer literals in comparisons and
assignments; a `debit` whose `.fit` is proved (no check in the C, per
`fastc explain contracts`) and one whose `.fit` is checked; a `where`
rule broken by decoding JSON (the decoder's error, not a panic);
decimal form fields at every digit limit.

## Owner decision: the `d` suffix (2026-12-21)

Question 2 is answered: **the suffix is added, in DE1.** A number
written with `d` directly after it is an exact decimal wherever it
appears, with the type the sixth review's table gives.

```fastc
# As designed; `const` and literals are implemented, a policy like `cents` isn't.
const rate = 0.075d          # decimal[3, 3], exact, with no declared type
const fee = 2.50d            # decimal[3, 2]: the written scale is kept
const count = 12d            # decimal[2, 0]
tax = (total * rate).round(cents)
```

- **Where it applies.** Only to decimal-notation literals: digits, an
  optional point and digits, then `d` with no space (`1.25d`, `12d`,
  `1_000.50d`, with `_` separators as integer literals allow them). A
  hexadecimal, binary or octal literal never takes it: `0x1d` stays the
  integer 29. An exponent is refused (`1.5e2d`), as `decimal.parse`
  refuses one; write `150d`. A leading point (`.5d`) is refused like
  `.5`.
- **Sign.** `-0.5d` is unary minus applied to `0.5d`, as for every
  literal; its type is the literal's.
- **Its type** is the smallest that holds the written digits and keeps
  the written scale (the sixth review's table, as acceptance cases);
  leading zeros aren't digits. More than 76 digits is a compile error.
- **With an expected type.** Where a `decimal[P, S]` is expected, a
  suffixed literal is assigned by section 3's widening rule: it fits
  when its scale ≤ S and its integer digits ≤ P − S; otherwise the
  error names the scale and shows `.round(…)` or `.fit(…)`. Without the
  suffix, a literal still takes the expected decimal type exactly, as
  section 2 says; the suffix is needed only where nothing says decimal.
- **Never a float.** A `d` literal where a `float` is expected is
  refused with the same message as any decimal value
  (`.to_float()`), and `1.5` without the suffix stays a `float` where
  nothing says decimal.
- **Surfaces.** The lexer and its Fastc port (`compiler/syntax`,
  checked by `scripts/self-host-lexer.sh`), the formatter (keeps the
  literal's text), `fastc symbols` and `fastc docs` (constants show
  their decimal type), the VS Code grammar, and the agent guide
  (`rate = 0.075` is a `float`; write `0.075d` for money).

Acceptance (DE1): the sixth review's table; `0x1d` unchanged; `1.5e2d`,
`.5d` and a 77-digit literal refused; `-0.5d`; a suffixed literal
assigned to a narrower and to a wider decimal type; a suffixed literal
where a `float` is expected refused.

Open questions for the owner:

1. (Settled by the third review: the caller chooses, with no default.)
2. (Settled 2026-12-21: the `d` suffix is added; see above.)

## DE1 as built (2026-12-25, experimental)

Implemented: `decimal[P, S]` with P up to 38 (64-bit up to 18 digits,
128-bit past that); `d` literals and unsuffixed literals where a decimal
is expected or beside one; `+`, `-`, `*` and comparisons, with integers
too; `round`, `div`, `checked_div`, `fit`, `checked_fit`, `to_float`,
`units`, `abs`, `min`, `max`, `[decimal].sum()`; printing with width and
zero padding; reading text; constants, sorting, map keys, generics,
operational logs (as text, so no reader rounds them), `assert`, and
property tests' inputs (ADR 0101).

Where it differs from the text above:

- **Limits are 38, not 76,** wherever a rule says 76: literals, result
  types and `sum`, whose type is `decimal[min(P + 19, 38), S]`.
- **Reading text** is `text.to_decimal(P, S)`, giving an optional, instead
  of `decimal.parse[P, S]` and `ParseError`; `n.to_decimal(P, S)` converts
  an integer and panics when it doesn't fit.
- **Rounding modes are words after `mode:`,** read when compiling, with
  no import and no `RoundingMode` value. `Rounding` policies, and `round`
  taking one, aren't built.
- **`D(n)` for an immutable binding of a literal** is its type's digits
  (19 for `int`), not the value's. Only a literal written there counts
  its own digits. A constant is a literal.
- **Constants** hold decimal literals and their negation; decimal
  arithmetic in a `const` is refused.
- **`x += y` is refused** on a decimal, since the sum is wider than `x`;
  the error shows `x = (x + y).fit(P, S)`.
- **Not built:** `mul`, `add` and `sub` with a stated result, the other
  `checked_` forms and every `try_` form, `split`, `allocate`,
  `from_units`, `float.to_decimal`, `format`, and all of Revision 3 except
  integer literals and logs. SQL, `extern`, layouts and
  std.memory blocks refuse decimals when compiling.

Evidence: `scripts/decimal-differential.py` generates programs over
random and boundary types and values, runs each as a debug and as an
optimized build, and compares every result with Python's `decimal`
(`crates/cli/tests/decimal.rs` runs a part of it, and also holds the
log, `assert`, property-test and refusal cases);
tests/golden/decimals.fc and its rejection cases. The
browser build is compared with the native one on wasm32
(`decimals_are_the_same_in_the_browser` in crates/cli/tests/ui_views.rs).
Not run on AArch64 or a big-endian machine. The self-hosted
lexer and parser read decimals; the self-hosted checker skips files that
use them, on both sides of the comparison.

Security review of the runtime code (guidelines, section 8) by its
author, 2026-12-25; a reviewer who didn't write it is still wanted before
`main`. What was looked at: every power of ten's exponent is bounded by
the types the checker accepts (at most 38); `fc_dec_read` refuses a digit
before it could wrap, does no work past the text's length, and takes no
exponent; the text buffer (48 bytes) holds 39 digits, a sign and a point;
`fc_dec_div` returns before dividing by zero; `fc_dec_sum` counts wraps
instead of losing them. Magnitudes are unsigned, so nothing overflows a
signed integer except through the checked built-in.

## DE2: JSON as built (2026-12-25, experimental)

- **Written** as a JSON number with exactly the type's scale: `1.50`.
  That can't fail, so a type whose only numbers are decimals and
  integers encodes without an error.
- **Read** from the number's text, never through a float, in both of
  std.json's decoders. An exponent moves the point (`15e-1` is `1.5`).
  Zeros that don't count are free; any other digit the type has no place
  for is a `JsonError`. Nothing is rounded. The error gives the number
  and its byte position, as every JSON type error does; the table above
  asked for the field's name too, which std.json fills in only for forms.
- **A JSON string is refused** as a decimal: reading and writing amounts
  as strings is Revision 2's proposal, still undecided. A reader in a
  language whose JSON numbers are floats loses digits past about 15, so
  such a client needs a `str` field meanwhile.
- **Forms, `json(…)` clauses, `process.options()`, HTTP bodies and
  answers** follow, being the same code. **Query parameters** take what
  `text.to_decimal(P, S)` takes, optional or with a default; path
  parameters and arrays of decimals don't.
- **Forms take an exponent,** since they use JSON's grammar for every
  number. Revision 3's proposed rule for forms (`decimal.parse`, which
  has none) isn't what was built.
- **OpenAPI** gives `number` with the type's `minimum` and `maximum`, and
  no `multipleOf`: validators compute it in floats, where 0.07 isn't a
  multiple of 0.01.
- **Not built:** P past 38, SQLite's mapping, SQL parameters and rows
  (refused when compiling).

Evidence: 4,000 random JSON numbers with signs, fractions and exponents
against Python's `decimal`, and a property test that every value of four
types comes back equal through records, optionals, arrays and maps
(`crates/cli/tests/decimal.rs`); `tests/golden/decimals_json.fc` and
`decimals_routes.fc`, which also holds the query reader to
`to_decimal`'s answers.

Security notes on the reader (guidelines, section 8), by its author: an
exponent is compared with the 38 digits a type can hold before any digit
is written, so `1e999999999` allocates nothing; exponents past an `int`,
and sums that could pass one, are refused first; the text comes from the
grammar both decoders already check.

A second review, by an agent that hadn't seen the first (2026-12-25),
compared 1.38 million runtime operations with exact fractions under
UBSan, GCC and Clang, and 13,200 decoded numbers with Python's `decimal`,
with no difference; it found no memory, overflow or denial-of-service
defect. It found, and this batch fixed: a comparison of a decimal with an
integer variable was refused, and so was an integer or negative literal
where an optional decimal is expected. A review by a person is still
wanted before `main`.
