# ADR 0124: Loop nests, masked indices, element counters and outlined loop copies

- Status: Accepted (research switches, on by default)
- Date: 2026-12-19
- Builds on: ADR 0012 (checks hoisted out of loops), ADR 0118 (affine
  indices, overflow blocks, `restrict` behind an overlap test)

## Context

After ADR 0118 the `bench/loops` kernels still trailed hand-written C and
Rust on several kernels (callgrind instruction counts, the first table
below): the k-mer counter by 60% (GCC), the triangular eigensolver loops
(`tql2`, `eigrow`) and the Givens rotations (`givens4`) by 2–12%, the
stencil by 9% under GCC, and the prefix sum by 80% (GCC) and 3× (Clang).
The generated C and its assembly showed five causes:

1. **Checks per inner loop.** In `for k { row = k * n; for j { z[row + j] … } }`
   ADR 0118's guard runs before every inner loop, and the outer body's
   `k * n` stays a checked multiplication: GCC won't unroll-and-jam a
   nest whose outer body can panic.
2. **One huge function.** The copy without checks is emitted inline in
   `main_fn`; register pressure there spilled vector loops' invariants
   (`stencil`, `eigrow`), and GCC ignores block-scope `restrict` (it honours
   it on parameters only).
3. **Rows of one array.** `z[r0 + k]` and `z[r1 + k]` go through one
   pointer, so the compiler must assume they may overlap even after the
   guard proved the two index ranges apart.
4. **Data-dependent indices.** `counts[code]` with `code = (…) & mask`
   kept its bounds check (the index comes from data) and `counts[code] += 1`
   its overflow check.
5. **The overflow path.** `fc_add`'s panic call keeps both operands live,
   so GCC can't add in place: the prefix loop was 9 instructions per
   element where 7 suffice.

## Decision

Seven transformations, each behind a research switch (unset or `1` on,
`0` off, off in the canonical profile, anything else exits 2; production
builds ignore the variables), each in the generated-C cache identity
(`executable_cache.rs`; `FASTC_CHECK_RECOVER` through the C flags).

### 1. Loop nests checked once (`FASTC_LOOP_NEST`, emit_c `nest.rs`)

A range loop over an immutable `k` whose direct children include range
loops (no deeper loops, `while`, array loops or calls) is copied whole
behind one guard when each inner loop's trusted indices (ADR 0012's plain
ones and ADR 0118's affine ones) are affine in the inner variable `j` with
a coefficient that doesn't depend on `k`, and every term is linear in `k`
(literals, `k`, invariant ints, counts of arrays the nest doesn't resize,
immutable ints bound at the top of the outer body to such expressions,
under `+ - *` and negation). Such an index is `c·j + a·k + b`: over the
rectangle `k ∈ [k0, k1]`, `j ∈ [j0(k), j1(k)]` with linear `j0`, `j1` it is
extreme at the four corners. The guard evaluates each index at
`(first, last) × (jlo, jhi) × (kmin, kmax)` with checked arithmetic
(an overflow fails the guard) and requires every value in
`0..xs.count()`; it also evaluates each outer-body `let` (`row = k * n`)
at both ends of `k`, and each `+ - *` node of it, so the copy computes
them without checks (`FC_PROVEN_OP`). Inside the copy, inner loops run
without their own guards. Under `all` the nest guard is dropped (sabotage).
No nest is formed when an inner loop's own copy would trust an array the
outer body declares (`mut row = [0].repeat(n)`): it doesn't exist where
the nest's guard runs, so the nest could only check it at every index,
and the inner loop keeps its own guard and copy instead, as in 0.2.11.
0.2.12 left that rule out and generated C naming the array before its
declaration, which the C compiler rejected (golden `loop_inner_array`,
`loop_shapes.rs`'s `nest_facts_skip_arrays_the_outer_body_declares`).

A nest isn't formed when an inner loop has masked indices or element
counters (decisions 3, 4): its own copy would elide more.

### 2. Loop copies outlined (`FASTC_LOOP_OUTLINE`, `outline.rs`)

The copy without checks of a loop that has `restrict` pointers (ADR 0118
decision 4) and either names two or more arrays, uses per-form pointers
(decision 5), or is a nest copy, becomes a helper
`FC_OUTLINED void fc_loop_N(…)`: scalars by value, scalars the loop
assigns by pointer (copied in and out), `mut` parameters as the caller's
pointers, array headers by value, and the element pointers as `restrict`
parameters. GCC gets `static __attribute__((noinline))`, so the loop's
registers are its own and the parameters' `restrict` is honoured; Clang,
which honours block-scope `restrict` and lost time to the call
(stencil +15%), gets `always_inline`. The body's statements and
expressions must be from a fixed list (arithmetic, comparisons, indexing
of a local array, scalar builtins, `if`, nested range loops): anything
else keeps the copy inline. Not in resumable functions.

### 3. Masked indices (`FASTC_BOUNDS_MASK`, `mask.rs`)

`x & m` with `m >= 0` is in `0..=m` for any `x`. In a range loop with no
loop inside and no call, `xs[c]` is trusted when `xs` is declared before
the loop and not resized or assigned in it, and either the index is
`e & m` or `c` is an int declared before the loop whose every assignment
in the loop is `e & m` (one mask, structurally), with `m` built from
literals and ints the loop doesn't assign. The guard requires
`0 <= m < xs.count()` (checked arithmetic) and, for a variable,
`0 <= c < xs.count()` on entry.

### 4. Element counters (`FASTC_ELEMENT_COUNTERS`, `incr.rs`)

In a range loop over an immutable variable, with no loop inside and no
call, an int array declared before the loop (storage not narrowed) whose
every change is `xs[idx] += k`, `k` a literal in `1..=2^31`, grows by at
most `S·T` per element (`S` the sum of its `k`s, `T` the trip count).
`fc_counts_room` ORs the elements together (a nonnegative element is at
most the OR; a negative one sets its sign bit) and accepts when the OR is
nonnegative and at most `INT64_MAX − S·T`; it scans only when the array is
no longer than `T`, so the pass costs less than the loop. The test is
taken inside the copy without checks and chooses between that copy with
these additions unchecked (`FC_PROVEN_OP(add, …)`) and with them checked,
so a failed test costs no other elision.

The scan reads elements the copy writes, so it must not read them through
the array while a `restrict` pointer to them is live (C11 6.7.3.1); a
compiler may otherwise keep a stale scan, and Clang did, which let an
addition overflow unreported in a release build. The test is therefore
taken before the copy's own `restrict` pointers are declared (an outlined
copy receives its result as a parameter). In a copy nested in one whose
pointer already reaches the array, the scan reads through that pointer
(`fc_counts_room_at`), and an array split into several form pointers
(section 5) keeps its checks. A nest's test (section 1) likewise takes the
value of a binding made inside the outer loop, which doesn't exist yet
where the test runs. `loop_shapes.rs` runs both with GCC and Clang.

### 5. Pointers per index form (`FASTC_FORM_POINTERS`, `noalias.rs`)

When ADR 0118's run-time test found a written array's distinct index
forms apart (the rows of a matrix), each form gets its own `restrict`
pointer to the same elements, and each access uses the pointer of its
form. Every element is reached through exactly one of them while they
are live, which is what C's `restrict` requires. GCC's `-Wrestrict`
(matching arguments only) warns about the call; the generated C turns
that warning off under GCC.

### 6. Overflow operands recovered (`FASTC_CHECK_RECOVER`, `rt.h`, `rt.c`)

`fc_add` and `fc_sub` call a cold `fc_add_overflow(r, b, …)` on overflow
with the wrapped result `r` and one operand; the other is recovered as
`r − b` (wrapping, exact in two's complement), so the message is
unchanged and the hot path needn't keep both operands. Debug builds also
pass the real operand and report a mismatch as a compiler bug. Compiled
as `-DFC_CHECK_RECOVER`.

### 7. If-chain defaults (`FASTC_IF_CHAIN_ELSE`, `ifchain.rs`)

A chain of at least two `if`s whose branches each assign a literal to the
same scalar local gets `else { FC_CHAIN_DEFAULT(v); }` at its end: `v = v`
under GCC, nothing elsewhere. GCC 13 turns such a chain into a lookup table
only when its last `if` has an `else` that assigns too; the `?:` C of the
kernel gets the table. No check is involved.

## What is omitted, and why it is safe

For a reviewer: these are the only checks this ADR removes. Debug builds
verify each (`FC_PROVEN`, `FC_PROVEN_OP`) and report a violation as
`… fact violated (compiler bug)`; `crates/cli/tests/loop_shapes.rs`
shows `all` (no test) caught in debug builds for decisions 1, 3 and 4.

| Check omitted | Where | Proof |
|---|---|---|
| `fc_idx` on an inner loop's trusted index | a nest's copy (decision 1) | the index is `c·j + a·k + b` (linear in `k`, coefficient of `j` independent of `k`), extreme at the corners of the iteration rectangle, all evaluated before the nest with checked arithmetic and found in `0..xs.count()`; no array the nest indexes is resized or assigned in it, and no call runs |
| the overflow checks of an outer-body `let` (`row = k * n`) and of its `+ - *` nodes | the same | each node is linear in `k`, evaluated at both ends of `k` with checked arithmetic |
| `fc_idx` on `xs[e & m]`, `xs[c]` | the copy without checks | `0 <= m < xs.count()` tested; `c` in bounds on entry and after each assignment, and nothing else changes it (no call; `c` not a `mut` parameter) |
| `fc_add`'s overflow check on `xs[idx] += k` | the counters' copy | each element at most the OR of all, which is at most `INT64_MAX − S·T`; each element grows by at most `S` per iteration, only through these additions; the scan reads the elements before the copy's `restrict` pointers exist, or through the enclosing copy's pointer |

Promised to the C compiler:

| Promise | Where | Proof |
|---|---|---|
| `restrict` on helper parameters (decision 2) | outlined copies | the same pointers ADR 0118 decision 4 proves, now parameters; the helper's array headers are used only for debug checks and lengths |
| several `restrict` pointers to one array (decision 5) | copies whose written array has index forms tested apart | each access uses its form's pointer; the forms' ranges were tested disjoint before the loop, so no element is reached through two of them |

Not changed: the copy with every check, every panic message and line
(`FASTC_CHECK_RECOVER` recovers the same operands), and all programs'
output (`loop_shapes.rs` runs the golden programs with every switch on,
off and unset, in debug and release builds).

## Results (callgrind instruction counts, millions)

Methodology: the machine ran other agents' compilers throughout (load
average 8–22), so wall time was unusable (rounds of the same binary
differed by up to 50%). Instruction counts under `valgrind --tool=callgrind`
are independent of load and are the primary measure here; they don't see
branch mispredictions or cache misses. Builds: `fastc build` (release,
`-O3`), C with `-O3 -ffp-contract=off`, `rustc -O`; GCC 13.3, Clang 18.1.
Reproduce with `python3 bench/loops/run.py --callgrind --cflag=-O3`
(and `--fastc` for another compiler); without `--callgrind` it times
interleaved rounds and reports medians and IQRs, for a quiet machine.
"Before" is v0.2.11 (0d13c32f).

| Kernel | Fastc GCC before → after | C GCC | Fastc Clang before → after | C Clang | Rust |
|---|---|---|---|---|---|
| sum_int | 1620.5 → 1620.9 | 1001.6 | 1122.0 → 1122.4 | 461.3 | 461.3 |
| sum_float | 1002.9 → 1002.9 | 1001.8 | 552.8 → 552.8 | 551.3 | 551.4 |
| dot | 1806.0 → 1806.0 | 1803.6 | 1505.5 → 1505.5 | 1442.4 | 1442.6 |
| prefix | 3604.3 → 2804.2 | 2001.8 | 3204.6 → 2804.5 | 1041.4 | 1041.9 |
| stencil | 803.4 → 740.1 | 734.5 | 648.0 → 636.9 | 629.7 | 629.9 |
| kmer | 1033.4 → **490.0** | 641.7 | 793.5 → **558.2** | 560.1 | 524.8 |
| mix4 | 1233.4 → 1233.6 | 1230.9 | 1234.0 → 1233.4 | 1230.9 | 1229.9 |
| givens4 | 2648.5 → 2393.3 | 2359.8 | 2392.3 → 2392.2 | 2307.9 | 2309.0 |
| tql2 | 2477.9 → 2460.5 | 2444.4 | 1852.1 → 1826.4 | 1814.0 | 1933.6 |
| eigrow | 1556.3 → 1439.0 | 1423.7 | 1354.6 → 1325.0 | 1306.1 | 1396.9 |

Where the C and Rust do the same safe work (every kernel's indices are
in bounds; the float kernels check nothing more): Fastc is now within
1.5% of C on stencil, mix4, tql2 and eigrow under both compilers, ahead
of Rust on tql2 and eigrow under Clang, ahead of both on kmer under GCC and level
with C under Clang. The remaining gaps:

- **sum_int, prefix**: the C and Rust add without overflow checks (Rust
  release builds wrap); Fastc must panic on overflow. sum_int's block
  check (ADR 0118) costs two vector operations per element; prefix's
  partial sums are all observable, so each is checked (decision 6 took
  it from 9 to 7 instructions per element under GCC).
- **dot (Clang)**: the C's trip count is the literal 100000, which Clang
  unrolls by five; Fastc's is `a.count()`, unrolled by four (15
  instructions per 4 elements against 18 per 5). Same work, different
  unroll.
- **givens4 (Clang +3.6%, GCC +1.4%)**: register allocation, one extra
  `movapd` per vector iteration in the same loop.
- **kmer (Clang vs Rust)**: Clang compiles both the C and Fastc compare
  chains as branches; Rust's lowering differs. Fastc is level with C.

Evaluated and rejected (no change in instruction counts on any kernel,
both compilers): `-fno-trapping-math`; signed instead of unsigned
arithmetic for proven index operations (`FC_PROVEN_OP` without the
`uint64_t` casts), which would also make a wrong fact undefined behaviour
rather than a wrong value. Hoisting a loop's test out of its enclosing
loop is decision 1.

## Limitations

- Nests of two levels only, rectangular or with linear bounds; an inner
  loop's index whose coefficient of `j` depends on `k` isn't trusted.
- Element counters need literal increments and a trip count at least the
  array's length; histograms over small inputs keep their checks.
- Masks must be invariant expressions of ints; `x % n` isn't treated.
- Outlining refuses bodies with calls, strings, records or pipelines.
- `FC_CHAIN_DEFAULT` helps GCC only.

## Tests

- `crates/cli/tests/loop_shapes.rs`: programs identical with every switch
  on, off and unset (debug and release); each switch's C; where masks and
  counters apply and where not; sabotage (`all`) caught in debug builds.
- `crates/cli/tests/loop_facts.rs` (ADR 0118) runs its `restrict` shape
  test with outlining off and checks the arithmetic fact message.
- Golden programs `histogram_loops` and `nest_loops`, which also cover the
  failing-guard paths (a histogram near the top of the int range, a nest
  whose last outer iteration leaves the array).
- The switches are in the policy tests (`optimization_policy.rs`,
  `production_policy.rs`, `optimization_profile.rs`, `layout_default.rs`,
  `support/profile_matrix.rs`).
