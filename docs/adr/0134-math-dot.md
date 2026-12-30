# ADR 0134: An exact dot product of small integers

- **Status:** Proposed 2026-12-30. Implemented on a branch for trial,
  experimental; not accepted, not released.
- **Builds on:** ADR 0042 (C interop), ADR 0064 (numeric foundations),
  ADR 0067's borrowed parameters, ADR 0115 (std.math), ADR 0117 (std.par)

## Context

A program that runs a language model in Fastc spends most of its time on
`sum += a[i] * b[j]`, with `[i8]` weights and `[i16]` inputs. x86
processors multiply and add 32 or 64 such numbers at once (AVX2's
`vpmaddwd`, AVX-512 VNNI's `vpdpwssd`). Two things kept a program from them:

- The default build targets every x86-64 processor, so it can't use them.
- The C compiler finds them in a loop only when the sums are written in one
  particular way, in blocks small enough for 32 bits.

## Decision

`std.math` gets one function:

```fastc
math.dot(a, i, b, j, n)   # the sum of a[i + k] * b[j + k] for k below n
```

- `a` is a `borrow [i8]` and `b` a `borrow [i16]`; the result is an `int`.
- The result is exact. A product is at most 2^22, so an `int` holds the sum
  of any array that fits in memory. It doesn't depend on the processor, the
  C compiler or the number of threads, which a sum of floats would.
- A range outside its array panics, before any element is read.
- It can be called in `par` workers, like the rest of std.math.
- The C is one plain loop, compiled three times (any processor, AVX2,
  AVX-512 VNNI). A call picks by what the machine has, so
  `FASTC_TARGET_CPU` doesn't matter to it. It doesn't include
  `<immintrin.h>`, which every program importing std.math would compile.
  Other architectures get the first version.

It takes offsets, not slices: a slice makes an array header, and a program
calls this for every row of a matrix.

### The C boundary

- std's own `extern` blocks may declare `[i8]` and `[i16]` parameters: a
  pointer and a count of elements. In a user's block they stay an error,
  as ADR 0042 says.
- std.math's C functions only read their arguments, during the call. The
  checker knows it (`hir::only_reads`), so they can be given borrowed
  arrays. Any other C function may still keep what it is given.
- Waiting output isn't flushed before a call to them. It was, as before
  every C call (ADR 0081), and in a `par` worker that raced with the other
  threads: lines printed before the call could appear twice.

## Measurements

2026-12-30, a 4-vCPU Xeon at 2.1 GHz with AVX-512 VNNI, shared, so runs
differ by a tenth or more. Billions of products a second, 4 threads, rows of
960, in C:

| | in cache | from memory |
|---|---|---|
| The loop with 64-element blocks, AVX2 | 71 | 33 |
| This loop, AVX2 | 105 | 37 |
| This loop, AVX-512 VNNI | 138 | 40 |
| Intrinsics, AVX-512 VNNI | 173 | 40 |

In a SmolLM2-360M program, whose weights then have one scale for each row
in place of one for 64 weights, a short prompt is read about 1.45 times as
fast (119 to 173 tokens a second), and one of 1,029 tokens 1.35 times.
Writing, which is limited by memory, doesn't change measurably.

## Rejected

- **Better hints for the C compiler alone.** They help only builds for a
  named processor, and only until the next compiler version.
- **`dot` for floats.** Fast ones add in another order and give another
  result; ADR 0064 owns that question.
- **`[i8]` by `[i8]`.** VNNI's instruction for it wants one side unsigned,
  so it needs a correction that takes back much of the gain.

## Not decided here

Other element types, a method form (`a.dot(b)` for whole arrays), and
matrix products (ADR 0064's kernels), which could also block for the cache.
