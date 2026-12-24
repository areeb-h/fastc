# `match` arms on literal keys, dispatched

Measured 2026-12-24, before and after the change that lowers runs of
literal `match` arms as one dispatch (`crates/emit_c/src/keyed.rs`) and
checks the reachability of arms of literals, ranges and `|` of them with a
set (`crates/check/src/matching.rs`). "Before" is the compiler built from
`6028b7b`; "after" is this change. Both built with
`cargo build --release -p fastc --no-default-features --locked`.

## What changed

Before, every `match` arm was a test of its own, in order: a string arm
called `fc_str_eq`, an integer arm compared, a range compared twice. A
match with n arms ran in O(n) and, at thousands of arms, the C compiler took
minutes over one function holding the chain. (A match of at most 65 string
literals yielding int literals was already a length `switch`, the
`FASTC_STRING_MATCH` classifier, and still is.)

Now a run of consecutive arms whose patterns are string literals, integer
literals or ranges, or variants of a sum type (and `|` of those) is one
dispatch on the matched value: a `switch` on a variant's tag; a `switch` on
an integer with GNU case ranges up to 256 labels, past that a table indexed
by the value when the keys are dense, else a binary search of interval
starts (`fc_key_bounds_i64`/`_u64`); for strings a `switch` on the length
and `memcmp`, or past 64 strings (or 8 of one length) an open-addressing
hash table built by the compiler (`fc_str_key_find`, FNV-1a from the
length, at most half full, its longest probe known). The arms are then
written once each inside a `switch` on the region the value falls in.
Order is kept: each region lists the arms holding its values up to the
first that can't fail, a failed guard (or a failed test of a variant's
fields) goes on to the region's next arm, and guards run only for arms
whose key matched, in arm order. Arms of other kinds (`_`, a binding, an
option or error pattern) are tested where they are and split runs. A region
whose first arm only yields a literal (an int, a bool or a string) takes it
from a static table instead of a case: a `switch` of thousands of cases
each giving a constant is slow in Clang (SimplifyCFG, about 84 s for 16,000).
Runs below 4 keys keep the per-arm tests.

Semantics are unchanged; `tests/golden/match_string_dispatch.fc`,
`match_int_dispatch.fc`, `match_variant_dispatch.fc` and
`suspend_match_dispatch.fc` print the same under both compilers, in release
and in `--debug` (ASan and UBSan) under GCC and Clang with
`FASTC_STRICT=1`, and under the forced resumable lowering
(`crates/cli/tests/resumable.rs`). 560 generated programs (string and
integer matches with guards, `|`, bindings and ranges; sum types with field
tests) gave the same output before and after.

## Method

`fastc build` of a generated program (fresh cache, so the runtime objects
are compiled too: about 0.6 to 0.9 s of each build), then the binary calling
the function on every key and one missing key in a loop; time per call is
the loop's wall time over the calls (about 2 million, fewer for slow old
builds). Four shapes, n arms each plus `_`:

- strconst: `"k{i}" => i`
- strbody: `"k{i}" => s.count() * (i + 1)`
- intconst: `{3i} => i`
- intbody: `{3i}..{3i + 2} => v * (i + 1)`

GCC 13.3.0 and Clang 18.1.3, `-O3` (the release profile), on a 4-vCPU KVM
guest (Intel Xeon @ 2.10 GHz), one build at a time.

## Results

Build seconds and nanoseconds per call, before → after.

| shape | n | GCC build | GCC call | Clang build | Clang call |
|---|---|---|---|---|---|
| strconst | 10 | 0.69 → 0.92 | 2.8 → 3.1 | 0.73 → 0.82 | 2.2 → 2.2 |
| strconst | 100 | 0.94 → 0.98 | 161 → 6.6 | 0.60 → 0.68 | 140 → 7.8 |
| strconst | 1,000 | 1.18 → 0.74 | 1,509 → 12.7 | 1.23 → 0.62 | 1,576 → 7.5 |
| strconst | 16,000 | 32.8 → 1.12 | 30,833 → 17.1 | 57.8 → 1.19 | 27,341 → 14.6 |
| strbody | 10 | 1.00 → 0.85 | 30.2 → 7.9 | 0.79 → 0.73 | 23.8 → 8.5 |
| strbody | 100 | 1.11 → 1.05 | 205 → 11.3 | 0.89 → 0.78 | 186 → 17.1 |
| strbody | 1,000 | 3.70 → 2.36 | 1,979 → 27.9 | 1.65 → 1.15 | 1,888 → 28.4 |
| strbody | 16,000 | 85.7 → 50.4 | 33,552 → 54.5 | 39.0 → 49.5 | 81,438 → 61.0 |
| intconst | 10 | 0.94 → 0.90 | 2.2 → 2.0 | 0.63 → 0.62 | 2.8 → 2.9 |
| intconst | 100 | 0.91 → 0.72 | 2.7 → 2.0 | 0.62 → 0.68 | 3.1 → 3.1 |
| intconst | 1,000 | 0.86 → 0.92 | 13.0 → 2.0 | 1.34 → 0.60 | 23.3 → 2.6 |
| intconst | 16,000 | 1.72 → 0.86 | 185 → 2.2 | 228.9 → 0.80 | 309 → 1.9 |
| intbody | 10 | 1.74 → 0.84 | 6.0 → 3.1 | 1.02 → 0.62 | 7.3 → 2.0 |
| intbody | 100 | 1.71 → 0.80 | 3.2 → 3.0 | 1.29 → 0.60 | 21.9 → 2.4 |
| intbody | 1,000 | 2.75 → 1.01 | 22.5 → 8.9 | 2.06 → 0.86 | 340 → 8.9 |
| intbody | 16,000 | 63.4 → 14.5 | 203 → 17.8 | 409.3 → 8.4 | 21,629 → 17.7 |

strconst at n = 10 is the `FASTC_STRING_MATCH` classifier in both.

16,000 arms with a body each are still tens of seconds to compile: the
bodies are distinct code, a few blocks each, in one C function, and both
compilers have passes that grow faster than linearly with that (GCC's
points-to analysis, Clang's block placement around the `switch`, 22 s of
its 47). Before, Clang placed the blocks of the chain quickly but ran the
chain in O(n); a chain, a tree of comparisons and a two-level `switch` were
each measured slower overall than the one `switch`.

The checker took 97 s (release build) to check 16,000 string arms written
`"a" | "b"`, and 8.6 s for 16,000 arms of integers and ranges, because only
a single literal kept the set's shortcut; both now take under 0.1 s.
`crates/cli/tests/match_dispatch.rs` builds and runs 16,000 string arms,
16,000 integer and range arms and 4,000 string arms with guards and bodies
under GCC and Clang within a limit.
