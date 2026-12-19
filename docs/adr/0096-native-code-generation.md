# ADR 0096: Native code generation without GCC, measured first (NB)

- **Status:** Proposed 2026-12-15; revised the same day after an outside
  review (section 4) and its second round (section 5); accepted
  2026-12-15 as a research direction at the owner's direction. NB0's
  first prototype implemented (section 6), as research: no command or
  flag exists, nothing in the shipped compiler calls it, and the C
  backend stays the only backend. NB0 slice 2 (read-only `[int]`
  parameters and a bounds proof, section 7) and slice 3 (owned `[int]`
  values with verified releases, section 10) and slice 4 (floats and
  arrays of floats and bools, section 11) and slice 5 (strings, section
  12) and slice 6 (records, section 13) and slice 7 (functions that can
  fail, section 14) and slice 8 (`map`, `filter`, `reduce`, `any`,
  `all` and `print` of several values, section 15) and the builtins
  slice (section 16) implemented the same way; resource parity with the
  C backend's counters (section 17) checked by a test, and maps (section
  18), tuples (section 19), arrays of tuples (section 20), loops
  over a string's pieces (section 21) and printing arrays (section 22)
  implemented the same way.
  NB-A implemented as `--fast` in
  [ADR 0103](0103-fast-builds.md) (experimental, `-O0`). NB-B
  implemented in [ADR 0104](0104-parallel-release-builds.md) as GCC's
  parallel link-time optimization for large release builds, after
  splitting the C into units measured slower to run. NB-C measured
  (section 8): no function, pass or construct dominates. NB-D
  measured (section 9): `restrict` changed nothing; the one gap found,
  a bounds check left on stores in range loops whose reads were already
  unchecked, is closed in the C backend.
  Numbered 0096 because 0094 (std.fs paths) and 0095 (measured
  meta-optimization) were taken on another branch first.
- **Builds on:** [ADR 0071](0071-self-hosting.md) (self-hosting, whose
  section 1 keeps the C backend and GCC out of scope),
  [ADR 0032](0032-independent-integer-oracle.md) (an independent
  oracle), [ADR 0065](0065-stability-contract.md) (what `fastc build`
  promises), and the measurements in
  [2026-12-15-native-compile-cost.md](../performance/2026-12-15-native-compile-cost.md).

## Context

An owner's proposal (2026-12-15) asks Fastc to replace GCC with its own
native backend, staged NB0–NB9: a typed low-level IR, x86-64 integer
code, calling conventions and C interop, runtime integration, linear-scan
register allocation, ELF objects and linking, scheduling and peephole
work, SIMD and floats, ARM64, then native self-hosting. Its case is
that a cold build of the self-hosted parser takes about 8.8 s with
Fastc's own phases at about 100 ms, and that a 500 ms native backend
would make that build about 15× faster. It also proposes two policies,
a fast development build and a deeper release build, and keeping GCC as
the reference until the native backend earns its place.

That was measured before deciding anything. The numbers are in the
performance note. In short, for `compiler/parse_dump.fc` (1.9 MB of
generated C):

- **The 8.8 s is reproduced:** 9.28 s cold, 8.29 s of it in one `cc -O3`
  compile and link, 0.85 s compiling the runtime (cached after the first
  build), under 0.1 s for Fastc.
- **Reading the C costs 0.18 s.** `gcc -fsyntax-only` parses and
  type-checks all of it in 0.18 s. Removing the C step removes at most
  that; it is not where the time goes.
- **The time is GCC's optimizer.** The same C takes 1.33 s at `-O0`,
  4.45 s at `-O1` and 8.38 s at `-O3`.
- **The optimizer is worth what it costs.** The parser runs 1.27× slower
  at `-O1` and 2.64× slower at `-O0` than at `-O3`.

So the proposal's 15× holds for one kind of build only. Backends that
compile this fast buy the speed with code quality: TinyCC does almost no
optimization, and Cranelift, the fastest optimizing design the proposal
cites, does deliberately less than GCC or LLVM at their top levels (not
measured here). A 500 ms backend gives a development build. A release
build competitive with `-O3` needs most of the work that takes GCC 8 s;
sections 4 and 5 measure how much of it Fastc's own facts could replace
(on this program, about 10–15%), and writing the rest in Fastc would make it Fastc's, not free. And a faster
development build is already within reach without a new backend: a
build at `-O0` without sanitizers takes 1.71 s cold today, against
9.28 s, and no such build mode exists. `--debug` is `-O0` with ASan
and UBSan, and a cold `--debug` build takes 4.74 s.

## Decision

### 1. Order the work by what was measured

| Stage | Work | Why now, or why later |
|---|---|---|
| NB-A | A fast, unsanitized development build mode on the C backend (`-O0` or `-O1`, its runtime objects cached like the others) | Most of the proposal's development-build win (9.3 s → about 1.7 s on this program) for days of work. Needs its own ADR for the flag: `fastc build` meaning release is a Preview promise (ADR 0065), so the proposal's swap of the default is not available without one. |
| NB-B | Split one program's C into units compiled in parallel, and measure | The release build is one `cc` process on one core of four. Unmeasured; the gain depends on how evenly the 246 functions split. |
| NB-C | Profile the release build (`-ftime-report`) and the C Fastc emits | If a few functions or one pass dominate, emitting less or different C is cheaper than a backend. |
| NB-D | Emit facts Fastc has proven into the C (`restrict` for parameters the ownership checker proves unaliased, `__builtin_unreachable` or `__builtin_assume` for proven ranges and removed checks) and measure run time and GCC time | The cheapest test of whether Fastc's facts buy machine-code quality (section 4). The generated parser's C carries none today. |
| NB0 | A typed low-level IR, research only, produced beside the C and checked against it | Kept from the proposal. It is the precondition for any native backend. It must be decided before SH7 (porting C generation to Fastc) starts, so SH7 ports the right target. |
| NB0 scope | The IR carries the facts the checker proves (types and layouts, ownership and aliasing, ranges, removed bounds and overflow checks), each with the rule that proved it, so a later stage can use them without recomputing them | Section 4. Facts are dropped, never trusted, when the transformation that would invalidate them runs. |
| NB1–NB9 | The proposal's native stages, unchanged in content | Each starts only when the stage before it passes section 2, and NB1 only after NB-A exists to compare against. |

### 2. What accepts a native stage

The same rules as ADR 0071's slices, plus run time:

- **Differential parity with the C backend**: identical output on every
  program the gate runs, and on the R0 oracle's generated programs
  (ADR 0032), with GCC kept as the reference until NB9 at least.
- **The comparison is shown to fail** on a deliberate miscompile.
- **Both times are measured and recorded**, against the C backend at the
  same policy: build time against NB-A for a development build, and run
  time against `-O3` for a release build. A native release build replaces
  `-O3` only when its run time is within a stated bound on the gate's
  workloads. A native development build replaces NB-A only when it is
  faster to build and no slower to run.
- **No change to what a program means.** Float rounding
  (`-ffp-contract=off`, numerical-semantics.md), overflow checks,
  bounds checks, the runtime's ABI and C interop (ADR 0042) behave
  exactly as on the C backend.
- **Resource parity** (added 2026-12-19, from [ADR 0109](0109-resource-aware-computing.md)
  section 7, proposed): on the resource suite, no more allocations,
  bytes, peak live bytes, retains or releases than the C backend at the
  same profile; fusion and reuse engaging on the same fixtures; the same
  region, block and borrow refusals. Matching output alone missed NB0
  slice 8's unfused remap, 2.8–3.2 s against the C backend's 1.9 s.

### 3. What stays out of scope

- Removing GCC or Clang from release builds. That needs `-O3`-class run
  time, and the measurement says that is most of GCC's cost.
- Replacing the C runtime. It keeps building with a C compiler, or ships
  prebuilt; a native backend links against it.
- The proposal's long-term targets (20 ms small builds, `-O3`-competitive
  code, a 10 MB installation, zero external compilers) are recorded as
  research targets, not commitments, and none is claimed.

### 4. The outside review: what Fastc's facts can replace

An outside review (2026-12-15) accepted NB-A to NB-C and argued that the
ADR undersold a Fastc-specific backend: Fastc already knows ownership,
aliasing, lifetimes, layouts, numeric ranges and which checks it removed,
so it could reach GCC-class code with less optimization work instead of
reimplementing GCC's passes. It asked for that to be investigated, with
a shared IR for native code, C and eventually wasm, selective
optimization, function-level caching and measurable criteria.

Measured: `gcc -O3 -ftime-report` on the same 1.9 MB of C (8.38 s of
pass time, over a hundred passes, none above 0.53 s; detail in the
performance note):

| Kind of pass | Time | Share |
|---|---:|---:|
| Alias and points-to analysis | 0.53 s | 6% |
| Range and redundancy (VRP, FRE, CCP, DCE, DSE) | 0.76 s | 9% |
| Inlining and IPA | 0.23 s | 2% |
| Liveness, register allocation, scheduling, expansion, CSE, combine | 3.24 s | 38% |
| Everything else (jump threading, dominators, CFG cleanup, PRE, loop and vector passes, …) | 3.62 s | 43% |

What follows from it:

- **The review is right that the facts are not used today.** The
  generated C has no `restrict` and no assumptions; GCC rediscovers what
  it can. NB-D tests the claim on the C backend, before any native code.
- **The facts directly stand in for about 15%.** Alias and range
  analysis is the part ownership and checked ranges could replace. This
  is a share of pass time, not a bound on what a specialized compiler
  could save by giving GCC, or its own code generator, less to do;
  section 5 measures that separately. Liveness,
  register allocation, instruction selection, scheduling and CFG
  cleanup are about the machine, not the language, and every backend
  pays for them. Ownership facts also make code *better* (fewer reloads,
  more vectorization) more often than they make a compiler *faster*.
- **The time is spread thin.** No pass or function dominates, so
  selective optimization has to work per function. It can be tried on
  the C backend first: compile cold functions at `-O1` and hot ones at
  `-O3` (GCC's `optimize` attribute, or separate units under NB-B),
  chosen by profile or by function size, and measure both times.
- **A shared IR is adopted as NB0's goal**, lowering to C (required: the
  reference, and today's wasm path) and to machine code. Emitting wasm
  directly is a later research stage, not a commitment.
- **Function-level caching already has a start**: the experimental
  module build caches one object per partition
  (`crates/cli/src/module_cli.rs`, `partition-object-v1`). NB-B extends
  that, rather than a native backend introducing it.
- **Studying QBE, Cranelift, TinyCC, LuaJIT, MIR and Go's compiler** is
  research for NB0 and NB1 (their IR shapes, register allocators and
  instruction selection), done when those stages start.

Acceptance numbers for each stage (section 2) are reported as: build time
cold and cached, run time on the gate's workloads, peak compiler memory,
binary size, and differential results, each against the C backend at
the same policy.

### 5. Second review: simpler input, measured

The review's second round accepted the revision and challenged the 15%:
a pass category's share does not bound what a specialized compiler could
save by producing simpler input (fewer instructions before register
allocation, fewer control-flow transformations, ownership-aware
lowering). It asked for experiments rather than assumptions either way,
and for NB0 design research to proceed alongside NB-A to NB-D.

Measured on `compiler/parse_bench.fc` (1.6 MB of C), an upper bound for
the simplification Fastc's facts could do at the source level: the
runtime header was patched so the program's checked add and subtract
and its bounds checks compile to the bare operation, and in a second
variant so reference counts compile to nothing. Both are unsound, for
measurement only; the output on 353 KB of fragments stays identical.

| Variant | GCC `-O3` time (3 runs) | `.text` | Run time (best of 8, interleaved) |
|---|---|---:|---:|
| As shipped | 5.93, 6.36, 6.68 s | 318,941 B | 0.353 s |
| No overflow or bounds checks | 6.36, 6.77, 7.44 s | 300,645 B | 0.336 s (5% faster) |
| No checks, no reference counting | 5.62, 5.75, 6.20 s | 277,109 B | not comparable: it never frees |

- **Removing every check** (497 bounds checks, 497 checked adds and
  subtracts) changes GCC's time by less than the noise, and the parser
  runs 5% faster.
- **Removing every reference count too** (about 1,000 retain and release
  calls) cuts GCC's time by about 8–10%.
- So on this program, simplifying the input as far as the language's
  facts could possibly allow saves GCC about a tenth of its work, which
  agrees with section 4. It does not measure a native backend's own
  data structures (a flat IR, cache locality, cheaper algorithms), which
  remain unmeasured, nor numeric loops, where alias facts matter for
  vectorization and NB-D may pay more than 5%.

**NB0 design research may proceed alongside NB-A to NB-D**: the IR's
shape, its fact records and how it lowers to C, written down and checked
against the C backend. It doesn't start native code (NB1), and it
doesn't touch the self-hosting slices beyond the SH7 dependency noted
below.

### 6. NB0 prototype 1: an int-and-bool IR, checked against the C backend

`crates/nir` (`fastc_nir`, research, not a dependency of anything)
holds the first slice of NB0:

- **The IR.** Numbered registers, one type each (`i64` or `bool`; not
  SSA), basic blocks ending in one jump, branch, return or trap. Every
  operation that can panic carries `Checked` or `Proven(rule)`.
- **Lowering** from checked HIR, for functions whose values are all
  `int` or `bool`: assignment, compound assignment, `if`, `while`,
  `for` over `a..b` and `a..=b`, `break`, `continue`, `return`, integer
  and bitwise operators, comparisons, `and`, `or`, `not`, calls to
  functions of that kind, and `print` of one `int`. Anything else is
  refused with a reason, and the function stays on the C backend.
- **One proof rule**, `RangeStep`: a range loop's counter step can't
  overflow, because the counter was below a bound that nothing in the
  loop changes. The C backend relies on the same fact (its `i++`).
- **A verifier** that checks the IR alone: types, block structure, call
  signatures, that every register is assigned on every path before it
  is read, and each fact re-proved from its rule (the guard's `v < e`
  edge, dominance of the step, the definitions of `v`, `e` and the
  constant). Facts aren't trusted.
- **Lowering to C** with the C backend's runtime checks and lines, and a
  proven check as wrapping unsigned arithmetic, never an assumption the
  C compiler may exploit: a wrong fact gives a wrong value, which the
  differential test sees, and no undefined behaviour.

`crates/nir/tests/differential.rs` splices each lowered function into
the C backend's own output in place of that backend's definition, so a
program runs part on NIR and part on the C backend, the way a native
backend would be introduced one function at a time, and compares
stdout, stderr and exit status with the C backend alone. Results
(GCC 13.3.0 and Clang 18.1.3, `RUSTFLAGS="-D warnings"`):

- 17 programs, 35 functions, all lowered: arithmetic, Euclidean `//`
  and `%` on every sign, recursion, short-circuit `and` and `or` with
  printing operands, `break` and `continue`, range loops ending at
  `i64::MAX` and starting at `i64::MIN`, and one program per panic
  (overflow of `+`, `-`, `*` and unary `-`, division and remainder by
  zero, `MIN // -1`, shifts out of range, an overflow inside a range
  loop). All 17 now behave identically; when written, 16 did.
- **The 17th found a C backend bug.** `a * a + b * b` with both products
  overflowing: the language spec evaluates operands left to right and
  stops at the first panic, so the left product must be reported. The
  C backend emits `fc_add(fc_mul(a, a, …), fc_mul(b, b, …), …)`, and C
  leaves the order of arguments unspecified: a GCC 13 build reported the
  right product, a Clang 18 build the left (checked with `fastc run` and
  `CC=gcc` and `CC=clang`). NIR follows the spec. `tests/golden/evaluation_order.fc`
  covers operands that are calls and failures, which the C backend
  hoists into temporaries, but not two panicking arithmetic operands.
  **Fixed the same day** in the C backend: an operand that can panic is
  held in a temporary before the next one that can panic or act. Looking
  for more of the same found that `a * a + noisy(7)`, a function's
  arguments and a builtin method's receiver let a later call run, and
  print, before the panic that should stop it, under both compilers;
  these are fixed too (golden tests `panic_operand_*`), and the NIR test
  now compares this program like the others.
- **A deliberate miscompile is caught** (one checked add turned into a
  subtract), and the verifier refuses five corrupted facts (a checked
  add marked proven, a `<=` guard, the counter or the bound assigned in
  the body, a step of 2), a read before assignment and a mistyped
  constant.
- **Reach over the repository is small, as expected:** of the 73
  single-file programs under `examples/`, `tests/programs/` and `bench/`
  that check on their own (128 functions), 9 functions are in the
  subset; their mixed C compiles. Refusals are led by arrays (57 of
  them across values, parameters and results), then failing functions
  (9), floats and strings. Arrays, with bounds checks, are where a
  second slice and a second proof rule would reach most code.

What it doesn't show: anything about build time or code quality, since
its C goes through GCC like the C backend's; native code is NB1's.

### 7. NB0 slice 2: read-only `[int]` parameters and a bounds proof

The second slice adds the first value that lives in memory:

- **`[int]` parameters**, never `mut`, held in parameter registers that
  nothing may assign (the verifier refuses an assignment to any array
  register). `xs.count()`, `xs[i]`, `xs[-k]` (counted from the end),
  `for x in xs`, and passing them to functions of the subset. Array
  locals, literals, results and other element types are still refused.
- **A second proof rule, `InBounds`**, on an index read: `i < bound`
  held on the guard's true edge into the loop body, the body's only
  entry; `bound` is the array's count, through copies with one
  definition each; the array is a parameter never assigned, so its
  count can't change; every definition of `i` makes it a constant
  `>= 0` or is a proven `RangeStep`; and no path reaches the read from
  the function's entry or from a change to `i` or `bound` without
  entering the body again. Lowering attaches it to `for i in k..xs.count()`
  with `k >= 0` and to `for x in xs`, the same loops the C backend
  already reads without `fc_idx`.
- **A proven index is a plain read**, `data[i]`. Unlike a proven add,
  a wrong fact here is an out-of-bounds read, not a wrong value, so it
  rests on the verifier alone. The test corrupts each part of the fact
  on both loop shapes (a `<=` guard, a bound that isn't the count, a
  start of -1, the index or the bound changed before the read, the read
  moved before the loop, another array's read under this one's fact)
  and the verifier refuses all 14, each for the intended reason.

Results (GCC 13.3.0 and Clang 18.1.3): 20 programs, 47 functions, 44
lowered, all behaving as the C backend alone, including an index past
the end and a `-k` index before the start, which panic with the C
backend's message. In `arrays.fc`, 14 of 29 checks are proven (every
loop read and step); the rest are arithmetic, and indexes such as
`xs[i - 1]` that the rule doesn't cover.

**Reach grows less than section 6 expected:** 12 of the repository's
134 single-file functions, up from 9 on the same tree. Most array
refusals come from functions that *build* arrays (locals, literals,
`push`, array results: 28) or hold other element types (24), not from
reading `[int]`. So the next slice that would reach real code is owned
array values (an allocation, reference counts and the runtime's
`fc_arr_push`), and that is NB3's runtime-integration work as much as
NB0's.

### 8. NB-C: where the release build's time goes, by function and by construct

Section 4 split GCC's `-O3` time by pass: no pass dominates. NB-C asked
the other half: does a function, or a construct in the C Fastc emits,
dominate? `compiler/parse_dump.fc` at the release flags, 2026-12-15:

- **No function dominates.** The object holds 296 functions and
  337,123 bytes of machine code: the largest function is 5% of it, the
  top 10 are 31%, the top 20 are 52% and it takes the top 50 to reach
  79%. Machine-code size is the proxy for the register allocation,
  scheduling and expansion passes that take 38% of the time (section 4).
- **Reading the C is not the cost.** The program's own function
  definitions are 1,816,597 bytes in 27,247 lines, about 5.4 bytes of C
  per byte of machine code, but `gcc -fsyntax-only` takes 0.18 s of the
  8 s (section 4's measurements).
- **What the bytes are.** 14% of the function C is mangled module names:
  each function's name carries its module's absolute path, hex-encoded.
  Runtime checks are a small share of the lines (606 lines of `fc_add`,
  `fc_sub` and `fc_mul`, 525 of `fc_idx`, 1,242 retaining or releasing),
  and section 5 measured removing them all: no change to GCC's time, 5%
  faster programs. Removing reference counting saved 8–10% of GCC's time.

So emitting less or different C has no cheap build-time win: the time is
spread over the passes and the functions. The large win was using the
idle cores, NB-B ([ADR 0104](0104-parallel-release-builds.md)). Two
ideas from section 4 remain, both bigger than NB-C: compiling cold
functions at a lower level (which needs a profile to know which are
cold), and NB-D's facts, which section 5 bounds at about 5% of run time
for the checks.

### 9. NB-D: emitting proven facts into the C

NB-D asked whether facts Fastc proves, written into the C, change the
machine code GCC makes. Measured 2026-12-15 at the release flags, best
of 11 runs:

- **`restrict` changes nothing measurable.** Added by hand to all 14
  `FcArr *` parameters of `bench/parse_bench.fc` that the checker
  proves unaliased, and to a vector kernel's two array parameters
  (`fn axpy(ys: mut [float], xs: [float], a: float)` over 4,096
  elements, 40,000 times): both within noise (axpy 0.082–0.087 s
  without, 0.082–0.085 s with). GCC already sees that the loads and
  stores go through different pointers' `data`, or the loop is bound by
  something else.
- **The gap was a check, not an alias.** The C backend's range-loop
  copy without checks (ADR 0012, `crates/emit_c/src/bounds.rs`) left
  out the check on `ys[i]` and `xs[i]` *reads*, but a *store*
  `ys[i] = …` still called `fc_idx`, and only arrays the loop read were
  in the guard. The call on the store keeps GCC from vectorizing the
  loop. Removing it by hand: 0.082 s → 0.043 s, 1.9× faster, the same
  output.

So the C backend now treats a store's first index like a read: an
`xs[i] = v` or `xs[i] += v` in a range loop, where `xs` is an array
declared before the loop that the loop doesn't grow, shrink or
reassign, and `i` is the loop variable or an immutable `int` declared
before it, puts `xs`'s length in the loop's guard, and the copy without
checks indexes directly. Copy-on-write (`fc_arr_unique`) is unchanged,
and the copy with every check still runs when the guard fails, so a
store past the end panics at the same index, after the same writes
(`tests/golden/store_bounds.fc`). Measured with the shipped compiler:
axpy 0.082 s → 0.043 s; `bench/resources/buffers.fc`, whose store loop
is bound by its checked `*` and `%`, unchanged (0.084–0.088 s). Of the
37 bench programs, the golden tests and the examples, only that bench
and two golden tests (`hoisting.fc`, `wordfreq_pairs.fc`) emit
different C, and their output is unchanged.

`__builtin_assume` and `__builtin_unreachable` for proven ranges were
not tried: where the C backend proves a range it already removes the
check (ADR 0012), which leaves GCC nothing to assume. What NB-D leaves
for NB0 is the same as section 7's: facts written with the rule that
proved them, which matters for a backend that has no GCC to rediscover
them, not for this one.

### 10. NB0 slice 3: arrays the function owns

Section 7 found most array refusals came from functions that build
arrays. The third slice adds them, for `[int]`:

- **Owned values.** Array locals, literals, `xs.push(v)`, `xs[i] = v`,
  `xs[i] op= v`, `ys = xs`, array results and calls returning them, and
  `for x in xs` over a local or a temporary. Five operations carry them:
  `ArrNew`, `ArrPush`, `ArrSet`, `ArrShare` (the C backend's retain) and
  `Move`, and `Release` ends a reference. A parameter stays borrowed:
  never assigned, changed or released. Changing an array copies it first
  if it is shared, as the C backend does, so value semantics hold.
- **Releases are a checked fact.** Lowering writes a release at each way
  out of a scope (its end, `break`, `continue`, `return`) and after each
  temporary's last use. The verifier doesn't trust them: it tracks which
  owned registers hold an array at each point and refuses a use of one
  that holds none (released, moved or never set), a second release, an
  overwrite of a live one (a leak), a return leaving any live but the
  one returned, a borrowed parameter changed, released or returned
  without a share, and a block entered with different live sets on two
  edges. The test corrupts functions in these ways (each release left
  out, a release doubled, a read after a release, an overwrite, a
  parameter released, pushed to or returned unshared) and the verifier
  refuses every one.
- **Stores carry `InBounds`.** The rule is generalised from a parameter
  to any array: the bound must come from one `ArrLen` of the array, and
  no path may reach the index from a new definition of the array without
  passing that `ArrLen` (a parameter has none). Nothing in the subset
  shrinks an array, so a push in the loop is allowed. The C backend's
  own range-loop copy proves stores the same way since section 9. The
  test puts a new array in the register between the count and a proven
  store, and the verifier refuses it.

Results (GCC 13.3.0 and Clang 18.1.3): 23 programs (three new: `owned`,
`panic_store`, `panic_store_end`), all lowered functions behaving as the C
backend alone; in `owned.fc`, all 11 functions, 12 of 36 checks proven.
In a debug build (`-DFC_DEBUG` with the runtime's leak tracker, which
exits 70 on a leak, and under GCC also ASan and UBSan; this Clang has no
sanitizer runtime, so there the tracker alone) every program runs the
same with its NIR functions, without a leak or a sanitizer report. The
check is shown to fail: one release left out, the function not verified,
exits 70. Reach: **22 of the repository's 134 single-file functions**,
up from 12. The largest refusals left are other element types (24),
`map`/`filter`/`reduce` (9), functions that can fail (9) and string,
float and record values.

### 11. NB0 slice 4: floats, and arrays of floats and bools

The fourth slice adds the last scalar the numeric kernels need:

- **`float` values**: literals (written as the C backend writes them, the
  shortest decimal that reads back as the same double), `+ - * /`, unary
  `-`, `/` of two ints (both converted, then divided), `to_float`,
  `to_int`, `abs`, `sqrt`, comparisons and `print`. Float arithmetic
  never panics and is plain C under the same `-ffp-contract=off`. An
  ordering comparison panics on NaN through the runtime's `fc_flt` and
  its siblings, and `to_int` panics on NaN and out-of-range values
  through `fc_to_int`, as in the C backend; both are counted as kept
  checks, and no rule proves them yet.
- **Arrays of `float` and `bool`** beside `[int]`, with every array
  operation of slices 2 and 3. The verifier checks each element type:
  a float pushed into a `[bool]`, an int stored into a `[float]` and an
  int printed as a float are refused (`tests/differential.rs`).
  Ownership and `InBounds` are unchanged: they never depended on the
  element.

Results (GCC 13.3.0 and Clang 18.1.3): 26 programs (three new: `floats`,
including an axpy and a sieve over `[bool]`, `panic_nan` and
`panic_to_int`), all lowered functions behaving as the C backend alone,
in release and debug builds; in `floats.fc`, all 7 functions, 14 of 27
checks proven. Reach: **24 of the 134**, up from 22. Floats were rarely
the only refusal: the functions that use them mostly also print strings
or several values, build records or format text, so the refusals left
are led by arrays of records (15), functions that can fail (9),
`map`/`filter`/`reduce` (9) and strings in results, parameters and
`print` (about 20 together).

### 12. NB0 slice 5: strings

Section 11 found strings were the next refusal of most functions, and
of most records, whose fields are usually strings. The fifth slice adds
`str`:

- **Values**: literals (a static, never-freed string in the function,
  written byte for byte as the C backend writes its literals),
  parameters (borrowed), results, locals, `==`, `!=` and the ordering
  comparisons (by bytes, through `fc_str_eq` and `fc_str_cmp`),
  interpolation with format specs (built in an `FcBuf` with the C
  backend's call for each hole's type and spec), and `print`.
- **Methods** with fixed signatures and no optional or failing result,
  each the runtime function the C backend calls: `count`, `byte_count`,
  `contains`, `starts_with`, `ends_with`, `lower`, `upper`, the three
  trims, `repeat`, `replace`, slices, `split`, `lines`, `words`, `chars`
  and `[str].join`. The verifier checks each call's argument and result
  types against that table. Those that can panic (a slice out of range)
  are counted as kept checks.
- **Ownership** is the arrays': a string is a reference, owned or
  borrowed, and the verifier's pass covers both. A string read from a
  `[str]` is a new reference (the C backend borrows it for the
  statement instead); a string pushed or stored into a `[str]` is moved
  in, so using it afterwards is refused, and a store releases the string
  it replaces. A loop over a `[str]` releases its element at the end of
  each turn, at `continue` and when it leaves.

Results (GCC 13.3.0 and Clang 18.1.3): 28 programs (two new: `strings`
and `panic_slice`), all lowered functions behaving as the C backend
alone, in release and debug builds; in `strings.fc` all 7 functions. The
test refuses a string used after it was pushed, a borrowed parameter
pushed without a share, and a method given an int for a string. Reach:
**31 of the 134**, up from 24. The refusals left are led by arrays of
records (25 with record parameters), `map`/`filter`/`reduce` (10),
functions that can fail (9), maps (7) and `catch` (6), so records and
failure are the next slices that would reach real code.

### 13. NB0 slice 6: records

Section 12 found records were the next refusal of most functions. The
sixth slice adds records whose fields all have NIR types (`int`,
`float`, `bool`, `str`, another such record, or an array of one of
those), and arrays of them. A generic, opaque or self-containing record,
a sum type and a record with a custom text form are refused.

- **Types**: `NTy::Rec(id)` and `NTy::ArrRec(id)` name the checker's
  record by its index in `HProgram::types`; the verifier checks every
  such register names a record NIR has, and takes field types from the
  program, not from the IR.
- **Operations**: `RecNew` builds a record from one value per field
  (written in source order, placed by field, as the C backend does);
  `Field` reads a field; `SetField` sets one. `r.f = v`, `r.f op= v`,
  `xs[i].f = v` and `xs[i].f op= v` are lowered; the last two read the
  element, set its field and store it back, with the index's check (or
  its `InBounds` fact) on both the read and the store. `==` on records
  is refused (the C backend compares them field by field).
- **Ownership**: every record is a reference, like a string, released
  through the C backend's own `T_rel` and shared through `T_ret` (which
  do nothing for a record of plain fields). A record parameter is
  borrowed; changing one is refused. A string, array or record read
  from a field or from an array is a new reference; one put into a
  record, by `RecNew` or `SetField`, is moved in, and `SetField`
  releases the value it replaces. This costs a retain and a release
  where the C backend borrows: `bench/resources/field_sum` (a loop over
  a record parameter's array field, a million calls) ran in about 8 ms
  both ways, so no difference was measurable at that size (informal).

Results (GCC 13.3.0 and Clang 18.1.3): 30 programs (two new: `records`
and `panic_record_store`), all lowered functions behaving as the C
backend alone, in release and debug builds; in `records.fc` all 9
functions, with 12 checks proven and 20 kept. The test refuses a string
used after it was set into a field, a field of a borrowed record
changed, a record built with fields out of order, an array read from a
field and never released, a field the record doesn't have, a register
of a made-up record type and records compared with `==`. The 24 of the
repository's programs that declare a record and need no input were also
built both ways once (by hand, not a kept test): output the same in
release and debug builds, 16 functions lowered. Reach: **40 of the
134**, up from 31. The refusals left are led by maps (12),
`map`/`filter`/`reduce` (10), functions that can fail (9), builtins not
yet lowered (12), arrays of types NIR lacks (7: bytes, maps, sum types,
a record with a map), `print` of several values (7) and `catch` (6); sum
type parameters refuse 4. Failure and maps are the next slices that
would reach real code. (Counted before main's `std.process.env` change
the same day; after it one more program imports a module, which the count
skips: 39 of 128 functions in 73 programs.)

### 14. NB0 slice 7: functions that can fail

Section 13 left failure as the next refusal. Every function in the
repository that can fail fails with records, all but two with one, so
the seventh slice covers functions with one record error type, and
their callers:

- **`fail E(…)`** is a terminator, `Term::Fail`, taking the owned error
  after everything else is released; it starts the error-return trace
  at its line (`fc_trace_start`), as the C backend does.
- **A call to a function that can fail** gives a result register
  (`NTy::Res`, the callee's index), and **`s.to_int()`** an
  int-or-nothing (`NTy::OptI64`). `Term::Split` branches on either;
  `Op::TakeOk` and `Op::TakeErr` move the ok value or the error out. The
  verifier allows a take only as the first instruction of a block whose
  one predecessor splits on the same register, on the matching edge, so
  the tag was tested on the way in and nothing ran since; a result must
  be split (a failing call kept in anything else is refused), and the
  ownership pass makes both edges take from it.
- **`x?`** passes the error on: everything is released, the line is
  added to the trace (`fc_trace_push`) and the function fails with it.
  The error sets must be the same one type.
- **`x catch handler`** with a value, a jump (`return`, `break`,
  `continue`, `fail`) or statements then a value, the error named and
  released when the handler ends, and a caught value thrown away
  (`_ = f() catch continue`).
- **The C types**: the C backend names result types after the order it
  meets them in (`res0_t`), so NIR writes a result's type as the type of
  a call to the callee, never evaluated
  (`__typeof__(parse_fn(0, 0))`), and its own result type the same way.

Not covered: two or more error types (`step` and `score` in
`bench/errors.fc`), `?` on an optional, failing `main`, and tuple
results. Results (GCC 13.3.0 and Clang 18.1.3): 32 programs (two new:
`failures` and `panic_failing`), all lowered functions behaving as the C
backend alone, in release and debug builds; in `failures.fc` all 8
functions. The test refuses a take after another instruction, an error
taken on the ok edge, an array left held when `?` fails, failing with an
int, a failing call's result kept in an int, a result released instead
of split and a caught error never released. The repository's 5 programs
with failing functions that need no input were built both ways once (by
hand): the same output in release and debug builds, with 8 functions
lowered; `bench/errors.fc`, its `parse` and `limited` in NIR, ran in
about 100 ms both ways (informal, no difference beyond noise). Reach:
**47 of 128**, up from 39. The refusals left are led by maps (10),
`map`/`filter`/`reduce` (10), builtins not yet lowered (12), `print` of
several values (7), arrays of types NIR lacks (6), sum type parameters
(4) and tuples (3).

### 15. NB0 slice 8: lambdas over arrays, and `print` of several values

Section 14 left `map`/`filter`/`reduce` and `print` of several values
among the larger refusals. The eighth slice lowers:

- **`xs.map(f)`, `filter`, `reduce`, `any` and `all`** with a lambda, as
  the loop `for x in xs` already is (the loop is now one helper for
  both): each element read carries the `InBounds` fact and the step the
  `RangeStep` fact, an owned array is shared first so the loop sees the
  elements it started with, and a string or record element is released
  at the end of each turn. A lambda's parameters are locals and its body
  an expression; `break` and `continue` inside it are refused. `filter`
  shares the element it keeps; `reduce`'s accumulator is a local, moved
  out as the result; `any` and `all` leave at the first element that
  decides, releasing the element they hold (the test refuses that path
  without the release). `find` and `sort_by` are not lowered.
- **`print(a, b, …)`** of ints, floats, bools and strings, as one
  interpolation of the values separated by spaces, printed and released:
  the bytes the C backend writes.

No new operation or rule was needed. NIR's loops are the C backend's
unfused ones: the C backend's RI1 fusion (ADR 0067) and O4 reuse in
place are optimizations NIR doesn't have, so where they apply NIR is
slower, with the same output. Measured once (informal, GCC `-O3`,
variants of the benchmarks that avoid builtins NIR lacks): a million
floats remapped 1,000 times by `xs = xs.map(…)`, about 1.9 s by the C
backend and 2.8–3.2 s by NIR; a `filter`, `map` and `reduce` over
100,000 records 20 times, about 19 ms and 23 ms.

Results (GCC 13.3.0 and Clang 18.1.3): 34 programs (two new: `each` and
`panic_each`), all lowered functions behaving as the C backend alone, in
release and debug builds; in `each.fc` all 9 functions, with 36 checks
proven and 8 kept. The repository's 27 examples that use these and need
no input were built both ways once (by hand): the 10 with a function
lowered gave the same output in release and debug builds, 19 functions
in all. Reach: **61 of 128**, up from 47. The refusals left are led by
maps (10), builtins not yet lowered (13: `repeat`, `sum`, `sort` and
others), arrays of types NIR lacks (6), sum type parameters (4),
`print` of an array (4), tuples (3) and regions (3).

### 16. NB0 builtins: rounding, `abs`, `min`, `max`, `sum`, `contains`, `repeat`, `take` and slices

Section 15 left 13 functions refused at a builtin. This slice lowers, as
the C backend writes them and with its panic messages:

- **Scalar results:** `trunc`, `ceil`, `floor` and `round` on floats
  (`FRound`); `abs` on ints, panicking on `i64::MIN` (`IAbs`);
  `min` and `max` on two ints or two floats, `a` when equal, floats
  compared as `<` is, so NaN panics (`MinMax`); `sum` of `[int]`, each
  add checked, and of `[float]`, by the runtime's compensated sum
  (`ArrSum`); `contains` and `in` on arrays of ints, floats, bools and
  strings (`ArrHas`).
- **Array results**, new owned arrays of the argument's type, any
  element type: `repeat`, `take`, `xs[a..b]` and `xs[a..]` (`ArrRepeat`,
  `ArrTake`, `ArrSlice`). A slice may share its array's elements (ADR
  0049); a later store or push copies it first, through the runtime's
  existing copy-on-write, as in the C backend.

Each operand is borrowed and each result owned, so the verifier's
ownership rule needed no change; its type rules refuse the sum of a
non-numeric array, `contains` given a value of another type, and `min`
or `max` of anything but ints or floats (a new test corrupts lowered
code each way, and leaks a repeated array). Integer `wrap` stays
refused: its one use in the examples is on a C `extern` result.

Results (GCC 13.3.0 and Clang 18.1.3): 40 programs (six new:
`builtins` and five `panic_` programs, one per new panic message), all
lowered functions behaving as the C backend alone, in release and debug
builds; in `builtins.fc` all 12 functions. The 7 repository examples
with a lowered function using these (10 functions, examples with
`extern` left out) gave the same output both ways, release and debug
builds with sanitizers and the leak tracker (by hand, once). Reach:
**71 of 140**, up from 61 of 140 on the same main (the examples grew
from 128 functions since section 15). The refusals left are led by
arrays of types NIR lacks (13, mostly `[byte]`), maps (10), tuples (8),
`print` of an array (5), sum type parameters (4) and regions (3).

**Same output, not the same resources.** With the RI0 counters
(`-DFC_RESOURCE_METRICS`, GCC `-O1`, the C backend's default profile),
programs whose functions are now all in NIR, by hand, once:

| Program | Allocations C / NIR | Bytes allocated C / NIR | Retains C / NIR |
|---|---|---|---|
| `bench/resources/record_pipeline.fc` | 82 / 82 | 54,708,392 / 65,013,352 | 0 / 20 |
| `bench/resources/remap.fc` | 2,003 / 2,005 | 8,008,040,096 / 8,396,648,148 | 0 / 1,000 |
| `bench/k4_allpairs.fc` | 2 / 2 | 32,808 / 131,112 | 0 / 0 |

The retains are the share section 15 adds before a lambda loop over an
owned array; the bytes come from array growth, not yet traced. Under
[ADR 0109](0109-resource-aware-computing.md)'s proposed parity rule
(section 2 above) NIR doesn't pass, and matching output alone didn't
show it. Closed in section 17.

### 17. NB0 resource parity: the counters, not only the output

Section 16's gap is closed, and a test keeps it closed:
`nir_uses_no_more_resources_than_the_c_backend` (in
`crates/nir/tests/resources.rs`) builds the runtime with
`-DFC_RESOURCE_METRICS` and, for every test program that ends without a
panic, fails if the program with its NIR functions allocates, frees,
allocates bytes, holds bytes at once, retains or releases more than the
C backend alone. It is the counter part of
[ADR 0109](0109-resource-aware-computing.md) section 7, and so the
start of its RA8; the rest of section 7 (refusals, fusion and reuse
engaging, time) is not checked yet. Tracing section 16's excess found
the C backend's own savings, which NIR now makes the same way:

- **Sized arrays.** `map`'s result is created with room for its source
  and an array literal with room for its elements (`ArrNewCap`), as the
  C backend's `fc_arr_new(desc, n)`; that was the bytes in `remap` and
  `record_pipeline`.
- **Narrowed `[int]` locals.** The C backend stores an `[int]` local in
  8, 16 or 32 bits when every push is a small constant or `x % k`
  (`narrow_local_arrays`); NIR asks the checker for the same choice and
  gives the array the type `ArrNarrow`. The verifier re-proves each push
  in range (a constant, or a remainder by a constant `k` with `k − 1`
  in range) and refuses any other use of the array than creating,
  pushing, reading, counting, reserving, moving and releasing it. That
  was `k4_allpairs`' 4×.
- **Reads in place.** A lambda loop over a local the body doesn't change
  reads it without a share, and an element or field read (`ArrGet`,
  `Field`) is *lent*, read without a retain or release, when nothing can
  end or change what it reads while it is held (`crates/nir/src/lend.rs`;
  the verifier re-proves every lent register). String literals are never
  counted. `xs[i].f = v` and `xs[i].f += v` store the field in place
  (`ArrSetField`), not by reading the element out and storing it back.
  That was the retains.
- **The C backend's loop and print shortcuts.** A range loop whose body
  only pushes `false` becomes `fc_arr_append_false` (`ArrAppendFalse`),
  one of plain int pushes reserves first (`ArrReserve`), and `print`
  writes its pieces into one stack buffer (`PrintLine`), calling the C
  backend's `__into` writer for a function returning one interpolation
  (`Piece::Call`; `fastc_emit_c::writer_functions` says which, the one
  addition outside `crates/nir`).

Results (GCC 13.3.0 and Clang 18.1.3): 43 programs (three new:
`narrow`, `pipeline` and `remap`), all lowered functions behaving as the
C backend alone, in release and debug builds, and the parity test
passing: allocations, frees, bytes and peak equal on every program, and
retains and releases equal or fewer (on `records`, 18 retains and 30
releases against 30 and 36). New tests corrupt lowered code: a push out
of a narrowed array's range, an unproven push, a narrowed array summed,
a register named lent that is moved out, and a field store naming a
missing field or a value of the wrong type; each is refused. The three
programs of section 16's table, every function in NIR, by hand, once:

| Program | Allocations C / NIR | Bytes allocated C / NIR | Peak bytes C / NIR | Retains C / NIR |
|---|---|---|---|---|
| `bench/resources/record_pipeline.fc` | 82 / 82 | 54,708,392 / 54,708,392 | 4,727,752 / 4,727,752 | 0 / 0 |
| `bench/resources/remap.fc` | 2,003 / 2,003 | 8,008,040,096 / 8,008,040,096 | 16,000,080 / 16,000,080 | 0 / 0 |
| `bench/k4_allpairs.fc` | 2 / 2 | 32,808 / 32,808 | 32,808 / 32,808 | 0 / 0 |

Reach is unchanged at **71 of 140**: this slice lowered nothing new.
NIR still has neither RI1 fusion nor O4 reuse in place, so where those
engage (the canonical-to-auto drops of ADR 0109's context) the C
backend's program does less, and time is not compared.

### 18. NB0 maps

Eleven functions were refused at a map after section 16 (its count of
10 left out one refused at a map result). This slice adds maps from
`int` or `str` keys to `int`, `float`, `bool` or `str` values
(`NTy::Map`), owned and released like arrays and borrowed as parameters,
as the C backend's canonical profile writes them:

- `{}` is the type's shared empty map, an immortal static that
  allocates nothing (`MapEmpty`, `FC_MAP_EMPTY`); a literal is
  `fc_map_new` and one `fc_map_set` per entry, in source order (`MapNew`,
  `MapSet`).
- `m[k] = v` is `fc_map_set` with the key borrowed; `m[k] op= v` reads
  the old value through `fc_map_at`, which panics on a missing key
  (`MapAt`); `m[k] = (m.get(k) catch a) + b` with int literals is the C
  backend's `fc_map_accumulate_int` (`MapAccumulate`).
- `m[k]` (`MapKey`, a string value lent as section 17's element reads
  are), `m.get(k)` and `m.remove(k)` as optionals for `catch` (`MapGet`,
  `MapRemove`; `NTy::Opt` generalizes section 14's optional int, and
  never holds a string, so it owns nothing), `k in m` (`MapHas`),
  `m.count()` (`MapLen`), `m.keys()` and `m.values()` (`MapList`).

The verifier's type rules for these are in `crates/nir/src/maps.rs`;
its ownership rule treats a changed map as it does a changed array, and
a string value set is moved in. Still refused: `m.pairs()` (tuples),
loops over a map's entries (the C backend walks them in place, and
building the array would allocate what it doesn't), maps inside records
or arrays, other key and value types, and optional strings.

Results (GCC 13.3.0 and Clang 18.1.3): 47 programs (four new: `maps`
and three `panic_` programs, a missing key read, a missing key changed
and an overflowing accumulation), all lowered functions behaving as the
C backend alone, in release and debug builds, and section 17's parity
test passing on all of them; in `maps.fc` all 5 functions (allocations,
bytes and peak equal to the C backend's; 20 retains and 48 releases
against 35 and 55). A new test corrupts lowered code: a key or value of
the wrong type, a map changed after its release, a map never released,
an optional string and a map with float keys; each is refused. The three
repository examples with a function now lowered (`collections/inventory`,
`collections/membership`, `ownership/moves`) gave the same output in
release and debug builds and allocated the same, by hand, once. Reach:
**74 of 140**, up from 71. The other eight functions refused at a map
before now stop at tuples (six, all `m.pairs()`), a map of arrays (one)
and a loop over a map's entries (one). The refusals left are led by
arrays of types NIR lacks (19), tuples (8), `print` of an array (5),
sum type parameters (4) and regions (3).

### 19. NB0 tuples

The C backend gives each tuple type a struct named in the order it
meets them (`tup0_t`), so NIR can't name one; and it needs to only where
a tuple crosses a call. A tuple local is held as one register per field,
as if each field were a local of its own: `(a, b) = (x, y)`, `mut
(a, b) = …` then `(a, b) = (b, a % b)`, `t = (…)` again, `t.0`, and
copies (`u = t` shares each string). A tuple crossing a call has a type
of its own, `NTy::Tup(index)`, "what function `index` returns", spelled
in C as the type of a call to it, `__typeof__(f(0, …))` (a failing
function's ok value, `.u.ok`), the way section 14 names results:

- returning one builds it (`TupNew`, its values moved in);
- a call giving one (with or without `?`) is taken apart at once
  (`TupGet`): every field moved out, in order, in one run, the last
  ending the tuple, so nothing is retained or released for it. The
  verifier checks the run is whole (`crates/nir/src/tuples.rs`, before
  ownership), and ownership refuses any use after it.

Still refused: tuple parameters, arrays of tuples (so `m.pairs()`,
`for (k, v) in …`), optional tuples (`s.split_once(…)`, `catch (a, b)`),
comparing tuples, and tuples holding maps.

Results (GCC 13.3.0 and Clang 18.1.3): 49 programs (two new: `tuples`
and `panic_tuple`, an overflow in a tuple result's second value, after
the first), all lowered functions behaving as the C backend alone, in
release and debug builds, and section 17's parity test passing; in
`tuples.fc` all 8 functions (allocations, bytes and peak equal; 7
retains and 41 releases against 9 and 42). The first lowering retained
each string field of a call's tuple and then released the tuple, 4
retains over the C backend's; the parity test caught it, and moving the
fields out closed it. A new test corrupts lowered code: a tuple of
values of the wrong types, one taken apart in part, a field taken twice,
a tuple used after it is taken apart, and a tuple type naming a function
that returns none; each is refused. The repository example
`basics/tuples.fc` (`bounds`, `gcd` and `fibonacci` now lowered) gave
the same output in release and debug builds and allocated the same, by
hand, once. Reach: **77 of 140**, up from 74. The refusals left are led
by arrays of types NIR lacks (19, six of them `m.pairs()`'s tuples),
`print` of an array (6), sum type and `[u32]` parameters (4 each) and
regions (3).

### 20. NB0 arrays of tuples, `m.pairs()` and `sort_by`

Six functions were refused at `m.pairs()`'s tuples after section 19,
all of them `pairs().sort_by(…)`. Arrays of tuples need a tuple to have
a C type of its own, not section 19's "what this function returns", so
`NTy::Tup` now names a tuple type, by its place in a table of the tuple
types met (`tup_id`), and its C struct is the one the C backend writes,
by the name it gives it. The C backend now tells its names
(`fastc_emit_c::names`: each tuple type's struct and each `sort_by` key
type's comparison, in the order emission meets them, so the same as the
C it writes); nothing else in it changed. With that:

- tuple values other than `let` locals are registers of their own: a
  loop variable or lambda parameter over an array of tuples, an element
  (`ps[0]`), a tuple parameter (borrowed, as a record is). `Field` reads
  their fields, lent where section 17's element reads are; taken apart
  by `(a, b) = ps[0]`, an owned one is moved out as section 19's calls
  are.
- arrays of tuples (`NTy::ArrTup`): literals, `push`, indexing and
  `for (k, v) in …`, with the C backend's descriptor (`tup0_ty`) and its
  retain and release (`tup0_ret`, `tup0_rel`).
- `m.pairs()` is `fc_map_pairs` (`MapPairs`).
- `xs.sort_by(f)` is the C backend's sort: the source read in place, one
  key per element pushed in order, then `fc_arr_sort_by` with the C
  backend's comparison for the key type, the keys released
  (`ArrSortBy`). The runtime reads a key for each element; the C NIR
  writes checks the counts first and panics if they differ, so that
  doesn't rest on the lowering. A test drops the key push from a lowered
  function: the verifier accepts it and the program panics with
  `sort_by: 0 keys for 7 values`.
- a call written through its `__into` version in a line (section 16)
  may now take a borrowed array or tuple too, as the C backend's do.

The verifier's rules for these are in `crates/nir/src/tuples.rs`: pairs
of the map's key and value types, keys of a type the C backend compares
(scalars, and tuples of them), the sorted array of the source's type,
and a field the tuple has. Still refused: loops directly over a map's
entries (unchanged), optional tuples, comparing tuples, records and
narrowed `[int]` as keys, and tuples holding maps.

Results (GCC 13.3.0 and Clang 18.1.3): 51 programs (two new: `pairs`,
and `panic_sort_by`, a NaN key compared during the sort), all lowered
functions behaving as the C backend alone, in release and debug builds,
and section 17's parity test passing; in `pairs.fc` all 11 functions
(allocations, bytes and peak equal; 109 retains and 147 releases against
132 and 161). Writing `print(top(words))` through `top_fn__into` closed
the one gap the parity test found, a string allocated that the C
backend writes straight into the line. A new test corrupts lowered
code: pairs of the wrong types, keys that aren't an array, a sorted
array of the keys' type, and a field past the tuple's; each is refused.
Reach: **83 of 140**, up from 77: the six `main`s of
`applications/expense_report`, `applications/ledger`,
`collections/word_frequency`, `playground/03_wordcount`,
`recipes/inventory` and `recipes/reconciliation`. Each gave the same
output as the C backend alone in release and debug builds, by hand,
once. Four allocated the same (and retained less); `word_frequency` and
`03_wordcount` allocated twice more (104 bytes), because NIR builds the
array for `for w in text.words()` where the C backend walks the words in
place. That lowering predates this slice (these functions stopped
earlier before), and no test program has it; it is the next gap to
close, as a word loop in place or a refusal (closed in section 21, in
place). The refusals left are led
by arrays of types NIR lacks (13), `print` of an array (6), sum type and
`[u32]` parameters (4 each) and regions (3).

### 21. NB0 loops over a string's pieces

Section 20 left one gap: NIR built the array for `for w in s.words()`
(and `lines`, `chars`, `split`) where the C backend walks the string
piece by piece with the runtime's `fc_str_next_words` and the others,
so two examples allocated the array and its growth (104 bytes) more.
NIR now walks it the same way, with three operations:

- `StrNone`: the piece, C's `NULL`, before the first;
- `StrNext(op, s, at, piece)`: the runtime's call, which releases the
  old piece, gives the next and moves `at` past it, or returns false
  with the piece none at the end. It changes `at` and `piece` in place,
  so the verifier counts it as setting both wherever it asks what sets a
  register (definitions, the facts' "nothing changes the bound"), and
  its ownership rule needs the piece owned and live, and keeps it so;
- `StrPiece(piece)`: the loop variable, lent (section 17) while the
  piece is unchanged, so no retain or release, as the C backend's
  `FcStr *w = piece`.

A read of a none piece would crash, so the verifier proves there is
none (`crates/nir/src/pieces.rs`): the piece is set by nothing but
`StrNone` and `StrNext`, and each `StrPiece` is in a block entered only
from the true edge of a branch on the piece's last `StrNext`, with
nothing touching the piece before the read. The position needs no
proof: `fc_str_next_words` would read past the string from a position
beyond it (the other three stop there), so the C clamps that one; a
wrong position gives wrong pieces, never a read outside. The string is
read in place unless it is a temporary or the body assigns it, when the
loop holds a reference, as the C backend's does.

Results (GCC 13.3.0 and Clang 18.1.3): 53 programs (two new: `pieces`,
with `break`, `continue`, `return` and an assignment to the string
inside the loop, and `panic_split`, an empty separator), all lowered
functions behaving as the C backend alone, in release and debug builds,
and section 17's parity test passing; in `pieces.fc` all 10 functions
(allocations, bytes and peak equal; 19 retains and 85 releases against
32 and 92). A new test corrupts lowered code: a piece read before it is
given, on the false edge, from a block with another way in, set by a
literal, with a float position, and with a method that gives no pieces;
each is refused. It also starts the words 2^40 bytes past the end: the
verifier accepts that, and under the sanitizers the loop finds no words.
`collections/word_frequency` and `playground/03_wordcount` now allocate
what the C backend does (12 and 13 allocations, 617 and 714 bytes) and
retain and release less, in release and debug builds, by hand, once,
as do the other four examples section 20 reached. Reach is unchanged at
**83 of 140**: these functions were lowered already.

### 22. NB0 printing arrays

Six functions were refused at `print` of an array after section 21.
The C backend writes an array in a line, a `print` argument or an
interpolation hole, with the runtime's formatter,
`fc_fmt(&buf, &ty0, &xs, NULL)`, where `ty0` is a type descriptor it
writes for each array type it formats and names in the order it meets
them, as it names tuple types (section 20). `fastc_emit_c::names` now
reports those descriptors too, and NIR writes an array piece the same
way: the array read in place (a temporary released after the line), the
descriptor of the one HIR array type whose NIR type is the register's.
Arrays of `int`, `float`, `bool`, `str`, records and tuples all format
through it.

A width or alignment (`{xs:12}`) goes to `fc_fmt` as the C backend
passes it. The verifier never allows a narrowed `[int]` in a line,
whose elements aren't `int`s; lowering refuses it first. Still refused:
arrays of arrays (not NIR types).

Results (GCC 13.3.0 and Clang 18.1.3): 54 programs (one new,
`print_arrays`: every element type, an empty array, a temporary, an
interpolation building a string, an array parameter printed, widths, and
escapes in strings), all lowered functions behaving as the C backend alone, in
release and debug builds, and section 17's parity test passing; in
`print_arrays.fc` 4 of 5 functions (one stops at an array of arrays;
allocations, bytes and peak equal; 0 retains and 23 releases against 7
and 23). A new test corrupts lowered code to print a narrowed `[int]`;
the verifier refuses it. Reach: **88 of 140**, up
from 83: the `main`s of `basics/tuples`, `ownership/loops`,
`ownership/moves`, `ownership/reuse` and
`playground/07_value_semantics`, each giving the same output as the C
backend alone in release and debug builds, by hand, once, and
allocating the same (retaining and releasing as much or less). The
sixth function refused at `print` of an array now stops at an
expression statement NIR lacks. The refusals left are led by arrays of
types NIR lacks (13), expression statements other than a call or
`print` (5), and array and sum type parameters (4 each).

## Consequences

- No user-visible change from this ADR. NB-A and NB-B each need an
  accepted ADR or change of their own before anything ships; NB-A's is
  [ADR 0103](0103-fast-builds.md), NB-B's
  [ADR 0104](0104-parallel-release-builds.md).
- The proposal's development and release split is adopted as a
  direction, but development builds come from the C backend first.
- ADR 0071 is unchanged: replacing Rust and replacing GCC remain
  separate problems. NB0's design is a dependency of SH7.
- The C backend has a second consumer: `client view` code runs in the
  browser as the same generated C compiled for wasm32
  ([ADR 0076](0076-ui-execution-boundaries.md)). A native x86-64 or ARM64
  backend does not serve it, so the C backend stays maintained beside any
  native one, and NB0's IR must lower to C as well as to machine code.
- This follows the earlier research rule in
  [semantic-execution-contract.md](../research/semantic-execution-contract.md)
  item 7: keep C as the reference backend, and consider a fast
  development backend only after measuring the C builds.

## Open questions

- Whether NB-B makes the release build fast enough that NB1–NB9 are
  only worth doing for development builds. Measured so far
  ([ADR 0104](0104-parallel-release-builds.md)): 2.3–2.5× faster from
  1.8 MB of function C on four cores, run time unchanged; programs under
  0.5 MB are not helped.
- ~~Whether NB-A should be `-O0` or `-O1`~~: settled by
  [ADR 0103](0103-fast-builds.md), `-O0` after measuring `-O1` and `-Og`.
- How a fact's rule should be written down for facts the checker proves
  (ownership, ranges from ADR 0012) rather than the IR's own shape:
  prototype 1's only rule is re-proved from the IR itself.
- ~~Whether NB-D's facts change run time measurably on real workloads, or
  GCC already finds most of them~~: section 9, `restrict` no; one
  missing check removal, on stores, 1.9× on a vector kernel.
- Whether NB0's IR should be written in Rust first, or in Fastc as part
  of the self-hosting work.
