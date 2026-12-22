# What the compiler and language need for B9 (banking)

- **Status:** Research note, 2026-12-20. It lists gaps; it decides
  nothing. Each item becomes part of an ADR or an amendment before it is
  built.
- **Inputs:** ADR 0086 (decimals, Revision 2), ADR 0125 (std.xml), B9 in [next-batches](../next-batches.md), three outside
  reviews (2026-12-20), and the compiler as of main 378fc90a.

Each gap says what exists today, what is missing, which B9 items need
it, and how large and risky the work is. "Exists" was checked against
the code, not assumed.

## 1. Type system and syntax

### G1. Integer arguments in types: `decimal[P, S]`

- **Exists:** generic types take type arguments only (`TypeExpr::Applied`
  in `crates/syntax/src/ast.rs` holds `TypeExpr`s). Array lengths aren't
  in types.
- **Missing:** a type argument that is an integer literal (or a `const`),
  type identity that compares numbers, and result types computed from
  them (`decimal[Pa + Pb, Sa + Sb]`). Limited to `decimal`, as ADR 0086
  says: not general constant generics.
- **Needs it:** 9.1, and everything that uses decimals (9.3, 9.4, 9.6,
  9.8, 9.15).
- **Work:** parser, the self-hosted parser port (`compiler/`), checker
  type representation, unification, error messages that print the
  computed type, the editor grammar, `fastc symbols` and hover. Medium,
  low risk.

### G2. Decimal literals typed by context

- **Exists:** integer literals take their type from context; a literal
  with a point is always `float`.
- **Missing:** a literal with a point where a `decimal` is expected, read
  from its text exactly, refused when it has too many digits.
- **Needs it:** 9.1. **Work:** small, in the checker's literal typing.

### G3. Arguments that must be known when compiling

- **Exists:** `const` values; ordinary arguments are values at run time.
- **Missing:** builtin methods whose argument decides the result's type:
  `round(scale: 2, mode:)`, `div(b, scale: 4, …)`, `mul(b, precision:,
  scale:, …)`. The checker must require a literal or `const` there and
  read its value.
- **Needs it:** 9.1. **Work:** small to medium, and reusable for
  `xml.Path` and other literal-only arguments (G9).

### G4. Generic numeric code and currencies in types: `Money[MVR]`

- **Exists:** operators for user types (ADR 0120), not generic;
  interfaces without `Self` or constants.
- **Missing:** B8.2's decision (`Self` in interfaces, generic operators,
  or conversion functions); a currency as a type argument that holds no
  value (a phantom type); and a way for a currency type to give its
  scale and code (associated constants), so `Money[USD]` has 2 decimals
  and `Money[JPY]` none, while `Money[USD] + Money[MVR]` is refused.
- **Needs it:** 9.3. **Work:** large, and the riskiest item here: it
  touches interfaces, generics and specialization. A smaller first step
  is a fixed scale per money type (`Money[C]` holding `decimal[18, 4]`),
  which needs only phantom type parameters.

### G5. Sensitive data classes

- **Exists:** `Secret[T]` is `opaque without(Data, Eq, Hash, Log)`;
  `without(…)` spreads to every type holding it; `Log` and `Show` gate
  logs, prints and interpolation; `visible:` rules gate JSON fields
  (ADR 0061).
- **Missing:** a class of values (account numbers, card numbers,
  personal data) that may be shown, logged or encoded only through a
  named masking rule (`mask: last4`), not refused outright like
  `Secret`. In practice: a std type such as `Sensitive[T, Rule]`, or a
  per-field `redact:` clause beside `json(…)`, that derives masked
  `Log`/`Show`/`Encode`, plus checks that error values built from such
  fields stay masked.
- **Needs it:** 9.5, then 9.6–9.8. **Work:** medium. It reuses the
  capability machinery, so it is mostly a design question.

### G6. Library types a `for` can loop over

- **Exists:** `for` over ranges, arrays, maps and strings, and the
  compiler-known `rows[T](db, q)`, accepted only as a loop's iterable and
  released on every way out of the loop.
- **Missing:** `for item in reader` for XML readers, and later CSV,
  fixed-width files and statement streams.
- **Options:**
  1. Make each reader compiler-known, like `rows`. Small and fast, but
     every new format needs compiler work.
  2. A general protocol: an interface with `next() -> T? fails E`,
     lowered to a loop, with cleanup on every exit.
- **Recommendation:** option 1 for X4, and an ADR for option 2 before a
  third reader appears. **Needs it:** 9.4, 9.8, 9.11, 9.14.

### G7. Values valid only in one iteration

- **Exists:** `region` blocks refuse values escaping them (O5), and
  `borrow` parameters are checked to be only read (O2b).
- **Missing:** the same escape check for a loop variable that views a
  reused buffer (ADR 0125 section 5), with `detach()` to keep a copy.
- **Needs it:** 9.4, 9.8. **Work:** small to medium, reusing the region
  escape analysis.

### G8. Calls a program must make: `reader.finish()`

- **Exists:** the linear check (ADR 0067 O6, `crates/check/src/linear.rs`)
  follows each `std.memory` block along every path and refuses leaks,
  double frees and uses after free.
- **Missing:** the same path analysis for "obligation" values: a reader
  whose loop ended normally must reach `finish()` or `close()`. Later
  uses: a ledger posting that must be balanced and committed, an
  outbox entry that must be published.
- **Needs it:** 9.6 (ADR 0125 replaced the XML reader's `finish()` with
  a `for` whose `?` covers every step, as `rows` does, so XML no longer
  needs it). **Work:** medium. It generalizes O6 from
  one std type to types that declare the calls ending them, which needs
  syntax and an ADR (for example a `linear(finish, close)` clause after a
  std type's fields).

### G9. Arguments that must be literals, checked when compiling

- **Exists:** `sealed literal` records (std.sql's `Sql`) take only string
  literals without holes; `Uuid` literals are parsed when compiling
  (ADR 0100 U3); `sql` blocks are scanned and checked against the
  schema.
- **Missing:** `xml.Path` as a sealed literal type whose literal is
  parsed by the path grammar when compiling, plus `params:` checked
  against the `$names` in the literal (ADR 0125 section 3).
- **Needs it:** 9.4. **Work:** small. Each such check is compiler-known
  today; letting std declare literal validators would be a separate,
  larger ADR.

## 2. Checker analyses

### G10. Effect classes

- **Exists:** `crates/check/src/effects.rs` gives syntactic may-effects
  (not a proof); ADR 0085 proposes database effects and
  `transaction … retry N` for bodies proven safe to repeat.
- **Missing:** effect classes that separate:
  - database-local effects (undone by rollback);
  - idempotent external effects (safe to repeat with a key);
  - irreversible external effects (an HTTP call that sends a payment);
  - reads of the clock and of randomness.

  std functions declare their class, and the checker infers it through
  calls. Retry is refused when a body may have an irreversible effect,
  and std.rules refuses clock, randomness and I/O.
- **Needs it:** 9.2, 9.7 (rules), 9.10. **Work:** large. It is the core
  of ADR 0085, and it also unblocks workflows.

### G11. A second data format beside JSON

- **Exists:** `json(…)` options (`crates/check/src/json_options.rs`) and
  direct typed decoding from derived code (`crates/check/src/derive.rs`,
  `derive/options.rs`).
- **Missing:** an `xml(…)` clause and derived XML decoders and encoders,
  with ADR 0125 section 1's cardinality rules. Better: one format-clause
  framework that JSON, XML and later CSV share, so each new format
  doesn't copy the derive code.
- **Needs it:** 9.4, 9.11 (CSV and fixed-width). **Work:** large. The
  JSON performance work (specialized record readers, 2026-12-20
  research) should land in the shared part first.

### G12. Exact numbers in `sql` blocks

- **Exists:** `sql` blocks checked against the migrated schema, column
  types read from the engine, `numeric` refused for PostgreSQL.
- **Missing:** knowing which SQL expressions are exact, which are
  approximate (`REAL`, `TOTAL()`, float division), which may overflow
  (`SUM` over integers), and where the database rounds or changes scale.
  Then a refusal when an approximate value would reach a `decimal`.
- **Needs it:** 9.15, 9.1's database slice. **Work:** medium, per engine.

### G13. Decimal rules in the checker

- **Missing:** result types for every operator (ADR 0086 sections 3 and
  Revision 2), refusals with help (`/`, assignment narrowing scale,
  past 76 digits), and constant folding of scale changes.
- **Needs it:** 9.1. **Work:** medium. It is mostly table work, and
  differential tests catch mistakes.

## 3. Emitter and runtime

### G14. Integer arithmetic wider than 64 bits

- **Exists:** `__int128` only in std.par's C (`runtime/src/par.c`,
  `crates/emit_c/src/par.rs`). No 128-bit integer type in the language.
- **Missing:** checked 128-bit arithmetic in emitted C, and one shared
  multiword library over unsigned 64-bit words: checked add and
  subtract, full multiplication, division with remainder, powers of
  ten, scale adjustment, comparison and overflow detection, with
  straight-line forms for 64 and 128 bits. Working widths exceed storage
  widths (ADR 0086, sixth review): 18-digit decimals need up to 192 bits
  of intermediate, 38-digit ones up to 384, 76-digit ones about 768.
  Allocation and wide sums use the same routines. Also power-of-ten tables and exact decimal parsing and
  formatting (never `strtod`).
- **Needs it:** 9.1. **Work:** medium, but runtime C, so it falls under
  security-guidelines section 8: a security review, plus a differential
  test against Python's `decimal` over millions of cases, with an
  overflow check on every path.
- **Portability:** `__int128` is missing on 32-bit targets and in MSVC.
  The runtime needs a portable fallback or must refuse those targets.

### G15. Streaming file reads

- **Exists:** std.fs reads and writes whole files only. std.net has
  sockets.
- **Missing:** an opened file read in pieces, with a fixed buffer,
  closed on every way out (as `rows` releases its statement), and a
  buffered reader shared by XML, CSV and fixed-width readers.
- **Needs it:** 9.4 (X4), 9.8, 9.11. **Work:** medium, under section 8
  (std.fs).

### G16. An XML parser in the runtime

- **Missing:** a well-formedness and namespace parser with ADR 0125's
  limits, the 16-byte index entry, fuzzing (the project has no
  `cargo fuzz` target yet), and a W3C conformance comparison.
- **Needs it:** 9.4. **Work:** large, under section 8.

### G17. Parallel workers that take shared values

- **Exists:** std.par P0/P1 workers take plain values. ADR 0117 P2 is
  planned.
- **Missing:** counted values (strings, arrays of records) in workers,
  for parallel reconciliation (9.8) and parallel XML decoding (ADR 0125 X8).
  Wide decimal accumulators (ADR 0086 Revision 2) in `par.sum`.
- **Needs it:** 9.8, X8. **Work:** large (ADR 0117 P2).

### G18. Bindings for TLS, certificates and HSMs

- **Exists:** `extern` C interop (ADR 0042) and the extern-block audit.
- **Missing:** maintained bindings for a TLS library, X.509 path
  validation and PKCS #11, with their memory and error models wrapped
  safely.
- **Needs it:** 9.12, and external integrations generally. **Work:**
  large, and the highest security risk in B9. Each gets its own ADR and
  security review.

### G19. Durable execution state

- **Exists:** resumable frames for functions that reach `sleep`
  (ADR 0107 C1). Frames live in memory.
- **Missing:** serializing a frame to storage, versioning it across
  program changes, and replaying deterministically. That needs G10's
  effect classes to know which steps can be repeated.
- **Needs it:** 9.10. **Work:** research first; the largest item here.

## 4. Tooling

### G20. Showing inferred types

Decimal results widen automatically, so people and agents need to see
them: hover and `fastc symbols --locals` print `decimal[22, 4]`, and
error messages show both sides' types with the widening rule that
produced them.

### G21. Editors, agents, recipes and property tests

- The editor grammar gains `decimal[P, S]` and the `xml(…)` clause.
- `fastc docs` lists the decimal methods and std.xml.
- The agent guide and recipes (`money_totals`, `invoice_split`,
  `xml_feed`, `statement_import`) include their rejection cases.
- Property tests (ADR 0101) gain decimal generators that cover
  boundaries.

### G22. Generating types from XSD

`fastc xml types schema.xsd` (ADR 0125 X7) writes record types with
`xml(…)` clauses from a schema, so ISO 20022 types are generated, not
hand-written. It is research first: XSD's model is larger than Fastc's
records.

## 5. Order

| Layer | Compiler and runtime work | Unblocks |
| --- | --- | --- |
| 1 | G1, G2, G3, G13, G14 | decimals (9.1) |
| 1 | G10 (first slice: effect classes and retry refusal) | 9.2 |
| 1 | G15 | streaming formats |
| 2 | G11, G16, G9, G6 (compiler-known reader, as `rows`), G7 | std.xml (9.4), `std.encoding` (9.14) |
| 3 | G5, G18; G8 before the ledger | sensitive data (9.5), TLS (9.12) |
| 4 | G4 (after B8.2) | money (9.3) |
| 5 | G12, G17 | 9.15, reconciliation (9.8) |
| 6 | G19, G22 | workflows (9.10), generated ISO 20022 types |

The first batch the reviews recommend fits layers 1 and 2: decimals up
to 38 digits with exact arithmetic, rounding, checked forms, exact sums
and allocation, database and serialization mappings, then the XML parser
with namespaces and typed decoding. That is G1–G3, G13, G14 and G11/G16. Storing decimals up to 38 digits
in 128 bits still needs G14's multiword routines up to 384 bits for
products and division, so the library is built whole in that batch,
with only 256-bit storage (P ≤ 76) left for later.
