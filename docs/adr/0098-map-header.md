# ADR 0098: Smaller small maps

- **Status:** Accepted 2026-12-15; implemented
- **Date:** 2026-12-15
- **Builds on:** ADR 0003 and ADR 0013 (maps), ADR 0080 (compact value
  layout, whose open question on maps this follows),
  `docs/performance/2026-12-15-maps.md` (the measurements)

## Context

`docs/performance/2026-12-15-maps.md` measured maps against Rust's
`HashMap`. Large maps use less memory than Rust's; small ones use about
twice as much: a map of 1 or 2 entries is 343 bytes against 174. The
largest part of that is the header, `FcMap`, at 112 bytes (a 128-byte
glibc block), which every map has, `{}` included.

The second part is the first entry block, which has room for 8 entries
(192 bytes for `{str: int}`), so a 1-entry map carries 7 empty ones.

Of the header's 112 bytes, 40 were 8-byte counts and sizes (`len`,
`used`, `cap`, `nidx`, `esize`, `voff`, `ksize`, `vsize`) that never
exceed 2^32: a map holds at most 2^32 - 2 entries (`MAP_MAX`), because
its index stores entry positions in 4 bytes.

## Decision

`FcMap` is 64 bytes on 64-bit targets (a static assertion holds it
there), and no larger than before on 32-bit ones:

| Field | Before | After |
|---|---|---|
| `h`, `kt`, `vt`, `entries`, `index` | 5 × 8 | 5 × 8 |
| `len`, `used`, `cap` | 3 × 8 | 3 × 4 |
| `esize`, `voff` | 2 × 8 | 2 × 4 |
| `nidx` (index slots) | 8 | `ibits`, 1: log2 of the slots, 0 for no index |
| `ksize`, `vsize` | 2 × 8 | removed: `fc_type_size` of `kt` and `vt` |
| `kdrop`, `vdrop` | 2 × 1 | 2 × 1 |

- **What lookups read stays in the header.** A probe reads `esize`,
  `voff`, `used` and the index's size; those are fields, and generated
  code still reads `len` and `voff` directly. Only inserting and copying
  a value out (`fc_map_get`, `fc_map_remove`, setting a value) need the
  key's or value's own size, and take it from the type descriptor, a
  switch on its kind.
- **The index's size is a power of two,** so one byte, its log2, holds
  it. It is rebuilt whenever `cap` changes, as before.
- **Counts can't wrap.** `cap` doubles up to `MAP_MAX` and stops there;
  the existing check panics with "a map can hold at most 4294967294
  entries" before it is passed. Index sizes are computed in 64 bits.
  An entry's size is kept in 4 bytes, so `fc_map_new` panics if a key or
  value type is larger than 1 GiB, which no type is in practice.

### The first entry block holds 2

A map's first entry block has room for 2 entries, then 4, then 8, and
doubles from there as before. A copy (`.copy()`, or copy-on-write before
a shared map changes) gets room for its entries, at least 2, where it
got at least 8. A map that grows past 8 entries makes two more
reallocations than before, each copying at most 4 entries.

Nothing else changes: the entry layout, the hash, the tiny-map scan (up
to 4 entries, no index), the index's sizing, iteration order and the C
API. `runtime/tests/map_layout.h` checks every block a map holds, by
size, from 0 to 17 entries.

## Consequences

Measured with `bench/maps/run.py` against ad56a07, the commit before this
change; both programs printed the same checksums. Memory is per map
over 100,000 maps of K entries (`{str: int}`, medians of 5 runs; RSS
includes glibc's block overhead). Instructions are cachegrind's counts
for the whole run, which don't vary between runs the way time does.

| K | RSS before (B) | RSS after (B) | Rust (B) | allocations before / after | instructions |
|---:|---:|---:|---:|---:|---:|
| 0 | 135 | 88 | 48 | 1 / 1 | +2.7% |
| 1 | 343 | 151 | 175 | 2 / 2 | -10.5% |
| 2 | 343 | 151 | 175 | 2 / 2 | -7.0% |
| 4 | 343 | 199 | 271 | 2 / 2 | +6.2% |
| 5 | 423 | 375 | 271 | 3 / 3 | +14.1% |
| 8 | 423 | 375 | 479 | 3 / 3 | +9.0% |
| 9 | 679 | 695 | 479 | 4 / 4 | +13.0% |
| 16 | 679 | 695 | 879 | 4 / 4 | +6.1% |
| 17 | 1,191 | 1,143 | 879 | 5 / 5 | +8.2% |

One map of 1,000,000 entries:

| Map | RSS before / after (MiB) | peak live before / after | instructions |
|---|---:|---:|---:|
| `{int: int}` | 32.9 / 33.0 | 32.0 / 32.0 MiB | +3.4% |
| `{str: int}` | 77.7 / 77.7 | 62.4 / 62.4 MiB | +1.2% |

- **Small maps are smaller.** A map of 1 or 2 entries is 151 bytes, less
  than Rust's 175 (the note's layout estimate was 152); `{}` is 88.
- **Maps of 9 to 16 entries use 16 bytes more RSS** although their peak
  live bytes fall from 634 to 586: the 2- and 4-entry blocks they free
  on the way leave gaps glibc doesn't reuse for the larger blocks that
  follow. From 17 entries on they are smaller again.
- **Growing costs instructions.** Two more reallocations on the way to 8
  entries are most of the +6% to +14% for maps of 4 to 17 entries. Rust's
  `HashMap` grows the same way (room for 3, 7, 14, …).
- **Large maps cost about 10 instructions more per operation,** of about
  300: the index's size is a shift of `ibits` rather than a load, and
  the 4-byte counters. Wall time over 15 alternating runs shows no
  resolved difference (medians 161 → 168 ms for `{int: int}` and
  307 → 282 ms for `{str: int}`, with interquartile ranges of ±40 ms).
  Keeping a full-width index size would need 8 more bytes in every
  header, or a map limit of 2^31 entries.
- **An insert that promotes a scanned map grows its entries first,** so
  the index is built once, for the new room. Done the other way round,
  a map's 5th entry built the index twice, for room 4 and again for
  room 8, and took a third allocation.
- **JSON decoding is unaffected:** `bench/json`'s decoders build no maps,
  and its runtime counters are identical before and after.

## Second step: `{}` is shared, and up to 8 entries are scanned

Accepted 2026-12-15 by the owner, over inline entries. A small map's
header can't grow in place: borrowed references to a map aren't
counted, so a map can't move once made, and room for entries in the
header's block would have to be allocated with every `{}`. Worked out
from glibc's block sizes, inline room for 2 entries gave 136 bytes for 0
to 2 entries but about 49 more than the first step for 3 to 8. These two
changes cost nothing at any size instead:

- **`{}` allocates nothing.** Each map type's `{}` is one immortal
  static (`rc < 0`, like a string literal) holding only its key and
  value descriptors: every operation on an empty map reads nothing
  else. The first change goes through copy-on-write, as a change to any
  shared map does, and gets a map of its own; that isn't counted as a
  clone, since nothing is copied. Map retain and release skip immortal
  maps, as string retain and release do. Maps made by the runtime
  (`fc_map_new`) are unchanged.
- **Up to 8 entries are found by scanning,** where 4 were. A map gets its
  index (16 slots, 64 bytes) at its 9th entry instead of its 5th, so
  maps of 5 to 8 entries no longer carry one. A scan compares keys with
  `key_eq` and hashes nothing; a lookup in an indexed map hashes its key
  with SipHash first.

### Results of the second step

Measured as the first step was, against 79356a1 (the first step on main);
the same checksums everywhere.

| K | RSS before (B) | RSS after (B) | Rust (B) | allocations before / after | instructions |
|---:|---:|---:|---:|---:|---:|
| 0 | 88 | 8 | 48 | 1 / 0 | -89.1% |
| 1 | 151 | 151 | 175 | 2 / 2 | +1.8% |
| 2 | 151 | 151 | 175 | 2 / 2 | +1.3% |
| 4 | 200 | 199 | 271 | 2 / 2 | +0.6% |
| 5 | 375 | 295 | 271 | 3 / 2 | -24.7% |
| 6 | | | | | -19.1% |
| 8 | 375 | 295 | 480 | 3 / 2 | -6.8% |
| 9 | 695 | 632 | 479 | 4 / 3 | +5.7% |
| 16 | 695 | 632 | 879 | 4 / 3 | +1.7% |
| 17 | 1,143 | 1,143 | 879 | 5 / 4 | +3.5% |

One map of 1,000,000 entries: the same memory and the same instructions
to within 0.04% (`{int: int}` 637.6M both; `{str: int}` 2,063.5M before,
2,062.6M after).

- **An empty map is its 8-byte slot.** 100,000 `{}` allocate nothing.
- **Maps of 5 to 8 entries are 80 bytes smaller and take 7% to 25% fewer
  instructions**, with no index to allocate and no keys to hash.
- **Maps of 9 to 16 entries are 63 bytes smaller:** their index is
  allocated once, at the 9th entry, not at the 5th and again at the 9th.
- **Maps of 9 or more entries cost 2% to 6% more instructions:** the 9th
  insert hashes all 8 entries it had only compared until then.
- **Maps of 1 to 4 entries cost under 2% more instructions:** their first
  insert goes through copy-on-write, which checks the count and makes
  the map `{}` used to make.
- Every figure is within a byte of the estimate worked out from glibc's
  block sizes before the change.

Not done: putting a small map's entries in the header's block, as small
arrays are (ADR 0080, L2); see the second step for why.
