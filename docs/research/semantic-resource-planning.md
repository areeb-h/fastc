# Semantic resource planning

2026-12-09 — research proposal; not an accepted semantic ADR or implementation claim.
Fastc is the sole active language project. Existing charter, accepted ADRs and
application milestones remain authoritative. Do not delay modules indefinitely.

## Research baseline

Primary references:
- [Perceus, PLDI 2021](https://doi.org/10.1145/3453483.3454032): precise RC, reuse and specialization. Garbage-free result depends on stated assumptions including cycle freedom.
- [Lean reference counting](https://lean-lang.org/doc/reference/latest/Run-Time-Code/Reference-Counting/): borrowing elides count updates; reuse depends on uniqueness.
- [Swift SIL ownership](https://github.com/swiftlang/swift/blob/main/docs/SIL/Ownership.md): ownership invariants verified in SSA; [ARC optimization](https://github.com/swiftlang/swift/blob/main/docs/SIL/ARCOptimization.md) reasons about count identity.
- [MLIR bufferization](https://mlir.llvm.org/docs/Bufferization/): destination-passing operations, conflict analysis, in-place buffers; [deallocation](https://mlir.llvm.org/docs/OwnershipBasedBufferDeallocation/) is a distinct ownership pass.
- [WASI capabilities](https://wasi.dev/security): resource handles and deny-by-default authority, not automatic native sandboxing.

These are targeted research/documentation references, not exhaustive source audits
or a novelty search. Further comparative work: Rust MIR/drop elaboration,
Go escape analysis, Pony reference capabilities, Futhark fusion, region
inference, reproducible builds, translation validation. Reuse insights rather
than replicate language-level policies.

## Hypothesis

Optimize the lifecycle of a computation jointly: whether a logical value must
exist, its layout, lifetime, aliases, escape, effects, failure edges, and cost.
Reference counting is one lowering choice, not an obligation for every value.
A shared fact model plus small independently verified passes is preferable to
a monolithic planner. No new production execution engine.

### Facts and candidate strategies

Range/shape; liveness including exceptional edges; alias/escape; effects;
representation compatibility; initialization; target/cost. Unknown facts
must conservatively reject transformations. Distinguish must/may facts,
invalidate after mutation and calls, merge conservatively at control-flow joins.
Start intraprocedural; interprocedural summaries only after modules and call
contracts settle.

- Eliminate or virtualize values only with observational-equivalence proof.
- Inline/register/stack only when size, alignment and lifetime are proven.
- Unique heap allocation and direct drop when no alias/escape requires RC.
- Shared values use existing RC/COW; no mutable buffer shared between logical values.
- Bounded regions only when all lifetimes and cleanup edges fit; do not retain
  dead large objects unnecessarily.
- Reuse a dead compatible allocation only when size, alignment, initialization,
  destructor and alias conditions hold.
- Transfer or share across threads only under future concurrency ADR.
- Physical width, arithmetic width and reduction width independently proven.
- No dynamic layout promotion until an ADR defines costs, aliases and failure.

Cost estimates rank legal alternatives only. Never select an unsafe plan due
to estimated performance. Avoid speculative guards on effectful or failing work.
Resource exhaustion semantics remain open and block affected graduation.

## Candidate ownership verification

For a future lowered CFG, describe resource states (uninitialized, live unique,
live shared, moved, released) and permitted transitions. A verifier checks
borrow validity, matching cleanup obligations at exits, no use-after-move,
and no escaped stack/region storage. Treat this as a restricted prototype,
not a complete proof of arbitrary C or a rewrite of today's HIR. Prove or
conservatively refuse at joins, loops, exceptional returns and foreign calls.
Keep compiler implementation and independent oracle distinct.

## Authority and packaging

Future static effect inference plus scoped runtime handles and platform
isolation; authority manifest records permitted effects and trusted foreign
dependencies. Build policy is separate from runtime policy. FFI is a trust
boundary; arbitrary native code is not constrained by static effects.
OS-enforced isolation is platform-specific and needs a threat model.
Source-only dependency packages, pinned hashes, build input closure including
C compiler/linker/runtime, deterministic artifacts, SBOM and provenance.
Hash pinning establishes integrity, not package trust. Do not claim
reproducibility before two clean builds match. No new package syntax proposed.

## Research and delivery gates

R0: independent stage-major integer pipeline oracle and generated differential
tests; exact successful output, failure order, diagnostics and exit status.
R1: resource exhaustion ADR; proof engagement/rejection and sabotage tests;
graduate existing passes individually under charter.
R2: inventory existing emitter ownership operations and instrumentation.
Measure allocations, allocated bytes, peak live bytes, retains/releases,
copies, reuse, CPU time and RSS; compile-time and binary size too.
R3: restricted local lifetime/escape summary and verifier prototype;
compare unique heap, stack and existing RC/COW on identical semantics.
R4: destination-aware reuse and bounded region candidates, only after R3.
R5: cross-function summaries after modules; authority and packaging after
interop contracts. No blanket new IR or ABI transition.

Each candidate requires independent correctness evidence, GCC/Clang,
debug/release, sanitizer and negative tests, plus matched representative
benchmarks. Test aliasing, conditional exits, allocation failures, zero
length, overflow, nested collections, recursive calls and foreign boundaries
where applicable. Separate allocation-elimination benefits from codegen
benefits. Measure CPU instructions/cycles, cache behavior and energy when
available; report unsupported counters honestly. No claim of superiority
over Koka, Lean, Swift or Rust before matched results.

Next action is R0, not a new allocator. This research must support the
existing HTTP/JSON/SQLite service milestone rather than replace it.
