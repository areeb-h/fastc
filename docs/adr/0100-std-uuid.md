# ADR 0100: std.uuid, every RFC 9562 version, native in data

- **Status:** Accepted 2026-12-15, at the owner's request ("uuid all
  versions should be supported natively and really well"). Slices U1 to
  U4 are implemented (see "U1 as built" to "U4 as built"), and U5's
  measurements are recorded ("U5 as built").
- **Date:** 2026-12-15
- **Numbered 0100** because 0094 (std.fs paths), 0095 (measured
  meta-optimization), 0096 (native code generation) and 0097 (the
  self-hosted checker) are taken on branches, and 0098 (maps) and 0099
  (command-line options) are reserved.
- **Builds on:**
  - ADR 0083 (native data: type tables per engine, `sql { … }` binding);
  - ADR 0084 (PostgreSQL's `uuid`, section 4; PG2's binary codecs);
  - ADR 0056 and 0060 (JSON);
  - ADR 0062 (`builtin type`, `literal`);
  - ADR 0063 (`Log`);
  - the standard-library roadmap's SL6 (std.time, std.date, std.uuid),
    of which this is the UUID part.

## Context

Identifiers in web services and databases are increasingly UUIDs, and
since RFC 9562 (May 2024, which obsoletes RFC 4122) the time-ordered
v7 is the recommended key for new tables: it sorts by creation time, so
B-tree inserts stay local, unlike v4's random keys. Today a Fastc
program holds a UUID as `str`:

- nothing checks that it is one;
- it costs 36 bytes plus an allocation instead of 16;
- `==` compares text, so `"A…"` and `"a…"` differ;
- a PostgreSQL `uuid` column reads as text (PG1), and SQLite gets no
  mapping (`crates/data/src/sqlite.rs` refuses `DataType::Uuid`: "the UUID
  mapping for SQLite is decided with its std module"; U4 has since
  mapped it to a 16-byte BLOB).

`crates/data` already names `DataType::Uuid`, and ADR 0084 section 4
maps it to PostgreSQL's `uuid`, "16 bytes", waiting for this module.

Other ecosystems split UUID support across libraries of uneven quality:
Rust's `uuid` crate has every version behind feature flags; Go's
`google/uuid` has v1, v3 to v7; Python 3.14's `uuid` added v6 to v8
only recently. Common faults: v1 leaking the machine's MAC address,
v7 not monotonic within a millisecond, a v4 from a non-cryptographic
generator, and parsers accepting non-canonical text.

## Decision

### 1. The type

```fastc
import std.uuid.{Uuid, UuidError, v4, v7, parse}

type Order(id: Uuid, total: int)

fn main() fails UuidError {
    id = v7()
    same = parse("018f6e2c-1f3a-7b4c-9d2e-3f4a5b6c7d8e")?
    print(id, id.version(), id == same)
}
```

- `Uuid` is a `builtin type` of std.uuid: 16 bytes held by value as two
  `u64` (no allocation), in RFC 9562 byte order.
- It is `Eq` and `Hash` (by its 128 bits), and `Ordered` by its bytes
  as unsigned integers (RFC 9562 section 6.11), so v6 and v7 values
  sort by time.
- It is `Show` and `Log`: printed and logged as canonical text,
  `8-4-4-4-12` lowercase hexadecimal. A UUID is an identifier, not a
  secret. A program that wants one kept from logs holds it in a
  `Secret[Uuid]`.
- It is `Data`: JSON writes it as a string in canonical form, and reads
  only a string of the canonical length (either case), refusing the
  rest with a decode error naming the field.
- `Uuid` has no fields a program can read or set; `bytes()` gives its
  16 bytes, and `from_bytes` makes one.

### 2. Versions

Every version and both special values of RFC 9562 section 5:

| Function | Version | Contents | Notes |
| --- | --- | --- | --- |
| `v1()` | 1 | Gregorian time (100 ns), clock sequence, node | Node is 48 random bits with the multicast bit set (section 6.10), never a MAC address |
| `v3(namespace, name)` | 3 | MD5 of namespace and name | For compatibility; RFC 9562 prefers v5 |
| `v4()` | 4 | 122 random bits | From the operating system's CSPRNG (`getrandom`), as std.crypto's `random_bytes` |
| `v5(namespace, name)` | 5 | SHA-1 of namespace and name | |
| `v6()` | 6 | v1's fields reordered so it sorts by time | Same node rule as v1 |
| `v7()` | 7 | Unix time in milliseconds, then random | Monotonic within the process (section 4) |
| `v8(bytes)` | 8 | 122 bits the program chooses | Version and variant bits set over the given 16 bytes |
| `nil()` | | all zero | |
| `max()` | | all one bits | |

- `name` is `str` or `[byte]` (as built, a `[byte]` name goes to
  `v3_bytes` and `v5_bytes`: see "U2 as built"); `namespace` is a `Uuid`. The namespaces
  are std.uuid's `dns`, `url`, `oid` and `x500`.
- MD5 and SHA-1 are added to std.uuid's C shim for v3 and v5 only:
  - they are not exported, and not cryptography: RFC 9562 uses them to
    derive names, and std.crypto offers neither;
  - they are tested against RFC 1321's and FIPS 180's vectors and RFC
    9562 Appendix A's UUIDs.
- Also: `time_v7(ms)` and `time_v1(t)` make a time-based UUID for a
  given instant (for backfills and tests); a program never needs them for
  new identifiers.

### 3. Reading

- `parse(text) -> Uuid fails UuidError` reads canonical text only:
  - 36 characters with hyphens at 8, 13, 18 and 23, hex digits in either
    case;
  - braces, `urn:uuid:` and hyphenless forms are refused, each with an
    error saying which form it is and how to read it.
  - `parse_urn(text)` reads the `urn:uuid:` form, and `parse_hex(text)`
    32 hex digits without hyphens: those forms are accepted only where the
    program asks for them.
- `from_bytes(b: [byte]) -> Uuid fails UuidError` takes exactly 16.
- `UuidError` is `Length(found: int) | Character(at: int) | Form(message:
  str)`.
- `u.version() -> int` (0 to 15, from the bits), `u.variant() ->
  Variant` (`Ncs | Rfc9562 | Microsoft | Future`), `u.is_nil()`,
  `u.is_max()`.
- `u.time_ms() -> int?`: the Unix time in milliseconds of a v1, v6 or v7,
  and `none` for any other version.
- `u.to_str()` (canonical), `u.urn()`, `u.hex()` (no hyphens), `u.bytes()`.

### 4. Generation, done right

- **v7's order within a millisecond** follows RFC 9562 section 6.2,
  method 1, with a 12-bit counter in `rand_a`:
  - each new millisecond seeds the counter with random bits, its top bit
    clear so it has room to count;
  - each later UUID in the same millisecond adds one;
  - when the counter would overflow, the timestamp is moved one
    millisecond ahead rather than repeating.
  - A clock that goes backwards doesn't go back: the last timestamp is
    kept and the counter goes on.
  - So every `v7()` a process makes is greater than the one before.
- **v1 and v6** keep the Gregorian 100 ns count and the clock sequence by
  the same rule, the sequence starting random. Their node is chosen once
  per process at random, with the multicast bit set, so two processes
  don't collide by MAC address and no hardware address leaks.
- **Randomness** comes only from the operating system (`getrandom`, or
  `arc4random_buf` where that is the system's).
  - A program that has forked doesn't share counters with its parent:
    the generator state is per process and reseeded after `fork`.
  - std.http's `serve_workers` forks.
- **Workers and threads:** each process has its own state. Uniqueness
  across processes comes from the random bits (v4, v7) or the random
  node (v1, v6).

### 5. Literals checked when compiling

A string literal where a `Uuid` is expected is checked by the compiler
and becomes the value, with no parse at run time:

```fastc
fn admin() -> Uuid = "6ba7b810-9dad-11d1-80b4-00c04fd430c8"
```

A literal that isn't canonical is an error with `parse`'s message. A
`str` value still needs `parse`, which can fail. (ADR 0062's `literal`
marks a type made from a literal. `Uuid` isn't a record with a `str`
first field, so the compiler knows this one by its builtin mark.)

### 6. Data

| Engine | Column | Bound as | Read from |
| --- | --- | --- | --- |
| PostgreSQL | `uuid` | text in PG1, the 16 bytes in PG2's binary format | `uuid` only; a `text` column is refused unless the field is `str` |
| SQLite | `BLOB` of 16 bytes | the 16 bytes | a 16-byte BLOB; a TEXT column holding canonical text is read too, for databases that stored text, with any other value refused naming the column |

- Ordering is kept: a v7 key in either engine sorts in time order,
  because SQLite compares BLOBs bytewise and PostgreSQL's `uuid` compares
  the same way.
- `sql { … WHERE id = $id }` binds a `Uuid` by the engine's rule. The
  schema check (ADR 0083 DB3) accepts a `Uuid` field for a SQLite
  `BLOB` column, or a `TEXT` one with a note that it stores 36 bytes,
  and refuses it for an `INTEGER` column.
- A `table` record's key may be a `Uuid`. `insert` can't rely on the
  database's own key then, so the program gives it, usually `v7()`.
- `Value` (std.sql) gains no case: a `Uuid` is bound as `Blob` on SQLite
  and as text on PostgreSQL in PG1. PG2 replaces the text with its binary
  codec.

### 7. Performance

- Canonical formatting and parsing are table-driven, without
  allocation except the result `str`. `print` and JSON write straight
  into their buffer (ADR 0081).
- Comparison and hashing work on the two `u64`s.
- **Measured before release:**
  - generating each version;
  - formatting and parsing;
  - v7's rate under one process and under workers;
  - against Rust's `uuid` crate (v4, v7, parse, format), Go's
    `google/uuid` and C with `libuuid`, 30 repetitions.
  - Results are recorded with method, as for ADR 0081.

## Slices

| Slice | What | Acceptance |
| --- | --- | --- |
| U1 | `Uuid`, `nil`, `max`, `v4`, `v7`, `parse`, `from_bytes`, formatting, accessors, `Eq`/`Hash`/`Ordered`/`Show`/`Log`, JSON | RFC 9562 Appendix A's v4 and v7 examples; 10 million v7 in one process strictly increasing, including a clock set back; parse refusals for each form; JSON round trip and refusals |
| U2 | `v1`, `v3`, `v5`, `v6`, `v8`, namespaces, `time_ms`, `time_v7`, `time_v1`, MD5 and SHA-1 | Appendix A's v1, v3, v5, v6 and v8 values exactly; MD5 and SHA-1 vectors; v1 and v6 nodes have the multicast bit and differ between processes |
| U3 | Literals checked when compiling | A bad literal is an error naming the character; a good one has no run-time parse (shown in the C) |
| U4 | Data: SQLite BLOB(16) and TEXT, PostgreSQL `uuid` (text), schema checks, `table` keys | Round trips in both engines; ordering of v7 keys kept in both; refusals naming the column |
| U5 | Benchmarks against Rust, Go and libuuid | Numbers with method |

Each slice updates the guide, a recipe (a v7-keyed `table`),
capabilities (`uuid` std module, experimental), stability, the
feature matrix, the language spec (U3) and the CHANGELOG, as the
language change contract requires.

## U1 as built

- `std/uuid.fc` declares `export builtin type Uuid(hi: u64, lo: u64)
  sealed opaque`; `KnownType::Uuid` in `crates/check/src/builtins.rs`
  marks it, and gives its `HType` two properties no other type has yet:
  - `show`: the C function in its shim (`fastc_uuid_show`, std/uuid.c)
    that writes its text. The emitted descriptor carries it as
    `FcType.show`, and the runtime's formatter (runtime/src/fmt.c) calls
    it in place of the fields, so `print`, interpolation, widths
    (`{u:>40}`), arrays and std.log write 36 bytes straight into their
    buffer. Being opaque, it would give up `Data` and `Log` outside its
    module, and being sealed, `Decode`; a type with `show` keeps them
    (crates/check/src/sealed.rs).
  - `ordered`: `<` and `sort_by` compare its fields in order, so the
    unsigned `hi` and then `lo` give RFC 9562 section 6.11's byte order.
    `Ty::ordered_in` asks the type table; the emitter writes a
    `Uuid_cmp` as it does for tuples.
- JSON (crates/check/src/derive.rs): a type with `show` encodes with
  std.uuid's `json_quoted` and decodes a string with `json_value`, its
  refusal from `json_refusal` reported at the value's offset by
  std.json's `node_checked`, as every other JSON type error is (a form's
  field is named, a JSON body's error has the offset). The single-pass
  reader falls back to the tree for it.
- Generation (std/uuid.c): 64-bit draws from a 256-byte per-thread pool
  filled by `getentropy` (`arc4random_buf` on the BSDs and macOS), each
  draw wiped as it is handed out. v7 keeps the last millisecond and a
  12-bit counter per thread, as section 4 says. `fork` is seen by a
  `pthread_atfork` handler counting forks, not by `getpid`, which is a
  system call per UUID: with `getpid`, 10 million v7 took 0.99 s, 0.57 s
  of it in the kernel; with the handler, 0.03 s.
- Parsing and `bytes` are Fastc (std/uuid.fc); `to_str`, `urn` and
  `hex` interpolate, so they use the formatter's path.
- Tests: crates/cli/tests/uuid.rs (Appendix A's v4 and v7 examples, 10
  million `v7()` strictly increasing in a built program, each refused
  form, JSON both ways, shown, logged, sorted and hashed, refusals of
  `u.hi` and `Uuid(…)`), and tests/uuid/v7_state.c driving the v7 state
  with a clock the test sets: 10 million values with runs of 9000 in one
  millisecond (the counter fills) and the clock set back an hour, each
  greater than the last; a seeded counter's top bit clear; a forked
  child's random bits and v7 state its own.
- Not in U1 (U2 to U4 have since added them, below): `time_ms`, the
  namespaces, v1, v3, v5, v6, v8;
  literals checked when compiling (U3); database columns (U4; in U1 a `Uuid`
  in a `sql` block was refused as a record is); benchmarks (U5).
- `fastc docs --openapi` describes a `Uuid` as a string with the
  canonical text's pattern (crates/check/src/api.rs). A program built in
  partitions has a v4 pool per C unit that uses one; v7's state is in
  the unit holding `v7`, so its order is kept.

## U2 as built

- `v1()` and `v6()` take their 60-bit Gregorian timestamp from
  `fastc_uuid_ticks` (std/uuid.c), in 100 ns from `CLOCK_REALTIME`, by
  v7's rule: a later instant is used as it is, and the same instant or a
  clock that went back takes the last count plus one. So every v1 or v6 a
  process (thread) makes has a later time than the one before, and the
  clock sequence never needs to change: it is 14 random bits, and the
  node 48 random bits with the multicast bit set (section 6.10), both
  chosen at first use and again after `fork` (the same `pthread_atfork`
  count as v7's state). v1 and v6 share the count, the sequence and the
  node. Running ahead of the clock happens only past ten million a
  second, as v7 moves ahead when its counter fills.
- `v3` and `v5` hash the namespace's 16 bytes and the name with MD5 (RFC
  1321) and SHA-1 (FIPS 180-4), written in std/uuid.c and declared only
  in std/uuid.fc's private extern block, so no program can call them.
  **Deviation:** Fastc functions share a name only when their first
  parameters differ, so a `[byte]` name goes to `v3_bytes` and
  `v5_bytes`; `v3` and `v5` take a `str`.
- `v8(b)` requires exactly 16 bytes (`Length` otherwise) and sets the
  version and variant over them.
- `time_ms` reads the timestamp back for v1, v6 and v7, rounding down to
  milliseconds, also before 1970; any other version gives `none`.
- **Addition:** `time_v6(t)` alongside `time_v1(t)`, so Appendix A.5's
  v6 can be made exactly. Both take `t` in 100 ns since the Unix epoch
  (not since 1582, so it lines up with `time_ms`), and optional
  `clock_seq:` and `node:`, which default to the process's; out-of-range
  values fail with `Form`. `time_v7(ms)` takes random bits after the
  timestamp and doesn't touch `v7()`'s state.
- The namespaces are functions, `dns()`, `url()`, `oid()` and `x500()`
  (section 6.6's values).
- Tests: crates/cli/tests/uuid.rs gains Appendix A.1, A.2, A.4 and A.5
  and Appendix B.1 and B.2 exactly (B.2 through std.crypto's `sha256` and
  `v8`); v1's time never going back, v1 and v6 sharing a clock sequence
  and node, v6 sorting by time also before 1970; `time_ms` round trips;
  each out-of-range refusal; and two processes choosing different nodes,
  each with the multicast bit. tests/uuid/v7_state.c checks MD5 against
  RFC 1321's suite and SHA-1 against FIPS 180's examples (one block, two
  blocks, a million `a`s) and the empty message, a million v1 counts with
  the clock standing still and set back an hour, Appendix A.1's
  Gregorian count, and a forked child choosing its own node.

## U3 as built

- A string literal where a `Uuid` is expected (a parameter, a result, a
  declared variable, an array element, a field) is read by the checker
  (`crates/check/src/uuid_literal.rs`), with `parse`'s rules, and becomes
  the record of its two halves. The C holds the two `u64` constants
  (`UINT64_C(…)`; a `u64` past `int`'s range is now always written
  unsigned), and nothing parses at run time.
- A literal that isn't canonical is refused with `parse`'s own message:
  `Length`, `Character` (the help names the byte and the character), and
  the braces, URN and hyphenless forms. A string with `{…}` holes is
  refused, and a `str` value where a `Uuid` is expected says to use
  `parse(text)?`.
- The self-hosted checker (`compiler/check`) checks declarations only, so
  it has no expression path to change yet; the self-host scripts' output
  is unchanged.
- Tests: crates/cli/tests/uuid.rs runs literals in each position and
  checks the generated C has the constants and no `parse`, and each
  refusal; `uuid_literal.rs` has a unit test of the reader.

## U4 as built

- **SQLite.** A `Uuid` value in a `sql { … }` block is bound as its 16
  bytes (a BLOB; `crates/data/src/sqlite.rs` maps `DataType::Uuid` to
  `BLOB`, replacing DB0's refusal). A `Uuid` field or scalar reads a BLOB
  of exactly 16 bytes, or TEXT holding canonical text in either case;
  anything else fails with `Column`, naming the column and what it held
  (`is a BLOB of 15 bytes, not a Uuid …`). std.sqlite's `row_uuid` checks
  the storage and gives the 16 bytes, reading text through std.sql's C
  (`fastc_sql_uuid_text`, shared by both engines), and std.uuid's
  `row_value` makes the `Uuid`, so std.sqlite doesn't import std.uuid and
  a program that doesn't use UUIDs carries none of it.
- **Schema checks (SQLite).** A result column of class BLOB or TEXT into a
  `Uuid` is Unknown, checked on every row, with the reason in `fastc
  explain sql` ("a BLOB may be other than 16 bytes", "TEXT may be other
  than a UUID's canonical text"); INTEGER and REAL are refused. A `Uuid`
  bound into a TEXT, INTEGER or REAL column of a STRICT table is refused,
  since it is a BLOB.
- **`table` records.** A field, the key included, may be a `Uuid`. Its
  column must keep the 16 bytes as written to compare them as keys: BLOB
  affinity (`BLOB`, or no type) or NUMERIC affinity (`UUID`, which keeps a
  BLOB). **Deviation:** a TEXT column is refused for a `table` record's
  `Uuid` field, rather than accepted with a note: the record writes BLOBs,
  so `get` by a key stored as text would never match it. Text a database
  already holds is read with a `sql { … }` block. `insert` must name a
  BLOB key (only an INTEGER PRIMARY KEY is assigned by SQLite), so the
  program gives it, usually `v7()`, and `RETURNING` reads it back as a
  `Uuid`.
- **PostgreSQL.** A `Uuid` is bound as its canonical text (PG1's text
  format) and reads only a `uuid` column (OID 2950); `text` and any other
  type are refused naming the column, so text goes into a `str` and
  through `parse`. PG2's binary codec replaces the text.
- **Ordering.** v7 keys sort in time order in both engines, BLOBs
  comparing bytewise in SQLite and `uuid` comparing the same way in
  PostgreSQL (tested with keys made out of order in time).
- **Recipe.** `uuid_keys`: v7 keys as BLOBs, bound with `$id`, read as a
  field, ordered by key, a literal and `parse`. A single-file recipe has
  no migrations, so it uses `sql { … }` blocks; its comment names the
  `table` form for a project with migrations, which
  crates/cli/tests/uuid_data.rs runs.
- Tests: crates/cli/tests/uuid_data.rs (round trips through `insert`,
  `get`, `require`, `update`, `delete` and blocks; order; TEXT read;
  each run-time refusal; each refusal when compiling; `explain sql`),
  crates/cli/tests/postgres.rs (`uuid` columns bound and read, order,
  `text` refused).

## U5 as built

- `bench/uuid/` runs the same work in Fastc, Rust's `uuid` 1.26.1, Go's
  google/uuid v1.6.0 and libuuid: v4, v7, v1, v6, v5, formatting and
  parsing. Each takes 30 pairs of runs at N and 2N operations, and the
  per-operation cost is their difference. A further run measures v7 in 4
  processes at once. Method and numbers: `bench/uuid/README.md`,
  `bench/uuid/results.md` and `docs/performance/2026-12-15-uuid.md`.
- Generation is the fastest of the four: v7 72 ns against Rust's 404, Go's
  245. v5 is level with Rust after this slice's fixes (211 against 179 ns;
  it was 751). Formatting to a new string is level with Go.
- Parsing is 6× slower than Rust's, though 2× faster than libuuid's: an
  extern can take a `str` only as `cstr`, so the table-driven decoder
  can't be in C without a copy. That is a C interop decision (ADR 0042),
  left open.
- Fixed in std/uuid.c and std/uuid.fc:
  - v3 and v5 hash the namespace and name in one C call, without arrays;
  - MD5 and SHA-1 run unrolled stages, with SHA-1's schedule inside the
    rounds (GCC ran the precomputed form at half speed);
  - formatting copies digit pairs from a table;
  - parsing reads its groups without branches that depend on the digits.
- The measurements were taken on a shared machine, with other work
  running. A second full run was stopped for time after Fastc's rows, so
  v5's and formatting's final numbers come from that run alone.

## Rejected alternatives

- **`str` with a check.** The allocation and the case-sensitive `==`
  remain, and nothing in the type says what it holds.
- **A record `Uuid(hi: u64, lo: u64)` written in std alone.** That works
  for the bits, but not for JSON as a string, the database mappings or
  the checked literal, which need the compiler to know the type, as it
  knows `Secret`.
- **v1 with the MAC address.** RFC 9562 allows it, but it identifies the
  machine and gives away when the UUID was made. Random nodes are
  permitted (section 6.10), and every v1 here uses one.
- **v4 as the default for keys.** It is still offered, but the guide
  recommends v7 for database keys, as RFC 9562 does, for index locality.
- **Lenient parsing by default** (braces, URNs, hyphenless). Each is
  available by name. Accepting all of them silently makes two texts for
  one identifier, which breaks comparison of stored text.
