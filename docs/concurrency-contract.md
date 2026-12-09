# Inherent suspension and structured concurrency — proposed contract

Status: design direction, not implemented or release-certified.

## Semantics

Functions have one source-level calling convention: no mandatory async/await
or exposed futures. Explore optional declaration contracts: plain `fn` infers
suspension, `async fn` permits suspension explicitly, and `sync fn` forbids
suspension transitively. These spellings are provisional. An async declaration
alone neither spawns a task nor requires allocation or suspension. A sync
contract does not imply purity, nonblocking execution or bounded latency.
Explicit contracts are checked against inferred effects and exported interfaces. A call completes before its dependent continuation.
Suspension is an inferred transitive effect, distinct from blocking, I/O,
mutation, failure, allocation and nondeterminism. Unknown foreign calls are
conservatively blocking/effectful. Recursive call groups require a fixed point.
Exported semantic interfaces must include effects; effect changes invalidate
dependent lowering. Separate compilation must not silently change semantics.

Implicit suspension does not imply implicit concurrent execution of effectful
calls. Preserve source evaluation order, failure order and observable effects.
Independent pure total work may be parallelized only with a proof of equivalence
and a bounded cost model. Explicit structured parallel scopes (syntax TBD)
authorize overlapping effectful operations, with documented failure selection,
cancellation and joining rules. No detached tasks by default.

## Lowering and runtime

Non-suspending functions retain direct native calls. Suspending call chains
may lower to resumable frames with explicit live values, continuation state and
cleanup obligations. Compare stackless frames against segmented stacks before
choosing a permanent ABI. Do not expose frame layout in source types.
A scheduler is linked only when needed; start with a single-thread event loop
and a monotonic timer, then readiness-based I/O, bounded blocking workers and
multicore scheduling. No busy polling. Blocking foreign work must not block the
event loop; cancellation cannot promise to interrupt arbitrary foreign code.

Local RC remains non-atomic. Cross-worker transfer requires proven unique
ownership or a safe shared representation; never race ordinary RC or COW.
Suspension preserves live owned values and cleanup on success, error and
cancellation. Do not hold unverified borrows across suspension. Shared mutable
state requires explicit synchronization or isolation. Cancellation is cooperative,
with defined safe points and exactly-once cleanup. Scope exit joins children.

## Implementation gates

1. Effect lattice and call-graph fixed point, including imported interfaces,
   recursion, unknown calls and diagnostic explanations.
2. Resumable lowering prototype, live-value ownership and cleanup verifier.
3. Single-thread scheduler, timer, bounded task admission and cancellation.
4. Native readiness I/O and bounded blocking FFI bridge.
5. Structured parallel scopes and cross-worker ownership verification.
6. Cost-aware pure parallelism, with sequential fallback.
7. Production promotion only after sanitizer, race, fault injection, deterministic
   scheduler and differential tests; measure task memory, idle CPU, throughput,
   tail latency and synchronous overhead against matched Rust/Go implementations.

No claim of superiority before measurements. Preserve current synchronous
behavior and experimental module ABI until each gate is independently validated.
