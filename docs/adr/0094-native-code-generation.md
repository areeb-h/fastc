# ADR 0094: Native code generation without GCC, measured first (NB)

- **Status:** Proposed 2026-12-15. Research direction only: nothing is
  implemented, no command or flag exists, and the C backend stays the
  only backend.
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
build competitive with `-O3` needs the analyses that take GCC 8 s;
writing them in Fastc would make them Fastc's, not free. And a faster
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
| NB0 | A typed low-level IR, research only, produced beside the C and checked against it | Kept from the proposal. It is the precondition for any native backend. It must be decided before SH7 (porting C generation to Fastc) starts, so SH7 ports the right target. |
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

### 3. What stays out of scope

- Removing GCC or Clang from release builds. That needs `-O3`-class run
  time, and the measurement says that is most of GCC's cost.
- Replacing the C runtime. It keeps building with a C compiler, or ships
  prebuilt; a native backend links against it.
- The proposal's long-term targets (20 ms small builds, `-O3`-competitive
  code, a 10 MB installation, zero external compilers) are recorded as
  research targets, not commitments, and none is claimed.

## Consequences

- No user-visible change from this ADR. NB-A and NB-B each need an
  accepted ADR or change of their own before anything ships.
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

- Whether NB-B's parallel units make the release build fast enough that
  NB1–NB9 are only worth doing for development builds.
- Whether NB-A should be `-O0` (fastest build) or `-O1` (1.27× rather
  than 2.64× slower code, at 2.6× the build time of `-O0` on this
  program).
- Whether NB0's IR should be written in Rust first, or in Fastc as part
  of the self-hosting work.
