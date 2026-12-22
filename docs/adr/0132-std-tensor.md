# ADR 0132: std.tensor: n-dimensional arrays with checked shapes and one result on every machine

- **Status:** Proposed 2026-12-22. Nothing here is implemented. This is
  the detailed design that ADR 0064 asks for when its slices 3 (dense
  storage and views) and 5 (kernels) start. It refines ADR 0064 §3 and
  §5 and changes them only where it says so (section 12).
- **Date:** 2026-12-22
- **Builds on:**
  - ADR 0064 (numeric foundations: the order of the slices, `std.tensor`
    in outline, strict kernels, `std.blas`, how results are compared);
  - the [numerical semantics contract](../numerical-semantics.md) and the
    [numerical computation roadmap](../numerical-computation-roadmap.md)
    (NC2, NC4, NC5);
  - ADR 0049 (array slices as views), ADR 0058 and ADR 0119 (generics
    and interfaces), ADR 0062 (`= builtin` and the registry);
  - ADR 0067 (ownership facts: O2 borrowed reads, O3 moves at the last
    use, O4 reuse in place), ADR 0059 (RI0 counters, RI1 fusion, RI2
    reports);
  - ADR 0117 (std.par: one result at any thread count), ADR 0120
    (operators for user types), ADR 0110 (arrays for numeric code),
    ADR 0124 (loop nests);
  - ADR 0131 (dependencies: kernels are Fastc's own, BLAS optional);
  - the [resource exhaustion contract](../resource-exhaustion-contract.md).

## Context

Fastc can already hold numbers well. `[float]` and the sized-integer
arrays are packed, copy-on-write values. O4 reuses a unique buffer in
place (`xs = xs.map(f)`). RI1 runs a pipeline as one loop. std.par maps
and reduces on many threads with the same bits at every thread count.

What it can't do is say "this is a 512 × 512 matrix". A program that
multiplies matrices today keeps a flat `[float]` and computes
`i * cols + j` by hand, as `bench/k9_matmul_naive.fc` does. Nothing then
checks that two matrices agree in size, a transpose is a copy, and every
kernel is written again by every program. Helix, NumPy and PyTorch all
have an n-dimensional array type. ADR 0064 accepted that Fastc gets one
too, as a std module rather than syntax, and left its details to this
ADR.

Some things have changed since ADR 0064 (2026-12-13):

- **Operators on user types exist** (ADR 0120, experimental). ADR 0064
  ruled operators out; it was written while `design.md` §1 still listed
  operator overloading as a non-goal. ADR 0120's rule that an operator
  function can't be generic keeps `Tensor[T]`, a generic type, from
  using it (section 6).
- **Ownership facts O2–O4 are implemented for arrays.** The exits of
  ADR 0064 §4 (one allocation for 1,000 remaps) hold for `[float]`.
  Tensors need the same facts for a record that holds a buffer.
- **std.par P0 and P1 are implemented**, with the summation order ADR
  0064 §5 planned for `tensor.sum` (eight accumulators, blocks of 4,096,
  a fixed pairwise tree). Tensors reuse it instead of defining a second
  one.
- **`f32` is still not implemented** (ADR 0064 slice 2). The checker
  answers `f32` with "use `float`".
- **Contracts are proposed** (ADR 0128). Shapes are a natural
  precondition, so section 11 says how the two would meet.

## Decision

### 1. The type

```fastc
import std.tensor

a = tensor.build([512, 512], (i) => ((i[0] * i[1]) % 100).to_float() * 0.5)
b = tensor.from(values, [512, 512])?      # the [float] buffer taken as it is
c = a.matmul(b)                           # panics if the inner sizes differ
r = c.row(3)                              # a view: no copy
t = c.transpose()                         # a view: strides swapped
total = c.map(x => x * 2.0).sum()         # one loop, no temporary
```

- `Tensor[T]` is a std record, `sealed opaque` (only std.tensor builds
  one or reads its fields). It holds a `[T]` buffer, an offset, a rank,
  and a shape and strides of up to eight dimensions, stored in place. A
  tensor therefore costs one allocation, its buffer, and none for its
  shape.
- **Element types** are the binary number types: `int`, `float`, the
  sized integers, `byte`, and `f32` once it exists. The constraint is a
  compiler-declared interface, `Number`, satisfied by exactly those
  types, as `Data` is satisfied by the compiler's rules (ADR 0058 §3).
  So `Tensor[str]` is refused at the type, and so is `Tensor[decimal]`:
  exact decimals belong to frames and to std.decimal's own functions
  (ADR 0086). `Number` implies `Eq`, `Show`, `Add`, `Sub` and `Mul`,
  since every number has them (ADR 0120 §4). Generic code over tensors
  is therefore written with ADR 0120's constraints:
  `fn norm2[T: Number](v: Tensor[T]) -> T`.
- **The rank is a run-time value, checked.** A static rank or shape in
  the type (`Tensor[float, 2]`) needs const generics, which Fastc
  doesn't have and which no accepted ADR proposes. A rank or shape
  mismatch is found when the operation runs, with both shapes in the
  message, as array bounds are. Section 11 describes how contracts
  could prove shapes at compile time later without changing the type.
- **Value semantics are the array's.** Every tensor behaves as if it
  were its own copy:
  - a view shares the buffer and keeps it alive, as ADR 0049's slices
    do;
  - a change to a shared buffer copies it first (`fc_arr_unique`);
  - one tensor can't change another, so there are no aliasing writes and
    no lifetimes to annotate.
- **Layout:** row-major and contiguous when built. A view may have any
  strides, including 0 along a broadcast axis (section 4). `is_contiguous()`
  says which. A kernel that needs contiguous input copies a strided view
  once, and `fastc explain resources` reports the copy (RI2).

### 2. Making tensors, and getting the numbers back out

| Function | Gives | Allocation |
|---|---|---|
| `tensor.from(xs, shape)` | `xs`'s buffer seen with `shape`; fails `ShapeError` if the sizes disagree | none: the buffer is shared, and copied only if either side changes it |
| `tensor.build(shape, f)` | `f(index)` at each index, in row-major order | one |
| `tensor.full(shape, v)`, `tensor.zeros[T](shape)` | every element `v`, or zero | one |
| `tensor.identity[T](n)` | the n × n identity matrix | one |
| `tensor.range[T](n)` | `[0, 1, …, n-1]` as rank 1 | one |
| `t.to_array()` | the elements in row-major order, as `[T]` | none if `t` is contiguous and owns its whole buffer; else one |
| `t.copy()` | a contiguous, unshared copy | one |

- `build`'s function receives the index as an `[int]` of length rank.
  The overloads `build_1`, `build_2` and `build_3` take `(i)`, `(i, j)`
  and `(i, j, k)` as separate `int` parameters, for code that reads
  better that way. RI1 makes either form a nested loop with no index
  array per element; the exit checks count that with RI0.
- Every product of sizes and strides is computed before anything is
  allocated, and checked with `fc_mul_size`'s rule. Going past the cap
  is the existing clean panic of the resource exhaustion contract.
  Dimensions of size zero are valid everywhere, and a rank-0 tensor
  holds one element.
- JSON (ADR 0056): a `Tensor[T]` field encodes as nested arrays and
  decodes from them, refusing ragged input with the path of the first
  row of the wrong length. `t.show()` prints nested brackets, and
  shortens tensors of more than 1,000 elements with `…`, as NumPy does.
  `==` is true when shapes and every element are equal. As for `float`,
  a NaN element makes two tensors unequal.

### 3. Reading and writing elements

- `t.at(i, j)` reads one element; it is overloaded for ranks 1 to 4, and
  `t.at_index(idx: [int])` serves any rank. An index outside the shape
  panics with the index and the shape.
- `t = t.set(i, j, v)` writes one element: a value in, a value out, as
  `with` is for records. With O4 extended to tensors (section 9), a
  unique buffer is written in place, so a loop of `set` calls makes no
  allocation. This is why `set` ships with section 9 and not before, as
  ADR 0064 §3 decided.
- **No indexing syntax** (`t[i, j]`). ADR 0064 asked for a measurement
  first: slice T2's exit compares the C of an `at`/`set` loop with the
  C of the same loop over a flat `[float]` with `xs[i * n + j]`. Only a
  measured difference would justify syntax, in its own ADR.

### 4. Views

Each of these returns a tensor that shares the buffer. None of them
copies or allocates.

| View | Meaning |
|---|---|
| `t.row(i)`, `t.column(j)` | one row or column of a matrix (rank 2 only) |
| `t.slice(axis, a..b)` | the elements from `a` to `b` along one axis |
| `t.select(axis, i)` | one position along an axis, removing it (rank − 1) |
| `t.transpose()` | a matrix's axes swapped |
| `t.permute([2, 0, 1])` | the axes in the given order; refused unless it is a permutation |
| `t.reshape(shape)` | the same elements with another shape; a view if `t` is contiguous, otherwise a copy, which RI2 reports |
| `t.broadcast_to(shape)` | `t` repeated along axes of size 1, with stride 0 |
| `t.flatten()` | rank 1; a view if contiguous, as `reshape` |

**Broadcasting is explicit.** `a.add(b)` requires equal shapes. To add a
row vector to every row of a matrix, a program writes
`m.add(v.broadcast_to(m.shape()))`. NumPy and PyTorch broadcast
implicitly, so a mistaken shape gives a result of the wrong shape
instead of an error. Fastc refuses implicit conversions everywhere else
(`int` and `float` don't mix), and keeps that rule here. A broadcast
view is read-only in effect: `set` on it copies the buffer first, as on
any shared tensor, so the repetition can never be written through.

### 5. Element-wise operations and reductions

- `t.map(f)` and `a.zip_with(b, f)` (equal shapes) give a new contiguous
  tensor. RI1's fusion covers chains of them followed by one reduction,
  so `a.map(f).zip_with(b, g).sum()` is one loop with no temporary
  tensor (ADR 0064 §4's exit).
- Named element-wise functions: `add`, `sub`, `mul`, `div` (between
  tensors of equal shape); `add_scalar`, `mul_by`, and the others with a
  scalar on the right (ADR 0120 §2's name `mul_by`); `abs`, `sqrt`,
  `exp`, `log`, `min_each`, `max_each`, `clamp`. A shape mismatch
  panics with both shapes. The `try_` forms (`try_add`, `try_matmul`, …)
  fail with `ShapeError` instead, for shapes that come from input,
  following the `try_` convention of ADR 0086 Revision 2.
- **Reductions:** `sum`, `mean`, `min`, `max`, `argmin`, `argmax`, `dot`
  and `norm`. Each takes the whole tensor or `axis: k`, which gives a
  tensor of rank − 1.
  - **Float sums have std.par's order** (ADR 0117 §3.3, the same as
    ADR 0064 §5): eight interleaved accumulators within blocks of 4,096
    elements, combined in a fixed pairwise tree. So `t.sum()`,
    `par.sum(t.to_array())` and `t.sum(threads: 8)` give the same bits,
    and a tensor of float gives the same total on every CPU and at
    every thread count.
  - **Integer sums are exact or panic**, in 128-bit partials, as
    `par.sum` does.
  - `min`, `max` and `argmax` panic on NaN, as ordered comparison does
    (`numerical-semantics.md`). `argmax` takes the lowest index among
    equal values.
  - `mean` over zero elements panics ("the mean of no values"); `sum`
    over zero elements is 0.

### 6. Operators

`a + b` on two tensors is what numeric code wants to write. ADR 0120
allows it only through a non-generic `fn add(a: T, b: T) -> T`, and
`Tensor[T]` is generic. This ADR proposes one amendment to ADR 0120 §1:

> An operator function may be generic when its type parameters are the
> type's own, in order, with the constraints the type declares and the
> operator's constraint on the element (`fn add[T: Number](a: Tensor[T],
> b: Tensor[T]) -> Tensor[T]`). Each copy of the type then has the
> operator, and a copy whose element lacks the constraint doesn't.

The amendment keeps ADR 0120's rules: one type on both sides (so
`t * 2.0` stays refused, with help naming `t.mul_by(2.0)`), the function
in the type's module, and no failing operator in a compound assignment.
Tensor operators panic on a shape mismatch, as `add` does (section 5),
so `a + b` needs no `?`.

Until the amendment is accepted, the named functions are the API, and
nothing in the rest of this ADR depends on it.

### 7. Linear algebra, strict by default

As ADR 0064 §5 decided, unchanged in substance:

- `a.matmul(b)` for matrices (and `gemv` for a matrix and a vector)
  computes each output element as the sum over k in increasing order,
  multiply then add, with no contraction. The kernel is tiled in i, j
  and k and vectorized across j, so each lane keeps its own k order.
  Results are bit-identical on every ISA, at every tile size and every
  thread count.
- `tensor.solve(a, b)` uses LU with partial pivoting. `tensor.lstsq(a, b)`
  uses Householder QR, never the normal equations (Helix's 0 correct
  digits on NIST's Filip, `helix-lessons.md` §5). Both fail with
  `Singular` when a pivot is exactly zero, and report
  `rcond`, an estimate of the reciprocal condition number, in their
  result, so a caller can refuse an ill-conditioned answer.
- `tensor.inverse(a)` exists, and its documentation says to use `solve`
  instead.

**`std.blas`, optional (ADR 0131 §2).** A separate module whose C shim
calls `cblas_dgemm` and `cblas_sgemm` from the system's BLAS, linked
only when imported, as std.sqlite links libsqlite3. Its rules:

- every dimension and leading dimension is checked in Fastc before the
  call, because BLAS checks nothing;
- its contract is BLAS's: any order and contraction, results within an
  error bound but not bit-reproducible;
- the library and its version are printed in every benchmark that uses
  it;
- BLAS is added to `SECURITY.md`'s table when the module ships.

Choosing between `matmul` and `blas.gemm` is the program's choice,
visible in its imports.

### 8. Parallelism

Every kernel and every reduction takes `threads: int? = none`, as std.par
calls do since `8ce55f8d`, and runs on std.par's pool. A kernel splits
its work only along output elements or blocks whose order is fixed
(rows of `matmul`'s output, std.par's summation blocks), so the result
is the same at every thread count. That is the property std.par
already tests with its TSan script and thread-count goldens, and the
tensor goldens repeat it for each kernel.

### 9. No hidden copies: what the ownership facts must cover

A tensor is a record holding a buffer, so ADR 0067's facts have to see
through it. T3 (section 13) extends them, and each of these is an exit
counted by RI0 in the gate:

- **O4, reuse in place:** `t = t.map(f)`, `t = t.set(…)` and
  `c = a.matmul(b)` (with the old `c` dead and of the same shape) write
  into the existing buffer when its count is one. 1,000 remaps of a
  million floats make one allocation in total.
- **O2, borrowed reads:** passing a tensor to a function that only reads
  it adds no retain or release per call.
- **O3, moves at the last use:** `tensor.from(xs, …)` at `xs`'s last use
  takes the buffer without a later copy.
- **Views are counted references**, never raw pointers, so a view that
  outlives its source keeps the buffer alive. The leak tracker checks
  that in the goldens.
- **Regions (O5):** a tensor made inside `region { … }` is freed when the
  region ends, and the checker refuses one escaping it. `.copy()` takes
  one out, as for any value.

### 10. Errors

```fastc
type ShapeError(op: str, left: [int], right: [int])
type Singular(column: int)
```

- `ShapeError` comes from the `try_` functions and from `tensor.from`.
  The panicking forms put the same text in the panic message: `matmul:
  [3, 4] and [5, 2] don't fit: 4 columns against 5 rows`.
- Out-of-range indices, rank mismatches in `at`, and size overflow panic,
  as array bounds and size checks do.

### 11. Contracts and shapes, later

If ADR 0128 (contracts) is accepted, std.tensor's functions declare their
shape rules as `requires` clauses. For example, `matmul` would require
`a.dim(1) == b.dim(0)`. Where the prover establishes them from the
caller's facts, the run-time check is dropped and the check report (ADR
0129) lists it as proved. Where it can't, the check stays. This gives
compile-time shape checking for code whose shapes are known, without
const generics and without changing `Tensor[T]`. It is noted here so that
the first implementation keeps each shape check a single comparison that
a contract can stand for.

### 12. Changes to ADR 0064

- §3: the element constraint `Number` now also implies `Add`, `Sub` and
  `Mul`, which ADR 0120 made available; ADR 0064 left generic arithmetic
  "not decided". `build` takes the shape first and the index as
  `[int]`, with fixed-rank overloads (section 2). Broadcasting is
  explicit (section 4).
- §5: reductions use std.par's order, which is ADR 0064 §5's order as
  ADR 0117 implemented it; `threads:` is added (section 8).
- "Not decided here: operator syntax": section 6 proposes the one
  amendment to ADR 0120 that tensors need.

### 13. Slices

Each slice is experimental when it ships (`std_tensor` in
`docs/capabilities-v1.json`). Each updates, per the language change
contract:

- the agent guide and `fastc docs std.tensor`;
- a recipe (`tensor_basics`, then `linear_regression`);
- the std README, the feature matrix and the roadmap;
- the builtin registry and its copy in the checker port (`known.fc`, as
  AGENTS.md requires for a change to a ported component);
- the editor grammar only if syntax changes, which no slice here plans.

| Slice | Content | Depends on | Exit (deterministic) |
|---|---|---|---|
| T1 | The type, `from`, `build`, `full`, `zeros`, `to_array`, `at`, the views of section 4, `==`, `show`, JSON | `Number` in the checker | goldens for every view and every refusal on `float`, `int` and `i16`; a view changed leaves its source unchanged, and the reverse; size-overflow panics at each product; leak tracker clean with views outliving their source; RI0: one allocation for `build`, zero per view |
| T2 | `set`, `map`, `zip_with`, element-wise functions, reductions with std.par's order | T1 | the C comparison of section 3; `t.sum()` equal in bits to `par.sum` at 1, 2, 4 and 8 threads; NaN and empty-tensor panics |
| T3 | O2, O3 and O4 through tensors; RI1 fusion over tensor chains | T2, ADR 0067 | the four counts of section 9 |
| T4 | `matmul`, `gemv`, `dot`, `solve`, `lstsq`, `inverse` | T3 | ADR 0064 §5's exits unchanged: the k8 anchor against an exact rational oracle at n = 8 to 2048; bit identity across `portable`, `x86-64-v3` and `v4`, GCC and Clang; odd shapes 0, 1, 7, 33, 1023; NIST StRD within one digit of the binary64 ceiling |
| T5 | `std.blas` | T4 | the error bound against an exact product; dimension checks refuse every bad leading dimension before the call |
| T6 | `f32` tensors | ADR 0064 slice 2 | T1–T4's goldens on `f32` |
| T7 | The operator amendment of section 6, if accepted | ADR 0120 amended | `a + b` and `a.add(b)` compile to the same C |

Targets (reported under ADR 0064 §10's rules, never asserted):
single-threaded `matmul` at n = 1024 within 2.5× of single-threaded
OpenBLAS `dgemm`; `blas.gemm` within 5% of the same call from C; a
1,000-step loop of `t = t.map(f)` within 10% of the same loop over
`[float]`.

## Not decided here

- Static ranks or shapes in the type, and const generics.
- Indexing syntax.
- Sparse tensors, complex numbers, `f16` and `bf16`.
- Automatic differentiation (NC6), neural network layers (NC8) and
  accelerators (NC11): later ADRs, building on this type.
- A memory-mapped tensor reader for large files. It waits for ADR 0110's
  A3 (bounded file reading).

## Consequences

- Numeric code gets a checked n-dimensional array with views and strict
  kernels, written in Fastc and in std's C, with no new dependency
  unless it imports `std.blas`.
- A program that doesn't import std.tensor compiles to the same C as
  before.
- A tensor result is the same on every CPU and thread count unless the
  program chose `std.blas`, whose documentation says it isn't.
- Explicit broadcasting and panicking shape checks are stricter than
  NumPy's. They will refuse some programs NumPy accepts, and they find
  shape mistakes at the line that makes them.
- The ownership work of T3 extends O2–O4 from arrays to records holding
  buffers, which every program with such records benefits from, not
  only numeric ones.
