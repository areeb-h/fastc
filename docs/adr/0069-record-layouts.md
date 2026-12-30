# ADR 0069: Record layouts and byte order (ADR 0066's S3)

- **Status:** Accepted 2026-12-14 as proposed. Implemented 2026-12-14
  (experimental); see "As implemented". The read benchmark's bound
  is missed, at 4.0 times C's cycles.
- **Date:** 2026-12-14
- **Builds on:** ADR 0066 section 8 (layout, slice S3), ADR 0006 (sized
  integers), ADR 0042 (C interop), ADR 0049 (array slices), ADR 0059
  (RI0's counts), ADR 0062 (trailing type clauses such as `sealed` and
  `without(…)`), ADR 0065 (levels and compatibility) and ADR 0067's O6
  (`std.memory`, a type passed by name).

## Context

ADR 0066 section 8 accepted the direction: layout stays the compiler's
choice unless a type asks for `layout(c)`, `layout(packed)` or
`align(64)`; byte order is explicit, as reads on `[byte]`; and
`fastc explain layout` prints offsets. Its details and syntax are
settled in their own revision, with measurements, before code. This is
that revision.

### What exists

- **Records are C structs in declaration order, with C's padding.** For
  `type Header(magic: u32, version: byte, flags: u16, size: u64, kind: byte)`
  the compiler emits
  `struct Header_t { uint32_t magic_; uint8_t version_; uint16_t flags_; uint64_t size_; uint8_t kind_; };`,
  24 bytes. Nothing promises this: ADR 0066 calls the layout the
  compiler's choice. Equality compares field by field, and JSON writes
  fields in declaration order, so neither depends on the layout.
- **No way to see a record as bytes.** Safe code can't read a record
  from bytes or write one to them, and ADR 0042 passes no records to C
  ("no structs by value"). A layout annotation today would therefore
  change nothing anyone can observe.
- **No multi-byte reads on `[byte]`.** `fastc docs '[byte]'` lists
  `count`, `push`, `append`, `copy`, `to_str` and the array methods.
  std's own binary formats (SHA-256, BLAKE2b, Argon2id) read and write
  words in `std/crypto.c`, with `memcpy`-based `fastc_load64` and shifts.
- **Storage alignment.** An array's inline elements start at
  `FC_ARR_INLINE_AT`, the header's size rounded up to 8 bytes.
  Growing an array goes through `realloc`, so its elements are 16-byte
  aligned. Blocks and regions use the same allocator. `FcType` records
  a size but no alignment.
- **Little-endian everywhere.** fastc builds for x86-64 Linux. Its
  planned targets (a second target, which every Preview entry waits
  for, and Android and iOS) are AArch64, also little-endian. The
  runtime already relies on this: `runtime/src/map.c` hashes with
  `memcpy`.

### Measurements (2026-12-14, informal, WSL2, GCC 13.3 `-O2`, at `d767733`)

- **Reading little-endian words by hand.** One hundred passes over
  1,000,000 `u32` words in a 4 MB `[byte]`. Setup is measured separately
  and subtracted.
  - In fastc, each word is
    `data[at].to(int) | data[at + 1].to(int) << 8 | …`. That compiles to
    four bounds checks, three overflow-checked additions, three checked
    shifts and four conversions.
  - In C, `memcpy` into a `uint32_t`, with one bounds check.

  | 100,000,000 reads | Instructions | Cycles | Instructions per read |
  |---|---:|---:|---:|
  | fastc, by hand | 2.80 G | 402 M | 28 |
  | C, `memcpy` and one check | 225 M | 50 M | 2.25 |

  The hand-written read costs 12.4 times the instructions and 8.0 times
  the cycles.
- **Packing.** `Header` is 24 bytes with C's padding and 16 packed. The
  loop sums `size + flags` over an array of records, 100 times, in C:

  | Records | Padded cycles | Packed cycles | Packed against padded |
  |---:|---:|---:|---:|
  | 1,000,000 (24 MB against 16 MB, out of cache) | 185.6 M | 164.6 M | −11.3% |
  | 10,000 (in cache) | 1.82 M | 1.85 M | +1.5% |

  Instructions are the same within 0.2%: unaligned loads on x86-64
  cost no extra instructions. AArch64 has not been measured; since
  2026-12-18 the layout and byte-order tests run there in CI
  (`.github/workflows/aarch64.yml`).

## Decision

### 1. Two layouts, chosen on the type

A record type may end with `layout(c)` or `layout(packed)`, after its
fields, where `sealed`, `opaque` and `without(…)` go (ADR 0062):

```
type WavHeader(
    riff: u32, size: u32, wave: u32, fmt: u32, fmt_size: u32,
    format: u16, channels: u16, rate: u32, byte_rate: u32,
    block_align: u16, bits: u16, data: u32, data_size: u32
) layout(packed)
```

- **`layout(c)`:** declaration order with C's alignment and padding, as
  records are emitted today. It adds only static assertions to the
  generated C now; it promises the layout will never change, whatever
  later optimizations do to records without it.
- **`layout(packed)`:** declaration order with no padding. `WavHeader`
  is 44 bytes. It is emitted as `__attribute__((packed))`. Fields are
  read and written by value, so the generated C never takes a field's
  address. Every golden test is compiled with
  `-Werror=address-of-packed-member`, under GCC and Clang, to check
  that.
- **Fields of a layout type:** `int`, `i8` to `i64`, `byte`, `u16` to
  `u64`, `float`, `bool` (one byte), and other layout records of
  either kind. Strings, arrays, maps, optionals, sum types, handles,
  blocks and function values are refused, naming the field: their bytes
  are pointers or tags, with no meaning in a file. A record without a
  layout can't be a field of one that has a layout.
- **Only records.** `layout` on a sum type or a generic type is an
  error. Overlapping fields stay sum types, as ADR 0066 section 8
  decided.
- **A record without `layout`** keeps the compiler's choice. S3 doesn't
  change it: it stays declaration order with C's padding. Reordering
  fields to remove padding (`Header` would drop from 24 bytes to 16) is
  a later optimization. It needs its own measurement, and it is free to
  happen because no program can depend on that layout.
- **The layout is part of the type's contract** (ADR 0065). Adding,
  removing or changing a `layout(…)` clause, or the fields of a type
  that has one, is a compatibility change. `fastc docs` shows the
  clause.
- **Checked twice.** The checker computes every offset and the size
  itself. The generated C carries a `_Static_assert` for each one, so
  the checker and the C compiler can't silently disagree.

### 2. Byte order on `[byte]`, for values and records

Six methods read and write values in a chosen byte order, with the type
passed by name, as `memory.alloc(byte, 4096)` does:

```
length = data.read_be(u32, 8)
header = data.read_le(WavHeader, 0)
data.write_le(0, count.to(u16))
mut out: [byte] = []
out.push_le(header)
out.push_be(crc)
```

- `read_le` and `read_be` take `(T, at)`. `write_le` and `write_be`
  take `(at, value)` and overwrite in place, never growing the array.
  `push_le` and `push_be` take `(value)` and append. Writing and pushing
  need a `mut` binding, or a place in one, as `push` does: a function
  can't change its caller's array (amended 2026-12-22, below).
- **Values:** `T` is one of `i16`, `u16`, `i32`, `u32`, `i64`, `u64`,
  `int` (eight bytes) and `float` (eight bytes, IEEE 754). A single byte
  is already `data[i]`.
- **Records:** `T` may be a layout type, in the `_le` methods only. A
  record's bytes are its fields in its layout, each little-endian, with
  padding written as zeros, so a value's bytes never depend on stack
  contents. Reading ignores padding. Each `bool` reads as true when its
  byte isn't 0, so no invalid value can be made. A big-endian format
  reads its fields one at a time with `read_be`. Reading a record
  without a layout is refused, with the help "add `layout(c)` or
  `layout(packed)` to the type".
- **Why little-endian:** every target is little-endian, so these
  reads and writes are a `memcpy` and one bounds check. A big-endian
  target would have to swap bytes, or refuse to build; that is decided
  when one is added.
- **Out of range** panics, as indexing does, with one bounds check per
  value or record, not one per byte. The message names the first byte
  out of range: `index 40 out of bounds (count 44)`.
- **Where:** the methods work on any `[byte]`, including a slice (ADR
  0049). They also work on `Block[byte]` (O6), except `push_le` and
  `push_be`, because a block has a fixed size.
- `memory.size(T) -> int` in `std.memory` is a layout type's size in
  bytes, a constant, for stepping through records:
  `at += memory.size(WavHeader)`.

### 3. `fastc explain layout`

`fastc explain layout FILE [TYPE] [--json]` prints each record's
fields, with offset, size and padding, and the total size and
alignment:

```
WavHeader  layout(packed)  size 44  align 1
  riff         u32  offset 0   size 4
  …
Header  compiler's choice (not a contract)  size 24  align 8
  magic    u32   offset 0   size 4
  version  byte  offset 4   size 1
  padding        offset 5   size 1
  …
```

Records without a layout are listed with "compiler's choice (not a
contract)". A golden suffix, `.layout`, fixes the output exactly.

### 4. What S3 leaves out

- **`align(N)`.** Its purpose is cache-line separation between threads.
  Safe fastc has no threads sharing memory yet (the concurrency
  contract's C11 is pending), so no benefit can be measured. Honouring
  it would also need an alignment in `FcType`, and aligned allocation
  for arrays, maps, blocks and regions, whose storage is 8- or 16-byte
  aligned today. It waits for a measured case: C11, or an SIMD kernel in
  ADR 0064.
- **Layout records across `extern`.** Passing a `layout(c)` record to C
  by pointer (`const T`, `out T`) changes ADR 0042's boundary and its
  header checks. It is the next revision (S3b), on top of this one.
- **Fixed-size arrays inside records** (`name: [byte; 16]`). There is no
  such type yet. A four-byte tag is a `u32`, as in `WavHeader`.
- **Bit fields** and **reordering records without a layout.**

### 5. Surfaces, as the language change contract requires

- **Parser and formatter:** `layout` joins `sealed`, `opaque`,
  `literal` and `without` as a clause word, written once.
- **The checker:** field and type rules, with errors naming the field.
- **The emitter:** packed structs, static assertions, the six methods
  and `memory.size`.
- **The runtime:** the bounds check with its message.
- **Capabilities and stability:** `record_layouts` and `byte_order`,
  experimental, with `memory.size` in std module `memory`. Promotion
  needs a second target, AArch64, measured and checked.
- **Docs and tooling:**
  - `fastc docs '[byte]'` and `fastc docs Block`, listing the six
    methods, and `fastc docs std.memory`, listing `size`;
  - the quickstart and the embedded agent guide, with a recipe that
    includes a refused field;
  - the language spec and the feature matrix;
  - the editor grammar's clause words, and ADR 0066's status.
- **An example:** `examples/systems/wav_header.fc` builds a WAV header
  with `push_le`, reads it back with `read_le`, and reads a big-endian
  PNG chunk length with `read_be`.
- **Goldens:**
  - `layouts`: sizes, offsets, a round trip of each kind, the `bool`
    rule and every byte order;
  - `layout_bounds`: the panic message, with exit code 101;
  - `err_layout`: a string field, a record without a layout as a field,
    `layout` on a sum type, written twice, `read_le` of a record without
    a layout, `read_be` of a record, and `push_le` on a block;
  - a `.layout` golden.

## Exit checks

- **The read benchmark above,** rewritten with `data.read_le(u32, at)`:
  at most 2 times C's cycles. Today the hand-written read is 8.0 times.
  If it misses, the result is reported, not the bound changed.
- **RI0 counts:** reads and writes in place allocate nothing; `push_le`
  and `push_be` grow the array as `push` does.
- **Every golden** compiles with `-Werror=address-of-packed-member`
  under GCC and Clang, and the static assertions hold.
- **Byte identity:** programs that use no `layout` produce the same C
  as before, outside the embedded std source.
- **The gate passes.**

## As implemented

Implemented 2026-12-14, experimental, as decided, except as follows.

- **The read benchmark misses its bound.** It runs 100 million reads
  of a `u32` from a `[byte]` as `data.read_le(u32, at).to(int)`, summed,
  in a release build, with setup subtracted. fastc takes 200.6 million
  cycles and 1.300 billion instructions. The C as written takes 50.3
  million cycles and 225 million instructions. That is 4.0 times, not 2:
  the bound is missed and stays as it is. The hand-written read it
  replaces was 8.0 times. The read itself is not the gap. The C uses
  `memcpy` and one check, and GCC vectorizes its unchecked sum. C
  without vectorization takes about 121 million cycles. C summing with
  `__builtin_add_overflow`, as fastc's `+` must, takes about 201 million
  cycles, the same as fastc. What remains is the overflow check
  stopping vectorization, which is ADR 0064's subject. A conversion from
  `u32` to `int` that could be a plain widening is also still checked.
- **The panic names the first byte out of range,** so the example
  above can't happen: reading 4 bytes at 40 of 44 is in range. Reading
  a `u32` at 4 of 6 panics with `index 6 out of bounds (count 6)`. A
  negative `at` is named as itself.
- **Writing needed a plain `mut` binding,** not a field or an element
  (`r.data.write_le(…)` was refused). Since 2026-12-22 a place in one
  is written too (below). A `[byte]` written while another binding
  holds it is copied first, as any change is.
- **No extra C flag.** Strict builds (`FASTC_STRICT=1`) already compile
  with `-Wall -Wextra -Werror`, and GCC and Clang warn about taking a
  packed field's address by default, so that is already an error.
  `record_layouts.rs` builds the `layouts` golden strictly under both
  compilers, in both profiles.
- **`fastc explain layout`** lists records without a layout under
  "compiler's choice (not a contract)", with C's offsets when every
  field has a fixed size, and names and types only otherwise (`null`
  in JSON). `explain layout FILE Type` with a name the file doesn't
  declare is an error. `fastc docs Block` now describes a
  `Block[byte]`, so its byte-order methods are listed.
- **The checks:**
  - `layouts`, `layout_bounds` and `err_layout` are goldens, and
    `layouts.layout` holds `explain layout`'s output exactly.
  - `resources.rs` checks RI0's counts: writing and reading a
    million bytes in place takes the same 3 allocations as at 8,000,
    with no clone.
  - Byte identity was checked against `6e4b579` (634 builds, both
    profiles). The only C that changed was in the 4 programs importing
    `std.memory`, and the only change was the unused stub for its new
    `size` function.

### Amendment 2026-12-22: writing through a place

`r.data.write_le(…)`, `rows[i].push_be(…)` and `m[k].write_le(…)` were
refused with "`[byte]` has no method `push_le`" and the help "did you
mean `.push_be()`?": the methods were looked for only on a name, and
the refusal named a method that exists. They now take any place of a
`mut` binding, as `push` and `.append()` do, and check and order it as
those do: the place's indices, then the position, then the value
(`check/src/byte_order.rs`, `byte_write`; `emit_c/src/byte_order.rs`).
A unique binding no longer skips the copy of an array reached through
a field or an element, which another value may share; only a bare
binding's own array does. The `layouts` golden writes through a field
and through elements, and checks that the shared array, and a copy of
the record, are unchanged. Found while porting the checks to Fastc
(ADR 0097 section 28).

## Rejected alternatives

- **One method per type and order** (`read_u32_le`, `write_u64_be` and
  so on): 42 names for what three pairs and a type argument say. The
  type-by-name form is already `memory.alloc`'s.
- **`memory.read(T, data, at)` and `memory.write(data, at, value)`:**
  a function can't change its caller's array (only `extern` buffers are
  `mut [byte]`), so writing has to be a method on a `mut` binding.
  Reading and writing records with the same methods as values keeps
  them in one place.
- **Byte order as a property of the record** (`layout(packed, be)`):
  ADR 0066 decided against it. Formats mix orders, and a field read
  with `read_be` says so at the read.
- **Host byte order for records:** the same bytes would mean different
  values on different targets. Every target is little-endian, so this
  costs nothing now and stays correct later.
- **Making today's layout the default contract:** it would forbid
  removing padding from records that never touch bytes. Asking for
  `layout(c)` costs one clause where the layout matters.
- **Reading a record by reinterpreting the bytes in place:** that is a
  pointer into the array, which ADR 0049's sharing rules and alignment
  don't allow. A copy of up to a few dozen bytes is what `memcpy`
  does anyway.
