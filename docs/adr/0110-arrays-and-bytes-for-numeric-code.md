# ADR 0110: Arrays and bytes for memory-tight numeric code

- **Status:** Accepted 2026-12-16. Slice A1 (in-place sort) is
  implemented, Preview since 2026-12-18 (`array_sort`, ADR 0070 batch 3;
  exit checks at the end). Slices A2 to A4 are decided below and not
  yet implemented; each will amend this ADR with its measurements when it
  lands.
- **Date:** 2026-12-16
- **Builds on:** ADR 0049 (slices), ADR 0067 (copy-on-write arrays and
  their optimizations), ADR 0073 (`mut` parameters), ADR 0074 (std.fs),
  ADR 0075 (`truncate`, the model for a method that changes its array)
- **Motivating program:** FastBio's k-mer counter

## Context

FastBio counts k-mers. It packs each k-mer's 2-bit codes into a `[u32]`,
groups them into buckets by prefix, fills each bucket in two passes
(count, then place), then sorts each bucket and counts runs. On v0.2.8
(main 5f84f2c) it ran into four gaps:

1. **No in-place sort.** The array methods are `all`, `any`, `append`,
   `contains`, `copy`, `count`, `enumerate`, `filter`, `find`, `first`,
   `last`, `map`, `pop`, `push`, `reduce`, `repeat`, `sort_by`, `take`
   and `truncate`. `sort_by` returns a new array. It builds a stable
   merge sort of positions, which allocates two `usize` index arrays as
   well as the result. Nothing sorts in place, and nothing sorts part of
   an array, so FastBio wrote its own quicksort.
2. **`s.byte_at(i)` checks every call.** `fc_str_byte_at`
   (runtime/include/fastc/rt.h) checks bounds each time. NB-D's
   range-loop bounds elimination covers array indexing, not
   `byte_at`, so FastBio switched to a `borrow [byte]` for speed.
3. **`s.bytes()` always copies** (`fc_str_bytes`, runtime/src/str.c),
   even at the string's last use.
4. **std.fs reads only whole files**, so a FASTA file is held whole,
   then copied. FastBio pays about 20 MB for those copies.

## Decision

### A1: `xs.sort()` and `xs.sort(a..b)` (implemented)

On a `mut` array place `xs: [T]` whose elements `<` orders (ints, the
exact-width integers, floats, strs, tuples of them, and std's ordered
records such as `Uuid`):

- `xs.sort()` sorts every element in place, ascending by `<`.
- `xs.sort(a..b)` sorts the elements at `a` up to `b - 1` in place and
  leaves the rest where they are. `a..b` is the range syntax of `for`
  and of slices (`xs[a..b]`). The range is checked once, before anything
  moves. Outside `0 <= a <= b <= xs.count()` it panics:
  `sort(1..4) out of bounds (count 3)`.

The place can be a variable, a field or an element (`c.counts.sort()`,
`grid[1].sort()`), as for `push` and `truncate`. Both forms give
nothing.

**Not stable.** Equal elements may change order. For these element
types, elements that compare equal are equal values, so the order of
ties can't be observed, with one exception: `-0.0` and `0.0`, which `<`
treats as equal. `sort_by` stays the stable sort, and returns a copy.

**Floats.** NaN has no place in `<` order. Sorting floats compares them
with the same NaN-checked `<` as everywhere else, so a NaN panics
(`ordering comparison with NaN`), as it does in `sort_by` and `min`. A
NaN in a one-element range is never compared and doesn't panic.

**Values stay values.** Arrays are copy-on-write (ADR 0067). Before
sorting, the array is made unshared, so a copy made before the sort
keeps its order (`before = a; a.sort()` leaves `before` alone). When
the array isn't shared, nothing is copied.

**Spelling.** The request suggested `xs.sort(from: a, to: b)`. Builtin
methods take their arguments by position (`names are for functions
declared with fn`), and Fastc already writes "the elements at a up to
b" as `a..b`. So the range form is `xs.sort(a..b)`. `a..=b` is refused,
with a help line giving the `a..b` form, so the form reads one way.

**Who wins the name.** As with `first`, `last` and `flatten` (ADR
0108), a function named `sort` that takes the receiver is called
instead. Programs that already define `sort` keep their meaning.

**Refused at compile time** (tests/golden/err_array_sort.fc):

| Program | Error |
|---|---|
| `xs = [3, 1]` then `xs.sort()` | `` `xs` is immutable, so `.sort()` can't change it `` |
| `[3, 1].sort()` | `` `.sort()` changes its array, so it needs a variable ``, with `sort_by` named for a copy |
| `mut ps = [Point(…)]`, `ps.sort()` | `` `.sort()` orders elements with `<`, and Point can't be compared that way `` |
| `xs.sort(0..=1)` | `` `.sort()` takes a range that leaves out its end `` |
| `xs.sort(1)`, `xs.sort(0, 2)` | `` `.sort()` takes nothing, or the range of elements to sort `` |
| `xs.sort(from: 0)` | `` `.sort()` takes its arguments by position `` |
| `xs.sort(0.."2")` | `expected int, found str (the end of the range to sort)` |
| `print(xs.sort())` | `this returns nothing, so there is nothing to show` |

#### How it is built

- **HIR:** `HExprKind::Sort(Place, Option<Box<[HExpr; 2]>>)`, beside
  `Truncate`. Every analysis that handles a mutating place method treats
  it as a write to the place:
  - ownership, linearity, regions, effects;
  - bounds elimination: the array may be replaced when it is made
    unshared, so loops over it keep their checks;
  - integer storage narrowing: refused, so the element type the sort
    was made for is the one stored;
  - unread fields: the elements are compared whole.
- **Runtime:** `fc_arr_sort_span` checks the range, returns early when
  fewer than two elements are in range, makes the array unshared, and
  gives where the range starts. `FC_SORT_DEFINE(name, T, LESS)` in
  rt.h is an introsort:
  - quicksort with a median-of-three pivot and Hoare partitioning;
  - recursion only into the smaller side, so at most log2(n) deep;
  - heapsort once 2·log2(n) levels are used, so O(n log n) in every
    case;
  - insertion sort for 16 elements or fewer.

  Elements are moved by value, never retained, released or copied, so
  an array of strings owns the same strings after sorting.
- **Emitter:** one sort function for each element type, made once per
  program from that macro, with that type's `<` inlined:
  - integers: a plain `<`;
  - floats: `fc_flt`, the NaN-checked `<`;
  - strs: `fc_str_cmp`;
  - tuples and ordered records: their generated `_cmp`.

  These are the typed fast paths: no comparison goes through a function
  pointer.
- **Self-hosted checker:** `array_sort` and `XSort` in
  compiler/check/bodies.fc, and `sort` in `methods_of`. The
  self-host-bodies script gives identical bodies and diagnostics, with
  tests/self-host/bodies/sorting.fc as a case.

#### Measurements

The program is bench/kmer_sort: FastBio's shape on a generated sequence
of 8,000,000 bases, k = 15, 256 buckets by the first four bases, about
7.2 million distinct k-mers in 8.0 million. Each variant differs only in
how it sorts. Run with `bash bench/kmer_sort/run.sh`; best of 5, with
peak RSS from `wait4`. Setup:

- Intel Xeon @ 2.10GHz, 4 cores;
- gcc 13.3 at `-O3` (the default `fastc build`);
- built at this branch, nothing else running.

| Variant | Whole run | Sorting (run − `nosort`) | Peak RSS |
|---|---|---|---|
| `nosort`: no sort, the rest of the program | 0.093 s | — | 41.7 MB |
| `own`: hand-written Fastc quicksort per bucket (before) | 0.644 s | 0.551 s | 41.6 MB |
| `sortby`: `sort_by` on each bucket's slice, written back (before) | 1.078 s | 0.985 s | 42.3 MB |
| `inplace`: `codes.sort(lo..hi)` per bucket (after) | 0.510 s | 0.417 s | 41.7 MB |
| `whole_sortby`: `codes = codes.sort_by(c => c)` (before) | 1.404 s | 1.311 s | 229.7 MB |
| `whole_inplace`: `codes.sort()` (after) | 0.574 s | 0.481 s | 41.7 MB |

What this shows, and no more:

- Per bucket, `sort(lo..hi)` takes 24% less sorting time than the
  hand-written quicksort and 58% less than `sort_by` with a write-back.
- On the whole array it takes 63% less time than `sort_by`.
- Its peak memory is the program's own. `sort_by`'s copy and its two
  index arrays take the whole-array run from 41.7 MB to 229.7 MB.
- Per bucket, `sort_by` adds little memory, because each copy is only
  one bucket.

The figures are wall time on a shared machine. Runs of the same binary
varied by up to 20%, so differences under that size aren't claimed.

### A2: `byte_at` in range loops, and `bytes()` at a string's last use (decided, not implemented)

- `s.byte_at(i)` inside `for i in a..b`, where the loop proves
  `0 <= i < s.byte_count()` and nothing in the body can change `s`,
  loses its bounds check, by the rule NB-D applies to arrays. Outside
  such a loop, or where the proof fails, it is checked as today.
- `s.bytes()` where `s` is a local at its last use, and its buffer has
  one owner, gives a `[byte]` that takes over the string's buffer, as
  ADR 0067's O3 and O4 do for arrays, instead of copying it. Anywhere
  else it copies, as today.

Both are optimizations that must not change what a program prints. The
slice adds tests where the rule applies and where it must not, and
measures FastBio's `byte_at` loop before and after.

### A3: bounded-memory file reading in std.fs (decided, not implemented)

`for line in fs.lines(path)`, or a chunk reader, reads a file in pieces
of bounded size, so a FASTA file needn't be held whole. The slice:

- amends ADR 0074 (std.fs);
- follows docs/security-guidelines.md section 8 for std's C: checked
  sizes, bounded reads, every allocation checked, no file contents in
  messages;
- needs the security review that changes to std/*.c need before they
  merge.

The exact form (lines, chunks or both, and the line-length limit) is
decided in that amendment. [ADR 0109](0109-resource-aware-computing.md) (proposed)
proposes one: `fs.lines(path, max_line)` and `fs.chunks(path, size)`,
taken only by a `for` loop like `db.rows`, with a typed failure at the
line-length limit and no buffer growth.

### A4: appending part of a `[byte]` without a temporary (optional)

`out.append(xs[a..b])` makes a slice view and then copies it. Whether a
form that copies straight from `xs` is worth adding depends on
measurements taken after A2 and A3. If those don't show the temporary
costing anything, A4 is dropped, and this ADR will say so.

## Consequences

- FastBio-style code sorts its buckets with one call and no extra
  memory. `sort_by` remains for a stable sort, or for sorting by a key.
- A program that defined its own `sort` taking an array keeps calling it.
- `xs.sort()` was experimental (`array_sort` in capabilities; Preview
  since ADR 0070 batch 3), listed in
  docs/stability.md and the feature matrix.
- Tests:
  - tests/golden/array_sort.fc: every element type, ranges, places
    through fields and indexes, generic code, large, sorted, reversed
    and all-equal inputs, and a copy that keeps its order;
  - tests/golden/err_array_sort.fc: the refusals above;
  - tests/golden/panic_sort_range.fc and panic_sort_nan.fc;
  - tests/golden/array_sort_random.fc: `sort` against `sort_by` for
    300 sizes of ints, floats and strings with many ties, whole and in
    a range. It also passes under AddressSanitizer, UBSan and the leak
    tracker (`fastc run --debug`).

## Exit checks for A1 (ADR 0070 batch 3, 2026-12-18)

A1 had no exit-check section. Written from its decision and the tests
listed under Consequences, each is met or recorded:

- Every element type, ranges, places through fields and indexes, large,
  sorted, reversed and all-equal inputs, and a copy that keeps its order
  (`tests/golden/array_sort.fc`, debug with the sanitizers and leak
  tracker, and release); `sort` against `sort_by` for 300 sizes, whole
  and in a range (`tests/golden/array_sort_random.fc`).
- **The range checked once, before anything moves:** outside
  `0 <= a <= b <= count` it panics (`tests/golden/panic_sort_range.fc`);
  an empty and a one-element range move nothing (`array_sort.fc`).
- **NaN:** a NaN compared panics (`tests/golden/panic_sort_nan.fc`); a
  NaN in a one-element range is never compared and doesn't panic
  (`array_sort.fc`).
- **Order of evaluation:** a place's index, then `a`, then `b`
  (`tests/golden/evaluation_order.fc`; the language spec's rule that a
  receiver comes before its arguments).
- **Refusals:** the table above (`tests/golden/err_array_sort.fc`).
- **Performance:** the figures above are wall time on a shared machine
  with differences under 20% not claimed. That suffices for Preview;
  Stable needs matched measurements on a named machine (ADR 0065).
- No formatter test: `xs.sort(1..4)` is a method call with a range
  argument, syntax the formatter already handles for slices and `for`.
- **Parts of other items:** sorting `Uuid` values in `array_sort.fc` is
  std.uuid's part, and the generic `sorted_copy` is generic functions'
  part; each follows its own level. Slices A2 to A4 are separate.
