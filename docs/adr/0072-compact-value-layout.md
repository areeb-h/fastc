# ADR 0072: A smaller layout for strings, arrays and optionals

- **Status:** Proposed. Nothing here is implemented.
- **Date:** 2026-12-14
- **Builds on:** ADR 0010 (strings), ADR 0042 (C interop: no structs
  cross by value), ADR 0049 (array slices), ADR 0050 (string views),
  ADR 0059 (resource efficiency), ADR 0066 section 8 (layout is the
  compiler's choice), ADR 0069 (direct decoding).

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
bytes. Types with `layout(c)` or `layout(packed)` (ADR 0066 section 8)
keep their declared layout, and no record crosses to C by value
(ADR 0042), so nothing outside the program sees the change.
`fastc explain layout` shows it.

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

- Maps (`FcMap`) weren't measured. Their entries may deserve the same
  review.
- Whether L3's scratch stack should be capped, with large arrays built
  as today. A document's array can't be larger than the text, so the
  stack is bounded by the input's size.
- Whether `fastc explain layout` should also report the heap blocks a
  value owns, so the effect of each step can be seen per type.
