# ADR 0118: Affine indices without bounds checks, and sums checked per block

- **Status:** Accepted 2026-12-19; implemented (optimizations behind
  `FASTC_BOUNDS_AFFINE`, `FASTC_OVERFLOW_BLOCKS` and `FASTC_NOALIAS`, on
  by default, off in the canonical profile)
- **Date:** 2026-12-19
- **Builds on:** ADR 0009 (checked integer arithmetic), ADR 0012
  (checks the compiler proves can't fail: a range loop's copy without
  checks), ADR 0096 section 9 (NB-D: stores in that copy), ADR 0067
  (the research-control pattern: a switch, `all` for sabotage, debug
  verification)
- **Numbering:** 0117 is reserved for another batch.
- **Security review:** this changes code in `crates/emit_c` that omits
  runtime checks and emits C `restrict` (security guidelines section 8),
  and the generated-C cache identity. The checks omitted, the promises
  made to the C compiler and the proof for each are listed under "What
  is omitted, and why it is safe".

## Context

A user writing bioinformatics and quantum simulation code reported that
numeric loops are slower than Rust (internal item #48). Fastc keeps
every bounds and overflow check the language promises; the compiler may
drop one only where it proves it can't fail (ADR 0012, security
guidelines section 4).

### Kernels

`bench/loops/` holds ten kernels, each in Fastc, Rust (`rustc -O`, std
only) and hand-written C (`-O2 -ffp-contract=off`, Fastc's float
contract; `restrict` parameters where a C programmer would write them),
with the same output checked byte for byte before any time counts
(`mix4`, `givens4`, `tql2` and `eigrow` were added after the first
measurements, at a user's reports, and are measured in their own
sections):

| Kernel | What it does |
|---|---|
| `sum_int` | `s += xs[i]` over 100,000 ints, 4,000 times |
| `sum_float` | the same over floats |
| `dot` | `s += a[i] * b[i]` over 100,000 floats, 4,000 times |
| `prefix` | `run += xs[i]; ps[i] = run`, 100,000 ints, 4,000 times |
| `stencil` | five-point stencil over a flat 512×512 float grid, `i = y * w + x` then `g[i - 1]`, `g[i + w]`…, 400 times |
| `kmer` | 8-mer counts over a 1,000,000-byte sequence, `counts[code] += 1`, 40 times |
| `mix4` | `out[i] = a[i] * 1.5 + b[i] * 0.5 - c[i] * 0.25 + d[i] * 0.125` in a function taking `out: mut [float]` and four arrays, 4,096 elements, 40,000 calls |
| `givens4` | four chained Givens rotations per pass over five contiguous rows of a 1024×1024 row-major `[float]`, 400 sweeps (the QL eigenvector update with eigenvectors as rows) |
| `tql2` | dense symmetric eigensolver, n = 512: Householder tridiagonalization, then QL with implicit shifts accumulating Givens rotations into a row-major `[float]` (`z[k * n + i + 1] = s * z[k * n + i] + c * f`); checks ‖Av − λv‖ and orthonormality of sampled eigenvectors |
| `eigrow` | the same solver with row-oriented loops: the Householder back-transform a row at a time over a work vector, eigenvectors kept as rows so each rotation walks two contiguous rows (the shape of the user's blocked solver); same arithmetic, same output as `tql2` |

`bench/loops/run.py` builds each with GCC 13.3 and Clang 18.1 (Fastc
release builds with `CC=gcc` and `CC=clang`; Rust 1.97), then runs every
binary once per round, in a shuffled order, for 15 or more rounds, and
reports the median, minimum, maximum and interquartile range. `--before`
adds a second Fastc compiler to the same rounds.

**Noise.** The machine has 4 vCPUs shared with other work: the load
average was 9–15 during the measurements, runs of one binary vary by
up to 2×–5× at the maximum, and the interquartile range is 5–25% of the
median (up to 47% in one row). Medians of interleaved rounds are
comparable with one another; differences under about 15% are not
claimed.

### Baseline (main at 947ddd3, 15 rounds, seconds)

| Kernel | Fastc gcc | Fastc clang | C gcc -O2 | C clang -O2 | Rust -O |
|---|---|---|---|---|---|
| sum_int | 0.113 | 0.112 | 0.111 | 0.042 | 0.040 |
| sum_float | 0.216 | 0.218 | 0.216 | 0.216 | 0.216 |
| dot | 0.229 | 0.227 | 0.231 | 0.247 | 0.230 |
| prefix | 0.192 | 0.173 | 0.131 | 0.135 | 0.139 |
| stencil | 0.117 | 0.188 | 0.077 | 0.084 | 0.084 |
| kmer | 0.183 | 0.255 | 0.105 | 0.173 | 0.222 |

### What costs, from the generated C and `fastc explain resources`

- **No retains, releases or snapshots in any hot loop.** `explain
  resources` lists only the copy-if-shared checks before the loops and
  the releases at the end of `main`; O2–O4 already leave nothing per
  iteration.
- **`sum_int`, `sum_float`, `dot`, `prefix` already lose their bounds
  checks**: `for i in 0..xs.count()` with `xs[i]` is ADR 0012's copy
  without checks, and `ps[i] = run` NB-D's.
- **`sum_int`: the overflow check.** Each `s += xs[i]` is
  `__builtin_add_overflow` and a branch to the panic, a loop-carried
  dependency that keeps both compilers from vectorizing. Rust in release
  doesn't check overflow; clang vectorizes the C and Rust (2.8× faster);
  GCC at -O2 does not vectorize the C either.
- **`sum_float`, `dot`: parity.** Float addition can't be reassociated
  without `-ffast-math`, so every version is bound by the addition's
  latency.
- **`prefix`: the overflow check** again, on a chain that is sequential
  anyway (each store needs the running sum): 1.3–1.5× C and Rust.
- **`stencil`: bounds checks.** The indices are `i - 1`, `i + 1`,
  `i - w`, `i + w` and `i`, with `i` a name bound in the body, not the
  loop variable, so ADR 0012 doesn't apply: five checked reads and a
  checked store per point, which also keep GCC and Clang from
  vectorizing (Clang's code is 2.2× the C).
- **`kmer`: a data index.** `counts[code]` is computed from the data;
  its check, the shift's check and the add's check stay. Fastc is
  already faster than Rust here (0.18 s against 0.22 s with GCC), behind
  C by 1.7× with GCC.

## Decision

### 1. Affine indices in a range loop's copy without checks (`FASTC_BOUNDS_AFFINE`)

ADR 0012's copy trusts `xs[i]` where `i` is the loop variable or an
immutable int declared before the loop. It now also trusts an index
that is affine in the loop variable:

```text
index = c * i + k + t1 + t2 + ...
```

- `i` is the loop variable (immutable, as every loop variable is);
- `k` is an int literal; `c` is an int literal (`2 * i`, `i * 3`, `-i`,
  `i - 1`) or an invariant expression (`k * n`, `(k + 1) * w`);
- each `t` is an invariant expression: int literals and ints declared
  before the loop that nothing in the loop assigns (immutable ones, and
  `mut` ones the loop body never assigns or compound-assigns), under
  `+`, `-` and `*` (`y * w`, `w`, `n - 1`); its value is the same on
  every iteration, since the loop can call nothing that could change it;
- an immutable int bound in the body (`i = y * w + x`) stands for its
  value, which is itself affine (only `name = value` bindings, nothing
  bound by a pattern, a lambda or `if let`).

Every node must be of type `int`; anything else (a local the loop
assigns, a read from an array, a division, a remainder, a bit
operation, a call, a product of two expressions that both depend on the
loop variable) leaves the index checked.

The array must be an array declared before the loop that nothing in the
loop pushes to, appends to, pops, truncates, sorts, writes bytes onto
the end of, assigns or replaces (bounds.rs's existing rule), and the
loop must call none of the program's functions, no C function and no
function value. Only the first index of a store (`xs[e] = v`,
`xs[e] += v`) is covered, as NB-D does.

**The guard.** Over the iterations the index moves monotonically, so
its least and greatest values are at the first and last iterations (in
whichever comes first depends on the sign of `c`). Before the loop,
inside the existing single test, the guard computes for each array and
each distinct `(c, terms)`, at both the first and the last value of the
loop variable `v`,

```text
c * v + Σ terms + least k     and     c * v + Σ terms + greatest k
```

with `__builtin_*_overflow` arithmetic (any overflow makes the guard
false), and requires every one of them `>= 0` and `< xs.count()`. With
a variable `c` the guard evaluates `c` too, so it needn't know its
sign. `last` is the
range's end minus 1, or its end for `a..=b`. When the guard fails the
copy with every check runs, which panics at the same index, after the
same output, as before. If the loop runs no iterations, either copy
runs none.

**Index arithmetic.** When every `+`, `-` and `*` written in the index
expression itself is affine in the loop variable (not counting the
arithmetic of a name bound in the body, which keeps its checks), the
guard also evaluates each such node at both ends of the loop with
checked arithmetic. A node's value is linear in the loop variable, so
if it fits in 64 bits at both ends it fits on every iteration: the copy
without checks computes those nodes without the overflow check
(`FC_PROVEN_OP`, which in a release build adds or multiplies in
unsigned arithmetic, so even a wrong proof is never C undefined
behaviour). If any node would overflow the guard fails and the copy
with every check panics at the same operation, operands and line.
Otherwise the body computes the index with its overflow checks and only
the `fc_idx` call is left out. Generated C reads the invariant
ints before the loop only inside the guard, in a GNU statement
expression, so nothing is evaluated with undefined behaviour and no
temporary outlives the test.

### 2. Integer sums checked once per block (`FASTC_OVERFLOW_BLOCKS`)

In the copy without checks, a body made only of `s += xs[i]` statements
(each `s` a mutable `int` declared before the loop, `i` the loop
variable, each read already proven in bounds, `xs` an `[int]`, `a..b`
not `a..=b`, at most 64 additions to one sum per iteration, and `s` not
a counter ADR 0012 or the existing bounded reduction already handles)
runs in blocks:

1. A block is at most 1024 / P iterations, P the most additions any
   sum gets per iteration rounded up to a power of two, so a sum gets
   at most 1024 additions per block.
2. A first pass adds each element into a copy of each sum in wrapping
   (unsigned) arithmetic and ORs `x + 2^52` of every element into one
   word. Every element lies in [-2^52, 2^52) exactly when that word is
   below 2^53.
3. If it is, and each sum `s` lies in [INT64_MIN + n·2^52, INT64_MAX −
   n·2^52], `n` its additions in the block, then every partial sum lies
   within n·2^52 of `s` and none overflowed: the wrapped totals are the
   exact ones and are kept.
4. Otherwise nothing is kept and the block runs again as the copy
   without checks would, every addition checked: the first overflow
   panics with the same message, operands and line as the loop without
   blocks. The first pass's only effects are on its own temporaries,
   and its reads are proven in bounds; the index is the loop variable,
   so computing it can't panic either. Running the block again is
   unobservable.

GCC and Clang vectorize the first pass. Bigger elements, or a sum near
the ends of the range, take the checked path and stay correct.

### 3. Debug builds verify every check left out

- Every index the copy without checks trusts, the existing plain ones of
  ADR 0012 and NB-D included, goes through `FC_PROVEN(xs, i, …)`: in a
  release build the index itself, in a `--debug` build a check that
  panics with `bounds fact violated (compiler bug): index N was proven in
  bounds (count C)` before the access (so before AddressSanitizer would
  see it).
- Every index operation computed without its overflow check goes
  through `FC_PROVEN_OP`: in a `--debug` build it checks and panics with
  `overflow fact violated (compiler bug): arithmetic proven not to
  overflow overflowed` (worded "index arithmetic" until ADR 0124 used
  the same check for element counters).
- In a `--debug` build the first pass of each block also adds with
  checks into a shadow of each sum; a block that is kept although an
  addition overflowed, or whose kept total differs from the shadow,
  panics with `overflow fact violated (compiler bug): a sum checked once
  per block overflowed`.

### 4. No-alias information, proven at run time (`FASTC_NOALIAS`)

Added after a user's eigensolver work showed GCC versioning loops over
Fastc arrays with a run-time overlap test per pair of accesses and
giving up past `--param vect-max-version-for-alias-checks` (10): loops
writing several arrays while reading four others stayed scalar.

**Where `restrict` would be sound from the language alone, and why it
isn't used that way.** After the copy-on-write before a loop
(`fc_arr_unique`, hoisted for arrays the loop can't share) a written
array has one reference and isn't a slice, and a slice holds a
reference to its root (ADR 0049), so a written root with a live slice
is copied first. ADR 0073 refuses one variable passed to two parameters
when one is `mut`. Reads may overlap freely (two read-only parameters
naming one array, a slice of 64 bytes or more and its root): C allows
`restrict` pointers to overlap where nothing is written through them.
But the count is only a proof as long as every reference is counted,
and borrowed references (O2, `borrow` parameters) are not; a function
parameter's `restrict` would also cover calls made with it. So the
emitter doesn't trust the facts: it tests them, once per loop.

**Decision.** In a range loop's copy without checks (decision 1), when
- every array the loop writes is written only as `xs[e] = v` or `xs[e]
  op= v`, holds ints, fixed-width ints, floats or bools, was made
  unique before the loop (so no store reallocates it), and is otherwise
  only read as `xs[e]` or counted;
- every array the loop names is a local declared before it, and every
  other local it names is a scalar or a string (nothing else could
  reach an array);
- the loop has no call, lambda, pipeline, `if let`, region or `fail`,
  and the function isn't lowered as resumable;

the guard also requires each written array's elements not to overlap
the elements of any other array the loop names (`fc_disjoint`: two
address ranges, compared as integers), and the copy reads and writes
those arrays through `T *restrict` pointers loaded once before the
loop. Every access to a written array in the copy goes through its
pointer, and no array the loop names overlaps one it writes, which is
all C11 6.7.3.1 asks. A loop inside a copy that already has pointers
gets none of its own and uses the outer ones (a second `restrict`
pointer to the same elements, live beside the first, would be undefined
in C); a security review of this ADR found the inner loop declared its
own, which GCC 13 and Clang compiled correctly. When the test fails the
copy with every check runs.

GCC ignores `restrict` on pointers declared in a block (checked with
GCC 13: the loops stayed versioned), Clang honours them. For GCC the
copy's loop also gets `#pragma GCC ivdep` (through `FC_IVDEP`, empty for
other compilers) when, besides the above, every index of a written array
is affine with a nonzero literal step (so one index never names the same
element on two iterations), the loop changes no `mut` parameter (memory
the caller owns), writes no record field, nested array or `mut` record
(whose elements aren't followed), resizes nothing, and holds no inner
loop. GCC takes the pragma only directly before a loop, so for an
inclusive range it goes inside the `if` that skips an empty range
(0.2.11 and 0.2.12 put it before that `if`, which GCC rejected; golden
`loop_inclusive_ivdep`). A written array accessed at
more than one index (structurally distinct expressions: the rows `lo +
k` and `hi + k` of a matrix) also needs the ranges those indices cover
over the loop to be pairwise apart; the guard machinery computes each
range's ends with checked arithmetic, and the loop is emitted twice
behind that test, with the pragma and without it (a loop reading back
what it wrote, `xs[i + 1] = xs[i]`, takes the copy without). `ivdep`
tells GCC that nothing in memory carries from one iteration to the
next; the disjointness test and these conditions make it true.

Debug builds repeat the disjointness test at the top of the copy and
panic with `noalias fact violated (compiler bug): arrays proven not to
overlap overlap`. Overlap never happens in a correct build (the
copy-on-write keeps written arrays apart), so the sabotage mode `all`
leaves out both the test and the copy-on-write before every loop (not
only those with pointers), which makes an alias of a written array
overlap it and can let an alias see a loop's writes; it is for that
test alone.

### 5. Switches

`FASTC_BOUNDS_AFFINE`, `FASTC_OVERFLOW_BLOCKS` and `FASTC_NOALIAS` follow
`docs/optimization-inventory.md`'s rules: unset or `1` on, `0` off, off
in the canonical profile, anything else exits 2, and in research builds
`all` applies the transformation without its proof, for the sabotage
tests only, and is refused under the canonical profile as `1` is
(production builds ignore the variables). All three are part
of the generated-C cache identity.

## What is omitted, and why it is safe

For a reviewer: these are the only checks this ADR removes.

| Check omitted | Where | Proof |
|---|---|---|
| `fc_idx` bounds check on a read `xs[e]` | the copy without checks of a range loop | `e` affine in the loop variable over invariant ints (decision 1); the guard checked `e` at both ends of the loop in `0..xs.count()` with overflow-checked arithmetic; `xs`'s length can't change in the loop (no resize, assignment, or call of any kind) |
| `fc_idx` bounds check on the first index of a store `xs[e] = v`, `xs[e] op= v` | the same | the same |
| the overflow check of each `+`, `-`, `*` written in such an index (`k * n`, `k * n + i`, `+ 1`), when every one of them is affine | the same | each node's value is linear in the loop variable; the guard evaluated every node at the first and last iteration with checked arithmetic, so none overflows on any iteration; release builds compute it in unsigned (wrapping) arithmetic, debug builds verify |
| `fc_add`'s overflow check on `s += xs[i]` | the first pass of a block in that copy | every element in [-2^52, 2^52) and `s` at least n·2^52 from both ends, checked after the pass and before its result is kept; otherwise the block reruns with every check (decision 2) |

Promised to the C compiler (no check is removed, but a false promise
would be undefined behaviour):

| Promise | Where | Proof |
|---|---|---|
| `T *restrict` element pointers for the arrays of a loop that writes arrays | the copy without checks | the guard tested, before the loop, that each written array's elements overlap no other array the loop names; the written arrays are accessed in the copy only through their pointers; their data pointers can't change in the loop (made unique before it, never resized, assigned or passed anywhere); debug builds re-test at the top of the copy (decision 4) |
| `#pragma GCC ivdep` | the same, GCC only | the above, plus: every index of a written array is affine with a nonzero literal step, and a written array's distinct indices cover ranges a run-time test found apart; no `mut` parameter is changed, no record field, nested array or `mut` record is written, nothing is resized and there is no inner loop; so no memory location is touched by two iterations unless only read |

Not omitted: overflow checks on arithmetic outside the index
expression (the value of a name bound in the body, other statements),
or in an index with any non-affine part; the copy-on-write check;
bounds checks on an index computed from data, changed in the loop or
scaled by a value the loop assigns or reads from data, on arrays
resized or reassigned in the loop, in loops with calls, and every check
in the copy with checks.

## Results (interleaved rounds, 21, seconds; "before" is 947ddd3)

| Kernel | before gcc | after gcc | before clang | after clang | C gcc | C clang | Rust |
|---|---|---|---|---|---|---|---|
| sum_int | 0.118 | **0.075** (1.57×) | 0.116 | **0.062** (1.88×) | 0.112 | 0.040 | 0.039 |
| sum_float | 0.224 | 0.217 | 0.220 | 0.220 | 0.215 | 0.229 | 0.216 |
| dot | 0.223 | 0.232 | 0.230 | 0.228 | 0.229 | 0.228 | 0.226 |
| prefix | 0.203 | 0.200 | 0.172 | 0.173 | 0.137 | 0.132 | 0.129 |
| stencil | 0.117 | **0.084** (1.39×) | 0.187 | **0.081** (2.31×) | 0.080 | 0.078 | 0.081 |
| kmer | 0.180 | 0.184 | 0.251 | 0.251 | 0.108 | 0.179 | 0.221 |

- `stencil` now runs as fast as C and Rust under both compilers (within
  the noise).
- `sum_int` is 1.6–1.9× faster and still 1.6–1.9× Rust, which doesn't
  check overflow: the first pass does three vector operations per two
  elements where an unchecked sum does one. It is faster than the C
  under GCC -O2.
- The other kernels are unchanged (their differences are within the
  noise), as expected: nothing here applies to them.

### tql2 (the eigensolver a user compared with Rust)

The user measured at n = 1024 tuned Fastc 0.80 s against Rust 0.71 s
(`-C target-cpu=native` against `FASTC_TARGET_CPU=x86-64-v3`). In the
C of 947ddd3 the rotation loop `for k in 0..n` did, per element, four
`fc_idx` checks and seven checked multiplications and additions for
`k * n + i (+ 1)`: `n` is a variable coefficient and `i` a `mut` local
(the QL sweep's `while` counter), so neither ADR 0012 nor the first
version of decision 1 applied, and the same was true of every
`a[k * n + j]` loop of the tridiagonalization. Now every innermost loop
in `bench/loops/tql2.fc` runs its copy without checks; the rotation
loop's body is the loads, stores and four multiplications.

Instructions retired (callgrind, n = 512, one run, GCC builds,
deterministic so free of the machine's noise):

| Build | Instructions |
|---|---|
| Rust `-O` | 1.93 × 10⁹ |
| Fastc 947ddd3 | 5.75 × 10⁹ |
| Fastc after | 2.56 × 10⁹ (2.2× fewer) |

Wall time, n = 512, 21 interleaved rounds (load average 12–23 on 4
vCPUs, so medians differ by up to 20% between sessions; minimums in
brackets):

| Target | before gcc | after gcc | before clang | after clang | Rust |
|---|---|---|---|---|---|
| portable / `rustc -O` | 0.893 (0.730) | **0.778** (0.559) | 0.817 (0.735) | **0.804** (0.611) | 0.840 (0.716) |
| `x86-64-v3` / `-C target-cpu=native` | 1.031 (0.747) | **0.902** (0.628) | 0.913 (0.740) | 0.930 (0.812) | 1.052 (0.807) |

After the change Fastc is at least level with Rust on this kernel
under both targets, within the noise; before it, Fastc's minimums were
level with Rust's medians at best. The remaining instructions (1.33×
Rust's) are outside the rotation loop: float comparisons' NaN handling,
the `while` loops' checked counters and the checked `i * n + l` style
arithmetic outside innermost loops.

The other candidates:

- **`-ffp-contract=off`:** Rust never fuses a multiply and an add unless
  the program calls `mul_add`, so both compute the same roundings; the
  outputs agree to the printed digits.
- **Aliasing / `restrict`:** the rotation loop writes and reads only
  `z`, so there's no pair to disambiguate; GCC keeps `z`'s data pointer
  in a register already (C's type-based aliasing: a `double` store can't
  change the array header). Decision 4 gives the loop a `restrict`
  pointer but not `ivdep` (two index forms of `z`), and no measurable
  change (below).
- **`target-cpu=native`:** Fastc has no `native` target
  (`FASTC_TARGET_CPU` accepts portable and x86-64-v2/v3/v4, see
  `docs/numerical-semantics.md`);
  `x86-64-v3` is the closest. The loop is a strided column walk that
  neither compiler vectorizes, so the target matters little here.

### No-alias information (decision 4)

`mix4` (one write, four reads, 4,096 elements, 40,000 calls; 21 rounds,
seconds, load average about 20; "noalias off" is the same compiler with
`FASTC_NOALIAS=0`, in the same rounds):

| Kernel | noalias off gcc | on gcc | off clang | on clang | C gcc -O2 | C clang -O2 | Rust |
|---|---|---|---|---|---|---|---|
| mix4 | 0.092 | 0.092 | 0.093 | 0.091 | 0.143 | 0.095 | 0.096 |
| tql2 | 0.899 | 0.876 | 0.941 | 0.945 | — | — | 0.934 |

No change: with four overlap tests GCC already versions and vectorizes
`mix4` (the C at `-O2` is slower because GCC's `-O2` cost model refuses
to version; Fastc builds at `-O3`), and tql2's loops have no pair to
test. The limit bites with more pairs. A variant with three written and
four read arrays in one loop (15 pairs; compiled from the generated C
with Fastc's flags, scratch files, not in `bench/loops`):

| Build (GCC unless named) | median s | min |
|---|---|---|
| `FASTC_NOALIAS=0` | 0.405 | 0.358 |
| `FASTC_NOALIAS=0` + `--param vect-max-version-for-alias-checks=30` | 0.221 | 0.195 |
| `FASTC_NOALIAS=1` | 0.231 | 0.207 |
| `FASTC_NOALIAS=0`, Clang | 0.235 | 0.210 |
| `FASTC_NOALIAS=1`, Clang | 0.229 | 0.195 |
| Rust `-O` | 0.171 | 0.145 |

GCC's vectorizer reports "loop versioned for vectorization because of
possible aliasing" with 15 checks off, nothing with decision 4 on: the
loop vectorizes 1.75× faster. Raising the parameter is as fast in this
case and is one flag, but it keeps a run-time test per pair at every
loop entry, still has a ceiling, and changes the C compiler invocation
for every program (also a section 8 path); decision 4 tests once per
written array and pair, needs no flag and also covers Clang's
thresholds. It isn't done here; it remains a possible addition for
loops decision 4 doesn't cover. Rust is still 1.3–1.4× faster on this
variant; that gap wasn't investigated further. `x86-64-v3` builds of
the same C ran slower than the portable ones on this shared machine
(0.31 s with decision 4 or the parameter), so the user's `x86-64-v4`
comparison wasn't reproduced.

### Against hand-written C (quiet machine)

The machine was restarted midway; these rounds ran with a load average
of about 1 on the 4 vCPUs, so they are the most reliable numbers here.
`before` is 947ddd3 in the first table and this branch with
`FASTC_NOALIAS=0` in the others. Medians of 15 or 21 shuffled
alternating rounds, seconds; IQR 1–8% except `stencil` (20–27%),
`tql2` (11–20%) and `eigrow` (8–10%).

Default builds (C `-O2`, `rustc -O`, Fastc's release build: `-O3`,
portable target):

| Kernel | before gcc | Fastc gcc | before clang | Fastc clang | C gcc | C clang | Rust |
|---|---|---|---|---|---|---|---|
| sum_int | 0.110 | 0.070 | 0.110 | 0.059 | 0.110 | 0.039 | 0.039 |
| sum_float | 0.212 | 0.213 | 0.212 | 0.212 | 0.213 | 0.213 | 0.213 |
| dot | 0.217 | 0.220 | 0.220 | 0.220 | 0.217 | 0.220 | 0.219 |
| prefix | 0.190 | 0.147 | 0.164 | 0.146 | 0.126 | 0.119 | 0.126 |
| stencil | 0.114 | 0.079 | 0.178 | 0.077 | 0.073 | 0.076 | 0.081 |
| kmer | 0.177 | 0.176 | 0.243 | 0.246 | 0.103 | 0.171 | 0.218 |
| mix4 | 0.069 | 0.070 | 0.068 | 0.068 | 0.110 | 0.072 | 0.071 |
| givens4 | 0.330 | 0.149 | 0.148 | 0.153 | 0.171 | 0.166 | 0.162 |
| tql2 | 0.763 | 0.658 | 0.720 | 0.659 | 0.674 | 0.706 | 0.703 |

C at Fastc's level (`-O3`), portable target:

| Kernel | noalias off gcc | Fastc gcc | off clang | Fastc clang | C gcc -O3 | C clang -O3 | Rust |
|---|---|---|---|---|---|---|---|
| mix4 | 0.070 | 0.070 | 0.068 | 0.068 | 0.070 | 0.071 | 0.070 |
| givens4 | 0.149 | **0.147** | 0.155 | 0.153 | 0.174 | 0.158 | 0.162 |
| tql2 | 0.694 | **0.646** | 0.716 | 0.688 | 0.701 | 0.707 | 0.715 |
| eigrow | 0.109 | 0.107 | 0.102 | 0.102 | 0.103 | 0.101 | 0.104 |

`x86-64-v3` everywhere (`FASTC_TARGET_CPU=x86-64-v3`, C `-O3
-march=x86-64-v3`, `rustc -O -C target-cpu=x86-64-v3`):

| Kernel | noalias off gcc | Fastc gcc | off clang | Fastc clang | C gcc | C clang | Rust |
|---|---|---|---|---|---|---|---|
| givens4 | 0.143 | 0.146 | 0.144 | **0.140** | 0.161 | 0.144 | 0.155 |
| tql2 | 0.676 | 0.702 | 0.738 | 0.713 | 0.728 | 0.731 | 0.713 |
| eigrow | 0.095 | 0.092 | 0.086 | **0.089** | 0.097 | 0.095 | 0.098 |

- Fastc is now at or ahead of hand-written C with `restrict` and of
  Rust on the eigensolver kernels: `givens4` 5–15% ahead of C and Rust,
  `tql2` and `eigrow` level (differences within the IQR), and ahead of
  C at `-O2`, which is C's and Rust's default level, because Fastc's
  release build is `-O3`.
- `sum_int` (overflow checked) is still 1.5–1.8× Clang's C and Rust,
  which don't check; `prefix` 1.15–1.2× C; `kmer` 1.7× GCC's C and
  1.4× Clang's (its data-dependent index keeps three checks). These are
  the remaining gaps.
- Decision 4 shows no change on these kernels (nothing in them exceeds
  GCC's 10 overlap tests; the 15-pair variant above is where it pays).

Instructions retired (callgrind, one run, GCC `-O3` unless noted), the
measure least disturbed by noise:

| Kernel | Fastc | C | Rust |
|---|---|---|---|
| tql2 | 2.56 × 10⁹ (2.48 with C's inlining) | 2.44 × 10⁹ | 1.93 × 10⁹ |
| tql2, Clang | 1.85 × 10⁹ | 1.81 × 10⁹ | (LLVM, 1.93) |
| eigrow | 1.56 × 10⁹ | 1.42 × 10⁹ | 1.40 × 10⁹ |

What the remaining instructions are, comparing the generated C loop by
loop with the hand C (`eigrow`, GCC, functions kept apart: Fastc's QL
731 M against C's about 673 M, tridiagonalization 739 M against 663 M):

- **No leftover bounds checks, overflow checks, length reloads or
  reference counting in any hot loop.** Every innermost loop runs its
  copy without checks, reads `data` once into a pointer, and does no
  retain or release; GCC folds most of the guard's checked arithmetic
  (9 overflow branches left in all of `tqli`).
- **A reload between two rows.** In `z[hi + k] = s * z[lo + k] + c * f;
  z[lo + k] = c * z[lo + k] - s * f` GCC reloads `z[lo + k]` after the
  store to `z[hi + k]`: `ivdep` covers other iterations, not the same
  one, and GCC ignores the block-scope `restrict` pointers that would
  separate the rows (it honours `restrict` only on parameters). The C
  passes the rows as two `restrict` parameters: one load fewer per two
  elements. Emitting such loops as static functions with `restrict`
  parameters, or one `restrict` pointer per row-disjoint index, is the
  next step; not done here.
- **The guard per loop entry**, which matters for short loops (the
  tridiagonalization's average trip count is n/4).
- **Index arithmetic in unsigned wrapping form.** Computing proven
  index arithmetic in signed C arithmetic instead (so a proof that was
  wrong would be undefined behaviour rather than a wrong value, still
  caught by debug builds) saves 1.5% of `eigrow`'s instructions; kept
  unsigned.

Compiler flags (portable target, generated C of `tql2` and `givens4`
built by hand, 11 alternating rounds, load average about 25 at the
time, so only large effects would show): `-fno-math-errno` (sqrt is
inlined either way; the errno call only runs for negative input),
`-fno-plt -fno-semantic-interposition`, `-flto` (runtime and program)
and `-fno-pie` all landed within the noise of the release flags
(medians 0.76–0.82 s for `tql2`, 0.173–0.183 s for `givens4`), so the
release flags are unchanged. `-fno-trapping-math` was not tried. Fastc's
release level is already `-O3`, ahead of C's and Rust's default `-O2`.

## Rejected alternatives

- **A min/max pre-pass.** Taking each block's minimum and maximum, then
  checking `s + n·max` and `s + n·min`, needs 64-bit compares that the
  portable x86-64 target (SSE2) lacks: measured 1.7× slower than the
  checked loop with GCC and 2.3× with Clang. With `x86-64-v3` it won
  only with Clang. The OR of `x + 2^52` uses an add and an OR, which
  SSE2 has.
- **One overflow flag ORed over the loop, tested at the end.** It finds
  that some addition overflowed but not which one, and after the first
  overflow the later values are wrong: to panic at the right addition
  the block must run again anyway, which is decision 2 with a test that
  doesn't vectorize (each step's overflow depends on the previous sum).
- **Wrapping or 128-bit sums.** Wrapping changes the language's
  semantics (ADR 0009); a 128-bit accumulator tested once at the end
  misses an overflow that comes back into range.
- **`__builtin_assume`.** Where the backend proves a range it removes
  the check; nothing to assume. (`restrict` is decision 4: NB-D
  measured it with no effect on its kernels, where no loop exceeded
  GCC's limit.)
- **`restrict` on `mut` array parameters from the language rules
  alone**, with an overlap assertion at function entry in debug builds:
  sound only if every reference is counted, which borrowed references
  aren't, and it would cover calls in the function too; decision 4
  tests at run time at each loop instead, which costs one comparison
  per pair per loop entry.
- **Trusting an index read from data with a mask (`code & mask`).** It
  would need the mask's value against the array's count in the guard;
  `kmer` is already ahead of Rust, so it isn't done here.

## Limitations

- `prefix` keeps its per-addition check: its body stores every partial
  sum, so a block can't be rerun without reading back what the first
  pass wrote. It stays 1.3–1.5× C and Rust.
- An int dot product (`s += a[i] * b[i]`), sums of an affine index
  (`s += xs[2 * i + 1]`) and `a..=b` loops get no blocks.
- Only innermost range loops are versioned: index arithmetic in an outer
  loop or a `while` loop keeps its checks, and gets no `restrict`.
- Decision 4 doesn't apply to arrays reached through records or nested
  arrays (`m[i][j]`, `r.xs[i]`), loops with calls, or resumable
  functions; `ivdep` needs a single literal-step index per written
  array.
- The tql2 and eigrow numbers are at n = 512, not the user's 1024;
  `givens4` runs at 1024. The user's blocked solver (64-wide blocks, two
  reflections per pass) wasn't available; `eigrow` reconstructs its loop
  shapes, not its blocking. The eigenvalues-only variant was not
  measured separately, nor `x86-64-v4` (not available to compare on
  this machine's measurements).
- `__builtin_assume_aligned` was not added: the runtime's allocator
  alignment of array data isn't documented as a guarantee, and GCC's
  loops above run with unaligned loads at no measured cost.
- Measured on x86-64 only, at Fastc's portable default target; AArch64
  CI runs the tests, not the measurements.
- `fastc explain resources` doesn't report either transformation; it
  reports retains, releases and copies, which they don't change.

## Tests

- `tests/golden/affine_bounds.fc`: each affine form (offset, reverse,
  stride, a let-bound 2-D index, an inclusive decreasing loop) gives the
  expected output, and a loop over a longer array's count panics at the
  first index past the end, after the same output.
- `tests/golden/sum_blocks.fc`: exact sums of small elements, of
  elements past 2^52 (the checked path), of two sums with three
  additions per iteration, and an overflow at the 4,096th addition, in
  the fourth block, panicking with the operands and line of the checked
  loop.
- `tests/golden/noalias_loops.fc`: a write with four reads, an alias
  and a slice of the written array (each keeping its elements), a loop
  reading back what it wrote, one element written every iteration, and
  a write past the end panicking as without the pointers.
- `tests/golden/column_rotation.fc`: tql2's column rotation (`k * n +
  i`, with `i` a `mut` variable the loop doesn't assign) and a matrix
  shorter than `n * n`, which fails the guard and panics at the first
  index past the end.
- `crates/cli/tests/loop_facts.rs`: the same output, stderr and exit
  status with the switches unset, `1` and `0`, in debug and release
  builds (`store_bounds.fc`, `hoisting.fc`, `column_rotation.fc` and
  `noalias_loops.fc` too); `restrict` with `ivdep` for independent
  writes, `ivdep` only behind the apart test for two rows of one array
  and for a loop reading back what it wrote, `restrict` without `ivdep`
  for a loop writing one element or changing a `mut` parameter, neither for
  a loop that writes nothing, uses the written array otherwise, resizes
  it or calls a function; the elision applies to offset, let-bound, invariant-offset,
  reverse, stride, `i * w` and column-walk indices (with their index
  arithmetic unchecked), and to a loop over another array's count only
  behind that array's length; it never applies to an array pushed to,
  popped or reassigned in the loop, an index read from data, an index
  changed in the loop, `i * i`, a product with a value read from data,
  a multiplier or offset the loop assigns, or a loop calling a function;
  the canonical profile and `0` emit neither; an invalid value exits 2;
  index arithmetic that overflows on the last iteration panics with the
  same message in debug and release builds; and with `all` a `--debug`
  build reports the wrong bounds fact (a read and a store), the wrong
  index-arithmetic fact, the wrong overflow fact, an overlap of a
  written array with its alias and two meeting indices given `ivdep` as
  compiler bugs,
  with no sanitizer report, where the proven build panics as the
  language says.
