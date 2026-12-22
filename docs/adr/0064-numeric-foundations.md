# ADR 0064: Numeric foundations

- **Status:** Direction accepted 2026-12-13, after review: the order
  (remove work before kernels, kernels before threads) and the eight
  slices. Each slice's details are accepted when it starts. Slice 1's
  contraction fix is done.
- **Date:** 2026-12-13
- **Builds on:** the [numerical computation roadmap](../numerical-computation-roadmap.md)
  (NC0–NC13), the [numerical semantics contract](../numerical-semantics.md),
  ADR 0006 (sized integers), ADR 0009 (division), ADR 0042 (C interop),
  ADR 0043 and 0045 (std modules, std.sqlite's shim), ADR 0049 (array
  slices), ADRs 0035–0037 (ownership in research continuations), ADR 0056
  (typed conversions), ADR 0058 (generics), ADR 0059 (resource
  efficiency), ADR 0062 (`= builtin` and the registry), the
  [concurrency contract](../concurrency-contract.md), the
  [resource exhaustion contract](../resource-exhaustion-contract.md) and
  the [semantic storage plan](../research/semantic-storage.md).

## Context

Helix, the earlier language, is ahead of fastc at five things: large
matrix products, n-dimensional arrays, data frames, parallel numerics and
interactive scripting. The repository already plans much of the ground
underneath them. This ADR orders the work, says what each step builds on,
and changes the existing plans only where it says so.

What fastc has today (2026-12-13, read from the repository):

- `float` is binary64 and the only floating type. The NC0 inventory found
  no `f32` in the checker's registry (`numerical-computation-roadmap.md`).
  `design.md` §3 still lists `f32` as a type; that line is stale.
- `[T]` is reference counted with copy-on-write (`fc_arr_unique`). An
  array of up to 1 KiB keeps its elements in its header's allocation, and
  a slice of 64 bytes or more is a view that keeps its source alive
  (ADR 0049). Sized integer element types are already stored packed
  (`fc_t_i16` and the like).
- Reference counts are not atomic and a program can't start a thread
  (ADR 0048, Context). `std.http` gets more cores by forking processes.
- The SIMD and fusion research (ADRs 0014–0032) covers integer pipelines.
  Float reductions are strict and sequential, as `numerical-semantics.md`
  requires.
- The only matrix product is Helix's naive k9 loop, ported in
  `bench/k9_matmul_naive.fc`. It runs at about C's speed (historical:
  329.5 ms automatic at `fdd4860`, `docs/performance/main-baseline-2026-12-09.md`;
  the README's undated table gives 369 ms against C's 384 ms). No tiled
  kernel exists, and no k8.
- Ownership transfer is a restricted research subset: one fresh literal
  `[int]` returned from a two-statement function (`FASTC_OWNERSHIP_TRANSFER`,
  `research/semantic-storage.md`; retired by ADR 0067 O3, whose moves at
  the last use replace it). ADR 0059's RI0 measurement
  (`bench/resources.sh`, allocation counters) is accepted but not
  implemented. (Implemented since, 2026-12-13, as `bench/resources.py`:
  see ADR 0059's "RI0 as implemented".)
- Builds passed no `-ffp-contract` flag (`crates/cli/src/main.rs`,
  `cflags`). GCC's default for `-std=gnu11` is `-ffp-contract=fast`, so
  a multiply and an add became one fused instruction on targets with FMA:
  `FASTC_TARGET_CPU=x86-64-v3` and `v4`, not the default `portable`.
  Found while drafting this ADR and fixed ahead of it on 2026-12-13
  (section 1).
- NC0 is not closed. There are no frames, no CSV reader, no REPL.
  `design.md` §1 lists a REPL and auto-parallelism as non-goals for v1.

What Helix has (pinned for this ADR at `654e6d3`), and how it got there:

| | Helix | Its cost, recorded in Helix |
|---|---|---|
| Matrix product | `tensor(…).matmul()` calls faer (`src/tensor.rs`) | Its own k8 header: OpenBLAS 4.0× faster than faer at n=1024 with the GEMM isolated, and about 94% of the whole-process time spent in startup and building boxed values (historical, Helix 2026-08) |
| n-d arrays | `ndarray` over `f64` only | A second build path for autodiff-tracked tensors |
| Frames | A native engine (`src/backend/native/`) with Polars kept as the oracle | Two engines behind a feature-gated seam; Stage 4, making native the default, not taken |
| Parallelism | rayon in the JIT's array kernels and the CSV reader | Removed once as memory-bound, reintroduced per kernel with a disclosure of why each is order-preserving (`docs/vectorized-kernels.md`) |
| Interactivity | A REPL over a tree-walker, a VM and a JIT | Three engines with diverging semantics, `helix-lessons.md` root cause 1 |

Helix's architecture is what fastc's design rejected (`design.md` §14,
`helix-lessons.md`). Its algorithms, tests and benchmark rules are worth
taking. Section 9 names them.

## Decision

The order is fixed by one rule, ADR 0059 section 1 applied to numerics:
remove work before adding hardware. Allocations, copies and reference
count updates come out before kernels are tuned, and kernels are tuned
before threads are added. Each slice states what it builds on, a
deterministic exit check that can fail the gate, and a performance target
that is reported, never asserted.

Nothing here adds syntax beyond what section 2 justifies: no operator
overloading (a `design.md` §1 non-goal), no indexing syntax, no
annotations. Matrices, frames and parallel loops are std functions. A
program that imports none of them compiles to the same C as before.

### 1. Close NC0 first: contracts, flags and the harness

This is NC0 as the numerical roadmap defines it, plus three things it
needs:

- **Contraction off.** Done 2026-12-13, ahead of this ADR, as a fix
  under the existing contract: every build passes `-ffp-contract=off`,
  and `bench/run.sh` compiles its C comparators with it and keys their
  cached baselines by the flags. `crates/cli/tests/float_contract.rs`
  computes `x * x - y`, 0 when rounded twice and 2^-60 when fused, as a
  scalar, in a vectorized `map` and in a running total, with GCC and
  Clang, release and debug, on `portable` and each FMA target the host
  runs (`x86-64-v3`, `v4`). Only programs
  that were contracted, which the contract never allowed, print
  differently.
- **A numeric benchmark harness** built on ADR 0059's RI0 counters, not
  beside them. RI0 is implemented first if it isn't yet. For each workload
  it records wall time, user and system CPU time, peak RSS, page faults
  (`helix-lessons.md` §3 lists them as open), allocations and bytes, and
  retains and releases, the last two from counters compiled in only for
  the harness.
- **Matched comparators.** Section 10 defines them.

Exit: the NC0 checklist in the roadmap, the contraction test (passing), and the
harness producing one JSON line per run for the existing k1–k9 ports and
the NC0 dot, affine and GEMM fixtures.

### 2. `f32`

`f32` is IEEE binary32, introduced with full checker, emitter, runtime,
descriptor, formatting, collection and tooling support, as
`numerical-semantics.md` requires. The open questions there are settled:

- **Literals take the expected type**, as integer literals already do
  (ADR 0006 rule 4): `x: f32 = 0.1`, `[f32]` literals, an `f32` parameter.
  The decimal text is rounded once, directly to binary32, and emitted as a
  C hex float literal, so `0.1` is not rounded to binary64 first (double
  rounding). With no expected type a literal is `float`, as now.
  A literal that overflows binary32 is a compile error.
- **No suffix.** An `f` suffix would be the only literal suffix in the
  language, and expected types cover every case found in the NC0
  fixtures. If slice 4's kernels or examples show a case they don't
  cover, a suffix is proposed then, with that case.
- **No mixing.** `f32` and `float` never combine implicitly, as `int` and
  `float` don't. `x.to_float()` widens exactly. `x.to(f32)` rounds to
  nearest, ties to even, and panics when a finite value rounds to
  infinity, as `to` panics for an integer out of range; infinities and
  NaN convert to themselves. `x.to_int()` behaves as `float.to_int()`.
- **Division.** `/` on two `f32` gives `f32`. On every other number type
  it still gives `float`. This amends ADR 0009 rule 1, whose wording
  ("`/` always gives a float") predates `f32`; its reasoning, that `/`
  never truncates, is unchanged.
- **Comparisons, NaN, rounding** follow ADR 0009 and
  `numerical-semantics.md` unchanged: IEEE `==`, ordered comparisons
  panic on NaN, round-to-nearest-even, signed zero and subnormals kept.
  The `round`, `floor`, `ceil`, `trunc` methods (SL1.1) gain `f32` forms.
- **Printing** gives the shortest text that reads back to the same
  binary32 value (`0.1`, not `0.10000000149011612`). JSON encodes and
  decodes `f32` the same way. SQLite stores it as `REAL`, widened exactly;
  reading narrows with `to(f32)`'s rule.
- **Storage** is packed: `[f32]` holds four-byte elements, as `[i16]`
  holds two.

Exit: goldens for every conversion boundary (largest finite, smallest
subnormal, the binary32 rounding midpoints, NaN, both infinities, signed
zero) checked against an independent oracle written with Python's
`struct` and `fractions`, in debug with sanitizers and in release, GCC and
Clang. The generated C of every existing golden is byte-identical apart
from line numbers, as ADR 0062 slice 4 checked. Hello world's size is
unchanged.

### 3. `std.tensor`: n-dimensional arrays over `[T]`

*Detailed design proposed in [ADR 0132](0132-std-tensor.md) (2026-12-22),
which refines this section and section 5.*

```fastc
import std.tensor

a: Tensor[float] = tensor.build(512, 512, (i, j) => ((i * j) % 100).to_float() * 0.5)
b = tensor.from(values, [512, 512])?          # takes the [float] buffer, fails ShapeError
c = a.matmul(b)?                              # fails ShapeError on mismatched inner sizes
r = c.row(3)                                  # a view: no copy
t = c.transpose()                             # a view: strides swapped
total = c.map(x => x * 2.0).sum()             # one loop, no temporary (slice 4)
```

- `Tensor[T]` is a std type in fastc, `sealed opaque`, holding a `[T]`
  buffer, an offset, a shape and strides. Its value semantics are the
  array's: a view (`row`, `slice`, `transpose`, `reshape` of a contiguous
  tensor) shares the buffer and holds a reference to it, exactly as
  ADR 0049's views do, and a change to any tensor copies a shared buffer
  first. No tensor can change another; there are no aliasing writes and
  no lifetimes.
- Shapes and strides are stored inline, up to rank 8, so a tensor costs
  one allocation for its buffer and none for its shape. `rank()` and
  `dim(i)` read them; `shape()` returns a new `[int]`.
- Element types are numeric: `int`, `float`, `f32`, the sized integers
  and `byte`. This is a builtin constraint, `Number`, satisfied by the
  compiler's rules as `Data` is (ADR 0058 section 3), so `Tensor[str]` is
  refused at the type. In a generic body `Number` grants nothing beyond
  `Eq` and `Show`: generic arithmetic is not decided here (see Not decided
  here). Kernels that need per-type code are `= builtin` (ADR 0062
  section 4), written by the compiler for each element type, and listed in
  `crates/check/src/builtins.rs`.
- Every size and stride product is computed first and checked, with
  `fc_mul_size`'s rule; past the cap is the existing clean panic
  (`helix-lessons.md` §4, the resource exhaustion contract). Zero-sized
  dimensions are valid. A shape mismatch is a typed `ShapeError` where the
  caller can supply the wrong shape, and a panic with both shapes for an
  index out of range, as array bounds are.
- Reading one element is `t.at(i, j)`, overloaded by count up to rank 4.
  Writing one element is `t = t.set(i, j, v)`: a value in, a value out, as
  `with` works on records. Without slice 4 that copies the buffer on each
  call, so `set` ships with slice 4, not before. Indexing syntax
  (`t[i, j]`) is not proposed: slice 4 measures whether `at` and `set`
  compile to the same C as an indexed `[T]` loop, and only a measured gap
  would justify syntax, in its own ADR.
- `tensor.from(xs, shape)` stores `xs`'s buffer without copying. If the
  caller still holds `xs`, the buffer is shared, and the first change to
  either copies it, as for any array.
- Contiguous storage is row-major. A non-contiguous view passed to a
  kernel that needs contiguity is copied once, by the kernel, and
  `fastc explain resources` (ADR 0059 RI2) reports it.

This is NC2 ("dense storage and views"). NC3, a separate numerical IR
and verifier, is deferred: the slices below extend the typed HIR and the
existing semantic passes, as the roadmap's own Architecture section and
principle 10 ("one authoritative production semantic model") ask. A later
ADR may propose the IR with a measured need.

Exit: goldens for every view kind and every refusal on `float`, `f32`,
`int` and `i16`; a golden showing that changing a view leaves its source
unchanged and the reverse; size-overflow panics at each product; the leak
tracker clean with views outliving their source; and, from RI0's counter,
exactly one allocation for `build` and zero for each view (deterministic).

### 4. Remove the work: ownership, reference counts and in-place updates

Before any kernel is tuned, numeric code must stop paying for copies and
count updates it doesn't need. This slice takes up ADR 0059 section 5
items 1 and 2 (escape analysis, RC elision in loops) and the semantic
storage plan's SS4, SS5 and SS7, for buffers. As ADR 0059 requires, the
analysis itself is decided in its own ADR, with RI0's evidence; that ADR
should also serve the scoped values ADR (ADR 0062 section 6), which
needs the same facts, and ADR 0066's regions and owned blocks (direction accepted),
whose section 1 lists the facts all three need. That ADR is ADR 0067
(accepted), whose slices O2 to O4 carry this section's exits. This ADR fixes what that analysis must achieve
before slices 5–8 measure anything:

- **Reuse of a unique, dead buffer.** `t = t.set(i, j, v)`,
  `t = t.map(f)` and `c = a.matmul(b)` with the old `c` dead and the same
  shape write into the existing buffer when its count is one and nothing
  reads the old value afterwards (Perceus-style reuse, Lean's
  "functional but in place"; `research/semantic-resource-planning.md`).
  When the buffer is shared, it is copied once, as `fc_arr_unique` does
  today. For arrays, implemented 2026-12-14 as ADR 0067's O4
  (experimental): `xs = xs.map(f)` and `xs = xs.filter(p)` over plain
  elements, and either at the source's last use. A million floats
  remapped 1,000 times make 3 allocations instead of 2,003. Tensors and
  `matmul` wait for `std.tensor`.
- **Borrowed parameters.** A function that only reads a tensor or array
  parameter neither retains nor releases it. `research/parameter-escape.md`'s
  classifier is the starting point; it is not a proof yet, and this slice
  makes it one.
- **Last-use transfer** beyond the straight-line literal subset that
  `FASTC_OWNERSHIP_TRANSFER` covered (since retired: ADR 0067 O3), with branches handled
  path-sensitively, reusing the final-read transfer and live-bit
  machinery ADR 0035 built for continuation frames rather than a second
  ownership model. Implemented for strings, arrays and maps as ADR
  0067's O3 (2026-12-13), on the shared ownership facts; records,
  tuples, sums and optionals are left for a later revision.
- **Fusion over tensors**, extending ADR 0059's RI1 from record arrays:
  chains of `map`, `zip_with` and one reduction over tensors of the same
  shape become one loop with no temporary.
- Failure order is unchanged: an overflow or NaN panic is reported at the
  same element as the unfused program. Eliminated allocations follow the
  resource exhaustion contract; the size checks they would have made stay.

Exit, all deterministic and counted by RI0 in the gate:

- 1,000 iterations of `t = t.map(f)` over 1M floats: one allocation in
  total, zero copies.
- n calls of `t = t.set(…)`: allocations constant in n, at n and 4n, as
  the growth tests check arrays (`scripts/growth-work.sh`).
- Passing a tensor to a read-only function in a loop: zero retains and
  releases per iteration.
- `a.map(f).zip_with(b, g).sum()`: zero temporary allocations.
- Each optimization is a separate switch in `optimization-inventory.md`
  with a canonical path, engagement and rejection tests and a sabotage
  check, under the inventory's existing promotion policy.

### 5. Kernels: strict by default, BLAS when asked

Kernels are std functions over `Tensor[T]`: `dot`, `sum` and `mean`
along an axis, `max`/`argmax`, `gemv`, `matmul`, `transpose` copies, and
for linear algebra an LU solve with partial pivoting and a Householder QR
least-squares solve. This is NC4.

- **`matmul` is exact to the strict contract.** Each output element is
  the sum over k in increasing order, multiply then add, no contraction.
  The kernel is tiled for cache in i, j and k and vectorized across j:
  each lane is a different output element and keeps its own k order, the
  case `numerical-semantics.md` already admits ("independent lanes may
  vectorize without changing that order"). Continuing one accumulator
  across k blocks keeps the order. Results are bit-identical on every ISA,
  at every tile size and every thread count (slice 7).
- **Reductions have one documented order.** `tensor.sum` and `dot`
  define their order instead of inheriting a loop's: eight interleaved
  accumulators (element i to accumulator i mod 8), within fixed blocks of
  4,096 elements, combined in a fixed pairwise tree. SSE2, AVX2, AVX-512
  and scalar code compute the same sums, so the result does not depend on
  the CPU or, in slice 7, on the thread count. Pairwise combination also
  bounds the error better than one running sum. This is an explicit
  contract on an explicit API, which `numerical-semantics.md` allows;
  `[float].sum()` keeps its left-to-right order and is unchanged.
- **Integer sums are exact or panic.** `tensor.sum` over integers
  accumulates block partials in 128 bits and panics when the exact total
  doesn't fit the element type, whatever the order. This differs from
  `[int].sum()`, which panics at the first prefix that overflows, and the
  docs say so.
- **Least squares uses QR, not the normal equations.** Helix's
  normal-equations regression scored 0 correct digits on NIST's Filip
  dataset (`helix-lessons.md` §5; Helix `src/stats.rs`).
- **`std.blas`, optional.** A std module whose C shim calls `cblas_dgemm`
  and `cblas_sgemm`, linked only when imported, as std.sqlite links
  `-lsqlite3` (ADRs 0043, 0045). The extern boundary has no numeric
  buffer type (ADR 0042 passes `[byte]` only), so the shim is std's own C,
  as `std/sqlite.c` is. Every dimension and leading dimension is checked
  in fastc before the call, since BLAS checks nothing. Its contract is
  BLAS's: contraction and any summation order are allowed, results are
  checked against an error bound, not bits, and are not promised
  identical across thread counts or BLAS builds. The library and its
  version are printed in every benchmark that uses it. Choosing between
  `matmul` and `blas.gemm` is the program's choice, visible in its
  imports.

Exit (deterministic):

- Helix's k8 data (A[i][j] = ((i·j) mod 100)·0.5, B[i][j] =
  ((i+j) mod 100)·0.25) makes every partial sum an exact multiple of 1/8,
  so any correct GEMM, blocked, SIMD, fused or not, gives the same bits.
  The anchor C[0][0] + C[n−1][n−1] + C[n/2][n/2] is checked against an
  exact rational oracle at n = 8, 64, 512, 1024 and 2048 (Helix's
  `oracle_k8.py` values: 420, 44696, 305545.5, 606023.5, 1229887.5, to be
  recomputed by fastc's own oracle) for `matmul`, `blas.gemm` and the
  naive k9 loop.
- On random data, `matmul` is bit-identical across `portable`,
  `x86-64-v3` and `x86-64-v4` builds, GCC and Clang, and equals a scalar
  reference in canonical mode; `blas.gemm` is within γ_k·|A|·|B| of an
  exact rational product, elementwise.
- Odd shapes: 0, 1, 7, 33 and 1023 in each dimension, non-contiguous
  views, `f32` and `float`.
- The LU and QR solvers on NIST's Statistical Reference Datasets, each
  statistic's log relative error within one digit of the best any binary64
  program can get on those inputs, computed in exact rational arithmetic
  as Helix's `examples/data/nist/ceiling.py` does.

Targets (reported, section 10's rules): single-threaded `matmul` at
n=1024 `float` within 2.5× of single-threaded OpenBLAS `dgemm` (strict
arithmetic forgoes FMA, so parity isn't the target); `blas.gemm` within
5% of the same call made from C; the k8 workload's whole-process time
dominated by the GEMM, not construction, the cost Helix's k8 header
records.

### 6. `std.frame`: typed columnar frames from record types

*Detailed design proposed in [ADR 0133](0133-std-frame.md) (2026-12-22),
which refines this section.*

A frame is an array of records stored by column. The record type is the
schema, so there is no schema inference and no untyped cell.

```fastc
import std.frame
import std.csv

type Sale(region: str, amount: int, price: float, refunded: bool)

sales: Frame[Sale] = csv.decode(text)?                       # columns matched by name
sales: Frame[Sale] = db.all("SELECT region, amount, price, refunded FROM sales")?
big = sales.filter(s => s.amount > 100 and not s.refunded)  # reads two columns
amounts = big.column(s => s.amount)                          # a [int] view, no copy
by_region: {str: int} = big.group_by(s => s.region).sum(s => s.amount)
sorted = big.sort_by(s => s.price)                           # stable
rows: [Sale] = big.rows()
```

- **Generated per record type**, as JSON conversion is: `Frame[T]`'s
  column layout and its `from_rows`, `rows`, `csv.decode` and
  `csv.encode` are `= builtin` functions the compiler writes for each
  record type used, straight-line C with no reflection, through the
  registry (ADR 0062 section 4). A record type used with no frame costs
  nothing. The engine (filter, sort, group, join) is std code in fastc
  over the generated columns, not compiler code.
- **One row machinery.** ADR 0056 section 3's typed rows (`db.all` into
  `[T]`, columns matched by name, a missing or mistyped column failing
  with `Column(name, message)`) is not implemented yet. It is built once
  and serves both: the expected type chooses the conversion (ADR 0056
  section 2), so `db.all` into `Frame[T]` fills columns directly and into
  `[T]` fills records. `csv.decode` uses the same name matching and the
  same errors. `Store`, waiting for rows in ADR 0062 slice 2, arrives
  with this machinery.
- **Field-reading lambdas.** `filter`, `column`, `group_by`, `sort_by`
  and the aggregations take lambdas over a row; a lambda that only reads
  fields compiles to a loop over the columns it reads, ADR 0059's RI1
  condition. Any other lambda materializes rows, and RI2 reports it.
- **Deterministic by construction**, the property Helix's native engine
  got by being a plain loop: groups come out in first-seen order, which
  fastc's insertion-ordered maps (ADR 0003) give for free; sorts are
  stable on an index permutation; joins emit in left order, then
  unmatched right rows in right order; float group sums are left to right
  in row order.
- **Missing values are `T?` fields**, stored with a validity mask. There
  is no three-valued `missing` (rejected in `design.md` §14): summing an
  `int?` column is refused until the program handles `none`.
- **String columns** start as `[str]`. Dictionary encoding, which
  Helix's engine uses to move four-byte codes instead of counted strings
  (`src/backend/native/columns.rs`), is adopted only if slice 6's
  benchmark shows it pays in fastc.
- CSV is RFC 4180 in both directions, with Helix's two-pass reader
  (a quote-parity scan for record boundaries, then field parsing); the
  parallel second pass waits for slice 7.

Exit (deterministic): a differential campaign, as Helix's
`src/backend/native/tests.rs` runs against Polars, comparing every verb
cell by cell with an independent reference written in plain Python over
the same CSV, on generated data including empty frames, one row, all-`none`
optional columns, duplicate keys, NaN in float columns (and the ordered
comparison panic it causes in `filter`), and quoted fields with newlines;
RI0's counter shows `filter` then `column` allocating only the result
columns; the generated C of programs without frames unchanged.

Targets (reported): on Helix's `bench/df` verbs at 5M rows, peak RSS
and CPU time no worse than Helix's native engine at the pinned revision,
and the phases timed separately (startup, read, query) as Helix's
`docs/benchmarks.md` does.

### 7. `std.par`: parallel loops and reductions, identical at any thread count

**Amendment (ADR 0117, accepted for P0–P2 on 2026-12-19).**
[ADR 0117](0117-std-par.md) designs `std.par` in detail; slices P0 and
P1 (`map`, `map_indexed`, `tabulate`, `sum`, `reduce`, `map_reduce`) are
implemented, experimental. It changes this section in four places, and
the text below is read with them:

- "Work is split into chunks by the data's size alone" applies to
  reductions. Shape-preserving operations (`par.map` and its kin) may
  split by any rule, since each element's result is independent of the
  split (ADR 0117 section 3.1).
- "Counted elements and allocation in workers wait for C11 proper" is
  replaced by ADR 0117 section 7.3's rules, from its slice P4; until
  then workers are refused counted values and allocation as written here.
- `std.par` no longer waits for slice 5. ADR 0117 section 3.3 defines
  the float order (blocks of 4096, eight accumulators, a pairwise tree)
  and `tensor.sum` reuses it when slice 5 lands, so the two still agree
  bit for bit.
- The determinism test's thread counts are 1, 2, 3, 7, 8 and the
  machine's count.

Only now does the work get threads. This is NC7 and a narrow, early part
of roadmap C11, without the scheduler C6–C10 build. It doesn't start
until slice 5's reduction order is implemented and its test, the same
bits from scalar, SSE2, AVX2 and AVX-512 code, passes: splitting work
across threads is reproducible only on top of a fixed order.

```fastc
import std.par

total = par.sum(xs)                                  # same bits as tensor.sum(xs)
ys = par.map(xs, x => x * x + 1.0)                   # a new [float]
c = par.matmul(a, b)?                                # same bits as a.matmul(b)
```

- **Explicit.** Parallelism happens where the program calls `std.par`,
  nowhere else, as `design.md` §9 ("parallelism is always explicit"),
  principle 13 and the concurrency contract require. These are functions,
  not the `par for` of `design.md` §9 or the `parallel { }` block of the
  concurrency contract; both remain candidates for effectful structured
  concurrency, and nothing here rules them out. The compiler doesn't parallelize
  on its own. ADR 0059 section 1's "parallelism only when it lowers total
  CPU time" governs choices the compiler makes; for an explicit call the
  benchmark reports CPU time beside wall time, as Helix's kernel suite
  does, so a wall-time win bought with cores is visible.
- **Results don't depend on the thread count.** Work is split into
  chunks by the data's size alone, never by the number of threads, and
  partial results are combined in chunk order. `par.sum` uses slice 5's
  block order, so it equals `tensor.sum` bit for bit; `par.map` writes
  disjoint chunks of its result; `par.matmul` splits output rows. There
  is no nondeterministic mode. This answers Helix's grouped float sum that
  gave 4 or 5 different answers in 12 runs (`helix-lessons.md` §2).
- **No reference count crosses a thread.** `design.md` §9 plans to mark
  values shared when they cross a task boundary and count those
  atomically; that stays C11's design. `std.par` needs neither. A worker
  body may read packed
  buffers of numeric elements, compute on scalars and write its own chunk
  of a fresh result. The checker refuses a lambda that allocates, touches
  a counted value, calls a function with effects or can suspend; the
  message names the operation. The caller's references keep every buffer
  alive until the join, and workers never change a count. This is the
  "safe shared representation" the concurrency contract allows without
  atomic counts, and it doesn't touch the allocator, whose thread safety
  `runtime-architecture.md` says is unaudited. Counted elements and
  allocation in workers wait for C11 proper.
- **Failures are the sequential program's.** A worker that would panic
  (an overflow, a NaN comparison) records its element index and stops;
  after the join, the panic with the lowest index is raised on the
  calling thread with the message the sequential loop gives, the rule
  Helix's CSV reader uses for errors ("the earliest row's error wins").
  Chunks below a failing index run to completion so an earlier failure
  can't be missed.
- **Threads.** A pool starts at the first `par` call, never before, and
  is linked (with `-lpthread`) only into programs that import `std.par`.
  `FASTC_THREADS` sets its size; the default is the CPUs the process may
  run on, and an unparseable value is an error, never a silent default
  (`helix-lessons.md` §4). In a `serve_workers` child (ADR 0048), which
  already has a core of its own, the default is 1. `serve_workers`
  refuses to fork once a pool has started, because a forked child keeps
  only the forking thread.
- Below a size threshold, measured per operation, work stays on the
  calling thread; the result is the same either way.

Exit (deterministic): every `par` golden prints byte-identical output at
`FASTC_THREADS` = 1, 2, 3, 7 and the machine's count, and equals the
sequential function; a ThreadSanitizer build of those goldens reports
nothing (roadmap C1 asks for TSan); a golden whose overflow is in the
last chunk and one whose NaN is in two chunks report the lowest index;
the generated C and link line of programs without `std.par` unchanged.

Targets (reported): `par.matmul` at n=2048 and `par.sum` over 100M
floats at 2, 4 and 8 threads, with wall time, total CPU time and speedup.
Memory-bound operations are expected to scale poorly, as Helix found
(`docs/vectorized-kernels.md`, "Why not threads"), and the report says so
rather than hiding them. The parallel CSV pass from slice 6 lands here,
with the same earliest-error rule.

### 8. Interactive scripting: measured, and possibly not shipped

fastc compiles ahead of time through a C compiler. A REPL can't hide
that; it can only make each step small. The experiment:

- `fastc repl`, experimental. Each cell is checked against the
  declarations of earlier cells, emitted as C, compiled with `-fPIC
  -shared` and loaded with `dlopen` into a host process that holds the
  runtime. A top-level binding becomes a global in its cell's object;
  later cells see it through generated declarations. Redefining a name
  makes a new binding; earlier cells keep the old one.
- Each cell's C is cached by content, using the executable cache's exact
  identities (`research/executable-cache-v2.md`), so rerunning an
  unchanged cell compiles nothing.
- Cells compile in debug mode by default (sanitizers, `-O0`) for latency;
  an explicit command rebuilds a cell in release mode.
- **A panic ends the session.** Unwinding through C and std state isn't
  safe (ADR 0062, Not in this ADR). The host restarts and replays cells
  from the log, using the cached objects, but replays automatically only
  cells whose conservative effect summary (`crates/check/src/effects.rs`:
  no output, no unknown or foreign call) shows they touch nothing outside
  the process; the rest are listed for the user to rerun. `design.md` §8's
  `fastc effects` command doesn't exist yet and isn't needed for this.

What must be measured before it is supported, on the reference machine
with GCC and Clang: per-cell latency at the median and 95th percentile
for cells of 1, 20 and 200 lines, split into check, emit, C compile,
link and `dlopen`; session start; resident memory after 100 and 1,000
cells, since every object stays loaded; replay time after a panic. The
historical point of reference is an edited tiny-project build of about
87 ms end to end (`roadmap.md`, module cache measurements); the target
is a 95th percentile under 200 ms for a 20-line cell. A faster C compiler
for cells (TCC, for example) is a candidate only for code emitted without
the SIMD helpers, and only with the same golden output.

If the target isn't met, `fastc repl` isn't shipped, and Helix stays the
interactive tool: explore in Helix, then write the program in fastc. That
is a supported outcome of this slice, not a failure of it.

### 9. What is taken from Helix, and what isn't

Taken, with credit in each file that uses it:

- **Benchmark rules** from `bench/kernels/README.md`: the anchor gate
  before any timing; a gate sabotaged once to prove it can fail; anchors
  that require the whole computation; `%CPU` beside wall time; page-size
  settings equalized or disclosed; each kernel's header saying what it
  really measures. fastc's `bench/run.sh` already enforces the first;
  the fifth is disclosed in the README's prose (`helix-lessons.md` §3).
- **k8 and its method**: the exact dyadic GEMM data and anchor (slice
  5), and isolating the GEMM by running the same program with 1 and 11
  products and taking (t11 − t1)/10, so construction cancels. fastc ports
  k8 (and the missing k6) to `bench/` with C, Rust and Go peers.
- **Certified answers**: NIST StRD with the exact-arithmetic LRE ceiling
  (`examples/statistics/nist.helix`, `examples/data/nist/ceiling.py`).
- **The differential campaign** of `src/backend/native/tests.rs`, with
  decided differences asserted as differences so an accidental one can't
  hide.
- **Frame algorithms**: first-seen grouping (`group.rs`), stable
  multi-key sort on a permutation (`sort.rs`), four-kind hash join in
  left-then-right order (`join.rs`), the two-pass CSV reader and its
  earliest-error rule (`csv.rs`), dictionary-encoded strings
  (`columns.rs`) if measured to pay.
- **Workloads**: `bench/df` (filter, group, join, parse, read, sort,
  unique, with, and its generator), and from `bench/crosslang` the
  groupby, matmul, stats and inverse workloads.
- **The parallelism disclosure** of Helix's JIT kernels: each parallel
  std function's documentation says why its result is order-independent.

Not taken: a second engine or an interpreter; Polars or any dual-engine
seam; faer, ndarray or rayon (fastc's runtime is C and pays only for what
is imported); three-valued missing data; automatic parallelism; a tensor
type limited to `f64`.

### 10. How results are compared and reported

- **Matched workloads.** Same algorithm, same operation order, same data,
  same thread budget, same output bytes. Missing comparators are reported
  as unavailable, never estimated (numerical roadmap, NC0 item 6).
- **Matched safety.** fastc checks integer overflow and bounds and
  panics on ordered NaN comparisons. Comparators run with the same checks:
  Rust in release with `-C overflow-checks=on`, its default bounds checks,
  and ordered float comparisons through a helper that panics on NaN; C
  with `__builtin_*_overflow` and explicit bounds tests. An unchecked C
  build at `-O3 -ffp-contract=off -fno-fast-math` is reported too,
  labelled as the unchecked floor. All use the same `-march` level as the
  fastc build. Helix runs with its own semantics, and differences that
  matter to a workload are listed beside its number. BLAS comparators
  (OpenBLAS through NumPy or C) run single-threaded unless the row says
  otherwise.
- **Correctness is deterministic.** Anchors, oracle comparisons,
  bit-identity across ISAs and thread counts, allocation and count
  numbers: each passes or fails, the same way on any machine, and can
  fail the gate.
- **Performance is statistical.** Configurations run interleaved, at
  least 15 samples each after warm-up. The report gives medians, the
  spread, and a 95% bootstrap interval on each ratio. A target is met
  only when the whole interval is on the right side of it, and not met
  only when the whole interval is on the wrong side.
- **Inconclusive on a loaded machine.** The harness reads the load
  average and `/proc/pressure/cpu` before and after each block, records
  the environment as `scripts/growth.sh` does, and runs a fixed C control
  loop between blocks. If load or pressure exceeds the harness's recorded
  thresholds, the control drifts by more than 10%, or the interval
  straddles the target, the result is **inconclusive**, with the reason.
  An inconclusive result never passes or fails anything; a slice whose
  target is inconclusive stays open.
- **No gate is weakened.** The existing timing stage (`scripts/growth.sh`,
  n vs 4n) and every existing gate keep their thresholds and pass/fail
  behaviour. The numeric performance reports are a separate stage that
  reports and never fails.
- Every figure in documentation says whether it is historical (with
  revision, date and machine) or a target.

## Order of implementation

1. **NC0 closed**: contraction off, the RI0-based harness, comparators,
   the inconclusive rules (section 1, section 10).
2. **`f32`** (section 2). NC1.
3. **`std.tensor`** without `set` (section 3). NC2.
4. **Ownership, counts and in-place updates**, with its own analysis ADR
   under ADR 0059 section 5; `Tensor.set` lands here (section 4). The
   storage-planning half of NC5, moved ahead of NC4.
5. **Kernels and `std.blas`** (section 5). NC4.
6. **`std.frame` and `std.csv`**, with ADR 0056's typed rows
   (section 6). Not in the NC list; depends on 1, 3 and 4, not on 5.
7. **`std.par`**, then the parallel CSV pass (section 7). NC7, and a
   narrow part of C11.
8. **`fastc repl`**, the experiment (section 8). Depends only on 1 and
   may run in parallel with 2–7.

Frames come before threads because ADR 0059 puts parallelism last, and
because frames need slice 4's copy-free gathers more than they need
cores. Each slice updates the agent quickstart, language spec, feature
matrix, roadmap, std README, editor grammar where syntax is touched
(slice 2's literals only), `fastc docs`, capabilities and examples, per
the language change contract, and records the unaffected surfaces.

## Amendments to existing documents

- **Numerical computation roadmap.** NC3 is deferred (section 3). The
  storage-planning part of NC5 moves before NC4 (slice 4). NC7's
  "deterministic mode" becomes the only mode. Frames and the REPL are
  added as slices 6 and 8. NC6 and NC8–NC13 are unchanged and not
  decided here.
- **Numerical semantics.** Binary32's spelling, conversions, literals and
  division are settled by section 2; the contraction audit's finding and
  its fix are recorded there already.
- **ADR 0009.** Rule 1's wording: `/` on `f32` gives `f32`.
- **Concurrency contract and roadmap C11.** `std.par`'s fork-join over
  packed buffers precedes C6–C10 and needs no scheduler. It doesn't
  satisfy C11, which still requires verified transfer of counted values.
- **ADR 0059.** Section 1's parallelism sentence applies to choices the
  compiler makes; section 5's items 1, 2 and 5 are taken up by slices 4
  and 7, each still needing its own ADR where section 5 says so.
- **`design.md`.** The `f32` row describes a type that doesn't exist yet.
  "DataFrames, tensors … not in the compiler": the engines are std code,
  and the compiler writes only per-type conversions through the registry,
  as it does for JSON. "Vectorization is left to gcc" predates ADRs
  0023–0031. The REPL non-goal becomes slice 8's measured experiment.
  §9 gains a note that `std.par` is a function-level, count-free path
  ahead of its `par for` and shared-marking design.
- **`helix-lessons.md`.** The thread-count determinism row (§2) is
  enforced by slice 7; the NIST row (§5) by slice 5; page faults (§3) are
  reported by slice 1's harness.

## Not decided here

- Automatic differentiation (NC6), neural network primitives and training
  (NC8, NC9), mixed precision and quantization (NC10), accelerators
  (NC11), model deployment (NC12).
- Generic arithmetic over `Number` in user code, and `f16` or `bf16`.
- Indexing syntax for tensors, and operator syntax of any kind.
- Extending ADR 0042's extern boundary with numeric buffers, which would
  let packages call BLAS without a std shim.
- Counted elements, allocation and effects inside parallel workers
  (C11), and parallelism inside `serve_workers` children beyond one
  thread by default.
- A notebook protocol (a Jupyter kernel) on top of `fastc repl`.
- Parquet and other columnar file formats.

## Consequences

- Numeric programs get `f32`, tensors, frames and parallel loops as std
  modules; programs that import none of them compile to the same C and
  the same binary.
- Every target that has FMA stops contracting floating-point expressions,
  which can change the last bits of programs built with
  `FASTC_TARGET_CPU=x86-64-v3` or `v4`, toward what the contract always
  required.
- `tensor.sum`, `dot`, `par.sum` and `matmul` give the same bits on every
  CPU and thread count; `std.blas` is faster where FMA and BLAS's own
  order help, and says it is not bit-reproducible.
- fastc will not match OpenBLAS at large GEMM with strict arithmetic;
  programs that need that import `std.blas`.
- The ownership work of slice 4 benefits every program with arrays, not
  only numeric ones, and is a prerequisite for the scoped values ADR.
- A REPL may never ship; if it doesn't, Helix remains the interactive
  tool, and the docs say so.
