# Resource exhaustion and optimization contract

Status: proposed for maintainer acceptance; not a claim of completed implementation audit.

## Decision

Physical resource exhaustion is an execution-environment failure, not a recoverable language-level typed error. Optimizations may eliminate, reduce or reuse physical allocations without reproducing failures of allocations that no longer exist. Successful execution must preserve values, observable effects, evaluation order and deterministic language failures. Checked arithmetic, bounds, invalid sizes and explicit resource limits are not interchangeable with physical OOM and must retain their specified semantics.

## Boundaries

- Do not introduce speculative allocations that cause avoidable failures on otherwise viable paths.
- Preserve deterministic size arithmetic and bounds checks even when materialization is eliminated, unless independently proven redundant.
- Explicit allocator callbacks, externally visible resource accounting, and user-defined limits require effect-aware treatment; do not assume they are unobservable.
- Runtime allocation failure remains fatal through the existing panic path. A single block larger than the machine's physical memory (`_SC_PHYS_PAGES` × `_SC_PAGESIZE`, read once; no limit where the system can't say) is refused by the heap allocator and reported through the same panic, so a request that can never be met doesn't depend on overcommit. Otherwise OS termination under overcommit is outside the language guarantee.
- Debug tracking is diagnostic, not a promise of identical physical allocation counts across optimization profiles.
- Preserve ownership, aliasing, cleanup and failure ordering for all deterministic failures.

## Evidence and remaining audit

`runtime/src/alloc.c` uses fatal panic on failed allocation or resize; Linux mappings and heap allocation can differ in physical resource consumption. The existing generated oracle and golden tests support deterministic failure parity for tested cases. They do not prove all eliminated allocation-size checks or explicit resource effects are preserved. Audit each materialization-eliminating pass against this contract before release. Add deterministic fault-injection tests for runtime allocator failure and size-overflow tests for optimized paths; do not require equal allocation failure indices across profiles.

## Consequence

The compiler may improve the set of resource environments in which a program succeeds. It must not use this freedom to change deterministic language behavior. No runtime or compiler behavior is changed by this proposal.

## Verified allocator evidence

At `6ed762f`, the quick gate passed all ten stages in 86 seconds: 568 native and 566 sanitized runtime checks. Existing deterministic fault injection covers allocation and resize failures; the new tracked resize test verifies failure atomicity, unchanged accounting, successful retry, zero initialization and cleanup. Compiler materialization audit remains separate.

## Capacity guard implementation and validation

Virtual ranges, polynomial reductions, periodic reductions and periodic dot products now use a conservative positive integer count bound of `SIZE_MAX / 16` before eliminating materialization. Fused integer pipelines apply the same bound to source length and evaluate the source once across both paths. This allows for eight-byte elements and geometric growth; rejection retains canonical lowering. The bound is sufficient, not necessary, and does not prove physical allocation success.

Developer-reported Linux x86_64 results: at `3c66688`, `periodic_dot_reference` passed GCC and Clang (2.37s and 2.21s). At `9c508d7`, `predicated_pipeline_reference` passed GCC and Clang (17.88s and 14.51s). These are focused tests, not full release certification. Extreme capacity boundary tests, combined gate and non-x86 validation remain outstanding.

At `cf6ec58`, the developer ran the complete quick golden suite with GCC and Clang: 31/31 passed on each (20.79s and 20.22s), including the failure oracle. The exhaustive success oracle was excluded. Structural assertions were updated to recognize the capacity-guarded runtime fallback rather than the previous preprocessor-only fallback. This is regression evidence, not proof of extreme-capacity behavior or full gate certification.
