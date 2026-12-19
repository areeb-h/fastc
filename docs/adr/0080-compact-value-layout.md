# ADR 0080: A smaller layout for strings, arrays and optionals

- **Status:** Accepted and implemented: L4, L1, L2 and L3 (see each
  step's "as built" section). L3 spills large arrays, which the proposal
  left open.
- **Date:** 2026-12-14
- **Builds on:** ADR 0010 (strings), ADR 0042 (C interop: no structs
  cross by value), ADR 0049 (array slices), ADR 0050 (string views),
  ADR 0059 (resource efficiency), ADR 0066 section 8 (layout is the
  compiler's choice), ADR 0077 (direct decoding).

## Context

On `bench/json`, a decoded copy of 20,000 orders adds 13.3 MiB of peak
RSS. Rust's serde_json adds 11.0 MiB, and fastc's generated orders take
14.8 MiB against Rust's 9.5 MiB (docs/performance/2026-12-14-std-http-json.md).
The decoder isn't what spends the memory: the values are. Today:

| Value | Layout | Size |
|---|---|---:|
| `str` (`FcStr`) | `rc`, `len`, `ptr`, `cap`, `owner`, then the bytes and a NUL | 40-byte header |
| `[T]` (`FcArr`) | `rc`, `et`, `len`, `cap`, `data`, `room`, `owner`, then any inline elements | 56-byte header |
| `str?`, `[T]?` in a record | `{ uint32_t tag; FcStr *v; }` | 16 bytes |
| `Order` (8 fields) | `id`, `customer`, `email`, `paid`, `note` (16), `tags`, `items`, `total` | 72 bytes |

On top of each block, glibc adds an 8-byte header and rounds up to 16
bytes: a 2-byte string is a 64-byte block, and a 21-byte string an
80-byte one.

`cap` and `owner` matter only for strings with spare room (built by
`push`) and for views (ADR 0050). `room` and `owner` matter only for
arrays that started with inline elements and for slices (ADR 0049).
Most values are neither: a decoded string is exact-size and owns its
bytes, and a decoded array owns its elements.

### Where an order's memory goes

An order holds on average 5.8 strings (`customer` of about 14 bytes,
`email` of about 20, `note` of 24 in one order in three, one 2-byte tag,
and 2.5 SKUs of 9 bytes), a `tags` and an `items` array, and its 72 bytes
in the top-level array. That array has room for 32,768 orders after
doubling.

The figures below are glibc block sizes per order, computed from
`sizeof` and `malloc_usable_size` on this machine. The same model, in
requested bytes, gives 31.4 MB of peak live bytes for the decode run.
`FC_RESOURCE_METRICS` measured 30.94 MB (`bench/json/results.md`), so
the model is within 1.5% of the measurement.

| Per order, glibc blocks | Today | Proposed (L1-L4) | Rust (same model) |
|---|---:|---:|---:|
| strings | 395 | 301 | 187 |
| arrays (headers, elements) | 272 | 171 | 251 |
| the order in the top-level array | 118 | 64 | 236 |
| **total** | **785** | **536** | **673** |

Rust's strings are smaller because their 24-byte header sits inside the
record, and its records are larger for the same reason. The proposed
numbers are estimates from the same model, not measurements.

## Decision (proposed)

Four changes, in four separately measured steps. None changes the
language, value semantics, copy-on-write or the view rules of ADR 0049
and 0050. Each lives in the runtime and in emit_c.

### L1. Strings: a 24-byte header, with the rest only where it's used

```c
typedef struct FcStr {          /* every string */
    FcObj h;                    /* rc; < 0: never freed */
    usize len;
    const char *ptr;
} FcStr;                        /* 24 bytes */

typedef struct FcStrX {         /* a view, or a string with spare room */
    FcStr s;
    usize cap;                  /* 0 for a view */
    struct FcStr *owner;        /* a view's root; NULL otherwise */
} FcStrX;                       /* 40 bytes */
```

- **Which kind a string is follows from where its bytes are:** when
  `ptr == (const char *)(s + 1)`, it is a plain string that owns exactly
  `len` bytes. Otherwise it is an `FcStrX`. No flag bits and no change to
  the 64-bit reference count.
- `len` and `ptr` keep their offsets, so generated code and std's C,
  which read only those two, don't change. The runtime's reads of a
  string's `cap` and `owner` go through `fc_str_cap(s)` and
  `fc_str_owner(s)`.
- String literals are emitted as static `FcStrX` with `cap` 0 and no
  owner, as large as today's static `FcStr`. `fc_str_slice_view`
  returns an `FcStrX` by value, as it now returns an `FcStr`.
- `push` onto a plain string turns it into an `FcStrX` with room, through
  the slot it already takes (the header may move, as a reallocated
  string's does today).
- A block's size follows from its kind: `24 + len + 1` for plain, `40 +
  cap + 1` for a string with room, `40` for a view. The debug tracker
  checks every free's size, so a wrongly classified string fails the
  golden suite's debug runs.

Saves 16 bytes of block per string here: 93 bytes per order.

### L2. Arrays: a 40-byte header

```c
typedef struct FcArr {
    FcObj h;
    uintptr_t et_tagged;        /* const FcType *, low bit: extended */
    usize len, cap;
    void *data;
} FcArr;                        /* 40 bytes */

typedef struct FcArrX {         /* a slice, or inline room since outgrown */
    FcArr a;
    usize room;
    struct FcArr *owner;
} FcArrX;
```

- An array whose elements sit right after the header (`data == a + 1`)
  is plain with `room == cap * size`. One whose elements are in a block
  of their own, and never were inline, is plain with no room. Slices, and
  arrays whose inline room they've outgrown, are `FcArrX`, marked by the
  low bit of the type pointer. That bit is free because `FcType` is
  8-byte aligned, which a static assertion checks.
- `len`, `cap` and `data` keep their offsets. Generated code reads
  `owner` in one place (reuse.rs: `!src->owner`), which becomes
  `!fc_arr_is_slice(src)`. The runtime's reads of `et` go through
  `fc_arr_et(a)`.

Saves 16 bytes per array header: 32 bytes per order.

### L3. Decoded arrays are allocated once, at their final size

`read_array` pushes onto an empty array: a header, then an element block
of 4 that doubles, so 2 or 3 blocks and up to 50% unused room (the
top-level array holds 20,000 orders in room for 32,768). Instead, the
decoder reads elements into a per-thread scratch stack and, at `]`,
allocates the array once with its elements inline. A nested array uses
the stack above its parent's elements. The elements are moved, not
retained. On a failure (`Miss`), the elements read so far are released
and the general path runs as now.

Saves 69 bytes per order in `tags` and `items` and 54 in the top-level
array (with L4), and two allocations per order. It applies only to arrays
the decoder builds. Arrays built by `push` in user code keep amortized
doubling.

### L4. Optionals of a reference type are one pointer

`str?`, `[T]?`, `{K: V}?` and other optionals of reference-counted types
are stored as the pointer, with NULL for none. This is the niche
layout, which Rust uses for `Option<Box<T>>`. `Order` goes from 72 to 64
bytes. No record crosses to C by value (ADR 0042), so nothing outside
the program sees the change. Records with `layout(c)` or
`layout(packed)` (ADR 0069) refuse optional fields, so a declared layout
never contains one. `fastc explain layout` prints offsets only for those
records, so `fastc explain-c` is where the niche form shows.

### L4 as built

Implemented 2026-12-14 in emit_c and the runtime's value walker.

- **Which optionals.** `str?`, `[T]?` and `{K: V}?` (`c::niche` in
  emit_c). Their C type is `struct { T *v; }`, with NULL for none. Every
  other optional keeps `{ uint32_t tag; T v; }`, including optionals of
  handles, whose payload is an integer that can be zero.
- **One place builds and tests them.** The helpers `opt_has`, `opt_none`,
  `opt_some` and `opt_fill` in `c.rs` emit every construction and test:
  `Some`, `none`, `?`, `catch`, `if let`, `match` patterns, `map.get` and
  `remove`, text searches such as `strip_prefix`, `find`, fused
  pipelines and C string results. The remaining `.tag` reads in emit_c
  are on results, error unions, sums and handle optionals, which stay
  tagged.
- **Runtime description.** `FcType` gains `niche`. `fc_sum_tag` reads
  either form, and `fc_fields_of` and `fc_val_eq` use it, so printing,
  equality, release and JSON encoding and decoding walk both forms.
- **Checked in debug builds.** `opt_some` wraps the payload in
  `fc_some_ptr`, which panics in debug builds if a present value would
  hold NULL. That would be a compiler bug: a string, array or map value
  is never NULL. Release builds compile it to the plain value.
- **Tests.** `tests/golden/niche_optionals.fc` covers each niche type in
  records, arrays, maps, tuples and a filtered `find`, with `?`, `catch`,
  `if let`, `match`, equality, copies, and a JSON round trip. Its output
  is byte-identical to the compiler from before L4 (091327d), in release
  and debug builds. The JSON fuzzers ran against that compiler with no
  differences: seeds 71-73, both programs, release and debug.

Measured on the JSON benchmark, same machine, before and after
(`bench/json/results.md`, `FC_RESOURCE_METRICS`, callgrind):

| | before (091327d) | after L4 |
|---|---:|---:|
| generated `Order` | 72 bytes | 64 bytes |
| bytes allocated, decode | 17,327,458 | 17,065,314 |
| peak live bytes, decode run | 30,944,332 | 30,420,044 |
| bytes allocated, encode | 7,384,348 | 7,384,348 |
| instructions, decode | 32,155,201 | 31,766,769 |
| instructions, encode | 7,188,207 | 7,179,540 |
| peak RSS, gen / encode / decode (MiB) | 15.4 / 22.8 / 35.6 | 15.3 / 22.6 / 35.2 |

The decoded array grows to 32,768 slots, and each slot shrinks by 8
bytes: 262,144 bytes, or 13.1 per order, as the model predicted. Peak
live bytes fall by twice that because the generated and decoded arrays
are both alive. Encode allocates nothing that holds an `Order`, so its
bytes are unchanged. Wall time did not resolve a difference either
way: interleaved medians of 9 decode runs were 600-637 ms before and
627-651 ms after, and the host was slower throughout this session
(Rust's encode took 10.5-10.8 ms, against 7.55 ms in the previous
table). L4 is kept because it reduces memory and instructions and
shows no time cost that could be measured here.

### Amendment: every byte of a value is declared (v0.2.1)

Accepted and implemented 2026-12-14, after a trial's server crashed on
its first 422 response in release builds of v0.2.0 and v0.1.0-preview.1.

- **The fault.** A result is `{ uint32_t tag; union { T ok; E err; } u; }`.
  GCC 13's scalar replacement of aggregates (SRA, `-O2` and up) copied
  the union through `ok`'s fields and skipped `ok`'s implicit padding.
  With `Page(items: [int], total: int, next: int?)`, `next`'s 4-byte tag
  is followed by 4 bytes of padding that `Invalid(field: str, …)` uses
  for the top half of its `field` pointer, so the error arrived with half
  a pointer and `std.http.handle` released garbage. C11 6.2.6.1 keeps
  those bytes, since they belong to the member last stored, so the
  generated C was valid. Clang, `-O0`/`-O1` and debug builds were
  unaffected, which is why `fastc test` passed.
- **The rule.** Generated value types have no implicit padding. Each
  struct is emitted twice: `NAME_nat` with the fields laid out naturally,
  and `NAME` with a `char fc_padN[…]` after every field, sized with
  `FC_GAP`/`FC_TAIL` (rt.h) from the twin's `offsetof` and `sizeof`, and
  zero-length where there is no gap. Sums name their variant structs
  (`T_V_vt`) and unions (`T_u`) so each is laid out the same way.
- **What doesn't change.** Offsets, sizes and alignments are the
  target's own: each struct asserts `sizeof` and `_Alignof` equal to its
  twin's, on native targets and wasm32 alike, and `layout(c)` records keep
  their offset assertions. `layout(packed)` records have no gaps and are
  emitted as before. Values are built with designated initializers, which
  zero the padding members, so the bytes are also deterministic.
- **Tests.** `tests/golden/union_padding.fc` (results, error unions,
  records with `bool`s, sums, tuples) runs in release and debug builds.
  `crates/cli/tests/union_padding.rs` builds it in release mode under GCC
  with AddressSanitizer, which crashed with v0.2.0, and compiles it with
  `-Wpadded`, which flagged 76 generated structs from v0.2.0's C and
  flags none now. Since 2026-12-19 every golden program is also built
  that way in CI (`golden_release_asan` in `crates/cli/tests/golden.rs`,
  the security workflow's `release-asan` job; docs/next-batches.md 0.6).
- **Cost.** Binaries are the same size, and `k4_allpairs` and
  `k7_wordcount` compile to identical machine code. `bench/errors.fc`
  (10 million fallible calls, a fifth of them failing) executes 3.0% more
  instructions (1,127,127,714 to 1,160,812,914, callgrind): building a
  result now also zeroes its declared padding. Its wall time didn't
  change beyond noise (interleaved medians of 25 runs: 99.7 ms before,
  93.0 ms after).

### L1 as built

Implemented 2026-12-14 in the runtime (`rt.h`, `str.c`, `fmt.c`,
`rt.c`) and three places in emit_c, as decided above.

- **Layout.** `FcStr` is `{ h, len, ptr }`, 24 bytes. `FcStrX` is
  `{ FcStr s; cap; owner }`, 40 bytes. `fc_str_plain(s)` is
  `s->ptr == (const char *)(s + 1)`; `fc_str_cap` and `fc_str_owner`
  read the extended fields only when it is false. `len` and `ptr` keep
  their offsets, so std's C files (`http.c`, `sqlite.c` and the rest)
  and generated code that read them are unchanged.
- **Every non-plain string lives in FcStrX storage.** Literals are
  `static FcStrX sN`, referred to as `(&sN.s)`. `fc_str_slice_view`
  returns an `FcStrX`, and the one place that emits a stack view
  (`classifier_slice_view`) declares one and passes `(&v.s)`. The native
  export's borrowed input is an `FcStrX` too. `FC_STR_FIXED(n, p, owner)`
  builds one; the runtime tests use it for their literal strings.
- **Kinds.** `fc_str_new`, every string the runtime sizes before
  allocating, and a finished `FcBuf` are plain. A heap view is a 40-byte
  `FcStrX` with `cap` 0. `push` appends in place only to an `FcStrX` with
  room that it alone holds. A plain string's first push grows its block
  from `24 + len + 1` to `40 + cap + 1` and moves its bytes up 16 bytes
  (`memmove`), or copies when the string is shared, a literal or a view.
  No string ever goes back from `FcStrX` to plain.
- **Freeing.** `fc_str_free` computes the block's size from the kind:
  `24 + len + 1`, `40`, or `40 + cap + 1`. The debug tracker checks the
  size of every free and resize, so a string taken for the wrong kind
  fails there. Debug builds also check that a view has no room, and that
  a string with room has its bytes after its header and `cap >= len`.
- **Nothing else changes length in place.** Only `push` writes a
  string's `len` after it is made, which matters because a plain string's
  block size is computed from `len`. The other writes to `len` in the
  runtime and the generated C are on arrays and maps.
- **`explain resources`.** `fc_str_owner` returns a pointer without a
  new reference, so `ops.rs`'s check that every runtime function
  returning a managed pointer is classified skips it by name.
- **Tests.** The runtime's `test_string_kinds` checks the header sizes
  (static assertions), each kind, a plain string's bytes surviving its
  first push, in-place appends, views keeping their root alive, a buffer
  finishing as plain, and exact live bytes after each step under the
  tracker; the runtime suite passes with AddressSanitizer and UBSan.
  `tests/golden/string_kinds.fc` pushes onto every kind (plain, empty,
  long, literal, interpolation, view, view of a view), grows each in a
  loop, compares them and uses them as map keys, matches on a stack view,
  passes each to C's `strlen`, round-trips them through JSON and makes
  them in a `region`. Its output is identical under the compiler from
  before L1 (3313d0d), this one and this one's debug build. The JSON
  fuzzers ran against 3313d0d with no differences: seeds 91 and 92, both
  programs, release and debug, 1,080 cases.

Measured on the JSON benchmark, same machine, before (3313d0d) and
after (`bench/json/results.md`, `FC_RESOURCE_METRICS`, callgrind, and
peak RSS of the benchmark's stages):

| | before | after L1 |
|---|---:|---:|
| bytes allocated, decode | 17,065,314 | 14,528,130 |
| peak live bytes, decode run | 30,420,044 | 26,793,356 |
| bytes allocated, encode | 7,384,348 | 7,033,804 |
| peak live bytes, encode run | 18,656,101 | 16,896,069 |
| instructions, decode | 34,792,017 | 34,737,395 |
| instructions, encode | 7,126,758 | 7,127,458 |
| peak RSS, gen / encode / decode (MiB) | 15.2-15.3 / 22.7-22.8 / 35.3-35.4 | 13.6 / 21.0-21.2 / 31.9-32.1 |

Decode allocates 16 bytes less for each string it makes: 2,537,184
bytes, about 7.9 strings per order. The decode run's peak RSS fell
3.4 MiB, the model's 93 bytes of glibc blocks per order times the two
copies of 20,000 orders alive at once (3.7 MB). Rust's is 28.2 MiB on
the same run. Allocation counts and instructions didn't change beyond
a few thousand. Wall time didn't change beyond noise: in one `run.py`
run each, decode took 28.23 ms before and 26.99 ms after, encode 6.33
and 6.69 ms (Rust's encode 5.05 and 4.72 ms in the same two runs). The
HTTP app's `/orders` and `/db`, built by each compiler and run
alternately three times on one server CPU (oha on two others, 128
connections, 8 s after 2 s), served 119.5k, 127.7k and 131.2k requests
per second before and 139.2k, 133.1k and 127.5k after on `/orders`, and
101.0k, 104.8k and 105.0k before and 109.8k, 108.3k and 100.0k after on
`/db`, with p99 between 1.8 and 2.8 ms throughout: no difference that
these runs resolve.

### L2 as built

Implemented 2026-12-15 in the runtime (`rt.h`, `rt.c`, `fmt.c`) and one
line of emit_c (`reuse.rs`), as decided above, with one change: the
kind is recorded in the type pointer, never inferred from addresses.

- **Layout.** `FcArr` is `{ h, et_tagged, len, cap, data }`, 40 bytes
  (24 on wasm32). `FcArrX` is `{ FcArr a; room; owner }`, 56 bytes.
  `len`, `cap` and `data` keep their offsets, so std's C files and the
  generated code that read them are unchanged.
- **Two tag bits, not an address test.** Bit 0 of `et_tagged`
  (`FC_ARR_EXT`) marks an `FcArrX`; bit 1 (`FC_ARR_INLINE`) marks
  elements that follow the header in its block. The proposal above
  recognised inline elements by `data == a + 1`. That depends on no
  allocator ever placing a separate element block right after a 40-byte
  header, which the heap and today's region allocator (16-byte rounding)
  don't do but nothing guarantees. A recorded bit costs nothing at run
  time. `FcType` is at least 4-byte aligned, which a static assertion
  checks; `fc_arr_et(a)` masks the bits off.
- **Kinds.** An array created with up to 1 KiB of elements is plain with
  them inline, in a block of `40 + cap * size`. Its inline room is at
  least 16 bytes (`cap` is rounded up to whole elements: a one-element
  `[int]` gets room for 2, a byte array for 16); glibc's block is the
  same size. Larger arrays, and empty ones, are plain with a separate
  block (or none) and a 40-byte header.
- **Outgrowing inline room** moves the elements to a block of their own,
  as before. The room they leave, which starts right after the 40-byte
  header, now holds the `FcArrX` fields: the header stays where it is,
  `room` records the inline bytes, and the array becomes extended. This
  is why the room is at least 16 bytes.
- **Slices** of 64 bytes or more are 56-byte `FcArrX`s with `room` 0 and
  `owner` set. `fc_arr_owner(a)` and `fc_arr_is_slice(a)` replace every
  read of `owner`: in `fc_arr_unique` and its slow path, `fc_arr_slice`,
  `fc_arr_reserve`, and the reuse check that emit_c generates
  (`src->h.rc == 1 && !fc_arr_is_slice(src)`).
- **Freeing.** `fc_arr_free` computes the header's block from the kind:
  `40 + cap * size` inline, `56` for a slice, `40 + room` outgrown, `40`
  otherwise, plus the separate element block. Debug builds check that a
  slice has no room and `cap == len`, that an outgrown array has at
  least 16 bytes of room, that no array is both inline and extended, and
  that inline elements sit right after the header. The tracker checks
  every free's size.
- **`explain resources`.** `fc_arr_owner` returns a pointer without a
  new reference, so `ops.rs`'s check skips it by name, as it does
  `fc_str_owner`.
- **Tests.** The runtime's `test_array_kinds` (in
  `runtime/tests/array_kinds.h`) checks the header sizes, each kind,
  the minimum room for `[int]` and byte arrays, elements surviving the
  move out of inline room with the header in place, a large array's
  separate block, slices and slices of slices keeping their root alive,
  copy-on-write of a slice, exact live bytes and block counts under the
  tracker, and arrays growing inside a region. The runtime suite passes
  with AddressSanitizer and UBSan, and once with `FC_DEBUG` added to
  them. `tests/golden/array_kinds.fc` grows arrays of every kind (empty,
  one element, literal, bytes, strings, records, large) past their room,
  slices them, compares and appends across kinds, reuses them in place
  with other holders alive, pops, truncates and takes, round-trips
  nested arrays and arrays in records through JSON, decodes documents
  that fail partway, and builds arrays in a `region`. Its output is
  identical under the compiler from before L2 (0ed2c88), this one and
  this one's debug build. The browser build (`ui_views`) compiles the
  same runtime for wasm32. The JSON fuzzers ran against 0ed2c88 with no
  differences: seeds 91 and 92, both programs, release and debug, 1,080
  cases.

Measured on the JSON benchmark, same machine, before (0ed2c88) and
after (`bench/json/results.md`, `FC_RESOURCE_METRICS`, callgrind, and
peak RSS of the benchmark's stages, three runs each):

| | before | after L2 |
|---|---:|---:|
| bytes allocated, decode | 14,528,130 | 13,541,092 |
| peak live bytes, decode run | 26,793,356 | 25,513,324 |
| bytes allocated, encode | 7,033,804 | 7,033,803 |
| peak live bytes, encode run | 16,896,069 | 16,256,053 |
| allocations, decode | 272,867 | 272,867 |
| instructions, decode | 34,753,384 | 34,072,989 |
| instructions, encode | 7,127,458 | 7,127,458 |
| peak RSS, gen / encode / decode (MiB) | 13.6 / 20.3 / 31.8-31.9 | 13.0 / 19.6 / 30.5-30.6 |

Decode allocates 16 bytes less for each array it makes: 987,038 bytes,
about 3.1 arrays per order. Peak live bytes fell by 16 bytes for each of
the 80,002 arrays alive at the decode run's peak (two copies of 20,000
orders with `tags` and `items` each, and the two top-level arrays), and
by the 40,001 of the encode run's. The model above estimated 32 bytes of
glibc blocks per order; peak RSS fell 1.2-1.3 MiB on the decode run,
about 31 bytes per order for its 40,000 orders. Decode instructions
fell 2%. Wall time didn't change beyond noise, which on this day's
machine was larger than the day before: in four `run.py` runs of each,
alternated, decode took 33.8 to 41.8 ms before and 37.2 to 42.0 ms
after. Encode took 9.5 to 11.5 ms before and 8.5 to 9.4 ms after; those
ranges don't overlap, but encoding runs the same instructions before and
after, so this isn't counted as a gain. The HTTP
app's `/orders` and `/db`, built by each compiler and run alternately
three times as for L1, served 101.5k, 84.7k and 99.4k requests per
second before and 102.2k, 100.1k and 121.8k after on `/orders`, and
70.3k, 77.0k and 58.0k before and 65.7k, 63.9k and 76.0k after on `/db`,
with p99 between 2.4 and 5.2 ms throughout: no difference that these
runs resolve. The JSON output is byte-identical (md5 `4cbb07c7…`).

### L3 as built

Implemented 2026-12-15: a per-thread scratch stack in the runtime
(`rt.c`), three std.json functions the compiler writes
(`scratch_mark`, `scratch_push`, `scratch_take`, not exported), and
`read_array` in `std/json.fc` rewritten to use them. Measuring the
design as proposed showed one change was needed: large arrays spill.

- **The stack.** `scratch_mark()` opens a frame for an array at the top
  of the stack. `scratch_push(x)` moves an element onto it: the emitted
  code retains a borrowed value, as `push` does, and the stack owns it
  from then on. A nested array opens a frame above and is taken before
  its parent pushes again, so each array's elements are contiguous.
  `scratch_take(T, mark)` closes the frame and moves its elements into
  an array of exactly their count (`fc_arr_new`, inline up to 1 KiB per
  L2), without retaining them. On a miss, `read_array` takes the frame
  into a binding it drops, which releases what was read. The stack
  comes from the heap itself, not the program's allocator, so it
  outlives regions and the tracker's scopes; arrays taken from it come
  from the program's allocator as any array does. A panic ends the
  process, so a frame is always closed.
- **Spilling.** As first built, every array stayed on the stack. The
  benchmark's top-level array of 20,000 orders (1.28 MB) then grew the
  stack to 2 MiB and was copied out with both alive, so the decode run
  allocated 0.35 MB more than before L3 and its peak live bytes rose
  0.35 MB, although `tags` and `items` saved memory and 33,332
  allocations. Now an array whose elements pass 64 KiB moves them into
  an ordinary array with room for twice as many, and later pushes go
  there, doubling as before L3. The stack then holds at most about
  64 KiB per open array, and is freed whenever it empties holding more
  than 1 MiB. This answers the open question below.
- **Checks.** Taking a frame that isn't the innermost one, or one whose
  bytes aren't whole elements, panics as a runtime bug. Zero-sized
  elements take one byte each on the stack, so they're counted.
- **Where it applies.** Only to arrays the direct decoder builds
  (`read_array`). The tree path, `push` in user code and every other
  array keep amortized doubling.
- **`explain resources`.** `fc_scratch_take` returns a new array and is
  classified as a constructor in `ops.rs`.
- **Tests.** The runtime's `test_scratch_stack` (in
  `runtime/tests/array_kinds.h`) checks nested frames, exact counts and
  inline storage, strings moving without retains, a dropped take
  releasing them, empty arrays, spilling at exactly 64 KiB with a nested
  array on the stack above a spilled parent, a spilled array of strings
  dropped after a miss, zero-sized elements, and exact live bytes under
  the tracker; it passes with AddressSanitizer and UBSan and with
  `FC_DEBUG`. `tests/golden/decoded_arrays.fc` decodes nested arrays
  with empty ones at every level, arrays of 200,000 ints and strings
  (which spill), the same document twice, arrays in records, optionals
  and maps, documents that fail partway at every depth, a good document
  after the failures, and arrays decoded in a `region`. Its output is
  identical under the compiler from before L3 (322c45f), this one and
  both debug builds, whose trackers report no leak. The JSON fuzzers ran
  against 322c45f with no differences: seeds 91 and 92, both programs,
  release and debug, 1,080 cases.

Measured on the JSON benchmark, same machine, before (322c45f) and
after:

| | before | after L3 |
|---|---:|---:|
| allocations, decode | 272,867 | 239,534 |
| bytes allocated, decode | 13,541,092 | 12,622,945 |
| peak live bytes, decode run | 25,513,324 | 24,713,372 |
| instructions, decode | 34,088,978 | 33,075,213 |
| peak RSS, gen / encode / decode (MiB) | 13.0 / 19.6-19.8 / 30.6-30.7 | 13.0 / 19.6-19.7 / 29.4 |

Encoding is unchanged. Decode instructions fell 3.0%. Wall time didn't
change beyond noise: in five `run.py` runs of each, alternated, decode
took 25.8 to 31.6 ms before and 24.8 to 32.4 ms after. The HTTP app's
`/orders` (which decodes an order with an `items` array on every
request) and `/db`, run alternately three times as for L1, served
126.2k, 114.5k and 138.0k requests per second before and 111.8k,
145.9k and 136.3k after on `/orders`, and 84.8k, 87.9k and 98.0k before
and 95.8k, 82.9k and 107.8k after on `/db`, with p99 between 2.1 and
3.9 ms: no difference that these runs resolve. The JSON output is
byte-identical (md5 `4cbb07c7…`).

### Outcome of L1-L4

On the decode run, from before L4 to after L3: peak RSS 35.6 to 29.4 MiB
(the estimate above was about 28.7; Rust's is 28.2), bytes allocated
17.33 to 12.62 MB, peak live bytes 30.94 to 24.71 MB. (`run.py`
measures peak RSS for its decode run differently, over its repeats, and
reports 30.5 MiB now.) Instructions per decode went from 32.16M before L4 to 33.08M,
but that span includes unrelated changes on main; no step here changed
instructions by more than 3%, and each reduced them or left them as
they were.

### Order and measurement

L4 first (emit_c only), then L1, L2 and L3. Each step is a commit of its
own with, before and after on the same machine:
- `bench/json/run.py --runs 5 --instructions`;
- peak RSS by stage with the `wait4` wrapper (gen, encode, decode);
- `FC_RESOURCE_METRICS` bytes and allocations;
- the HTTP benchmark's `/orders` and `/db` (strings on every request).

A step that doesn't reduce memory, or costs time beyond noise, is
reverted and recorded, as the free list and the inline room were.

Estimated outcome for the decode run:
- generated orders 14.8 to about 12.2 MiB (L1, L2 and L4 apply to them);
- decoded copy 13.3 to about 9.1 MiB;
- peak 35.5 to about 28.7 MiB, against Rust's 27.4 MiB.

The 20 MiB milestone stays out of reach on this benchmark. It keeps the
generated orders and their 5.26 MB text alive during decoding, which,
with the process itself, takes about 19 MiB.

## Safety and verification

- **Totality of the kind tests.** Every `FcStr` either has its bytes
  right after it or is an `FcStrX`. Every `FcArr` without the tag bit
  either has inline elements, or has no room and a separate block.
  Debug builds check these invariants on free and on resize, next to the
  tracker's size check.
- **New golden test** covering every kind: literals, short copies and
  views of 64 bytes or more, views of views, stack views passed on,
  strings grown by `push` from plain, array slices, reuse in place
  (reuse.rs), `repeat`, inline arrays that outgrow their room, decoded
  nested arrays with failures partway, and optionals of each reference
  type in records, maps and arrays. Its output must match the compiler
  from before L1, in release and debug builds.
- **Existing suites:** the full `cargo test`, `make -C runtime test
  check` (with sanitizers), the JSON fuzzers against 1b90af0, the
  integer oracle, and the wasm client build. The wasm build compiles the
  same runtime headers against its own C library.

## Alternatives considered

- **Short strings stored in the value.** A 16-byte `str` holding up to
  15 bytes inline would remove most allocations here: about 170 more
  bytes per order. But `str` would stop being a pointer everywhere:
  - in generated code, std's C, maps' keys, closures' captures and the
    reference counting (inline strings have none);
  - in views and every `FcStr *` in the runtime.

  That is a far larger and riskier change. If L1-L4 leave a gap worth
  closing, it gets an ADR of its own.
- **A 32-bit reference count with flag bits.** It frees a word for
  flags, but every retain would need an overflow check on the hottest
  path, since 2^32 references to one string are possible (`repeat`).
  Rejected in favor of the pointer test in L1.
- **A size-class slab allocator** with no per-block header. It would
  remove glibc's 8-byte header and rounding (about 10-20% here), and it
  is independent of the layout. The free list measured earlier (same
  performance note) cut instructions but not time, and returning memory
  and fragmentation need their own design. Not part of this proposal.
- **A region per decode.** Decoded values usually outlive the call, and
  regions (ADR 0067) are already explicit where a program wants them.
- **Room for 4 elements in every `[]`:** measured, 0.7 MiB, dropped.

## Open questions

- ~~Maps (`FcMap`) weren't measured.~~ Measured in
  `docs/performance/2026-12-15-maps.md` (`bench/maps`): a map of 1 to
  4 entries costs about 343 bytes against Rust's 174 to 270, mostly the
  112-byte header and the 8-entry first block; a map of 1M entries uses
  less memory than Rust's `HashMap`. ADR 0098 shrinks the header to 64
  bytes and the first entry block to 2 entries: 151 bytes for 1 or 2
  entries.
- ~~Whether L3's scratch stack should be capped, with large arrays built
  as today.~~ Answered by measurement: it is, at 64 KiB per array (see
  "L3 as built").
- Whether `fastc explain layout` should also report the heap blocks a
  value owns, so the effect of each step can be seen per type.
