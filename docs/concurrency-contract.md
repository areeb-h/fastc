# Inherent suspension and structured concurrency — proposed contract

The design that implements this contract is accepted in [ADR 0107](adr/0107-structured-concurrency.md) (2026-12-15, after two owner reviews the same day; slice C1, the production suspending lowering with no new syntax, implemented 2026-12-15; C2's request tasks in std.http implemented 2026-12-17, the rest of C2 open): structured `parallel`, `parallel for … limit`, `timeout` and `deadline` scopes, budgets shared by nested scopes, and slices C0–C7 built in the order C1, C2, C4, C3, C5, C6, C7.

Status: execution-effect analysis and source declaration syntax development-validated at d3023e8. Research-only generated frames/scheduler cover repeated suspension, contextual managed ownership and terminal typed errors (M10.41). M10.42 connects an opt-in source sleep binding, sync contracts and bounded call fusion to that scheduler. Since ADR 0107's slice C1 (2026-12-15) production builds lower every function that can reach std.time's `sleep` to a stackless frame with one root task (`crates/emit_c/src/frame.rs`); since C2's first part (2026-12-17, ADR 0107's *C2 implementation record*) a std.http handler that sleeps runs as a request task, parked while it waits so its worker serves others, cancelled when its client goes away or its deadline passes. The engineering branch bounds each worker's parked handlers and reserves each request's sequential frame chain before dispatch. A parked handler reaching its deadline is cancelled and gets a best-effort 504. Nested budgets, background closes, suspending I/O and stable concurrency primitives remain pending.

Data parallelism over arrays (`std.par`, ADR 0064 section 7) is designed in [ADR 0117](adr/0117-std-par.md), accepted for P0–P2 on 2026-12-19, with P0 and P1 implemented (experimental): a module of functions, not syntax, whose workers have no effects and never change a reference count another thread can reach.

## Semantics

Functions have one source-level calling convention: no mandatory async/await
or exposed futures. Adopt optional declaration contracts: plain `fn` infers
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

## Selected execution policy

Use stackless, compiler-generated continuations as the first prototype, with
frame elision, direct calls for proven non-suspending paths and a synchronous
completion fast path. Segmented stacks remain a benchmark alternative, not a
second public execution model. A public async contract conservatively permits
suspension even if the current implementation never suspends; callers compiled
against that contract must remain correct after a body-only change. Direct-call
specialization requires a recorded dependency on the stronger body proof.

Separate may-suspend from may-block. A sync function may block; scheduler
workers must reject or offload blocking operations. Do not silently offload
thread-affine foreign calls. No implicit spawning on ordinary calls. Explicit
structured scopes bound child count, join on exit, cancel siblings on failure,
and preserve cleanup before returning. Failure selection policy must be specified
before implementation; cancellation does not roll back external effects.

Use a single-thread scheduler first; cross-worker scheduling is gated on
ownership transfer verification. Prefer readiness I/O on supported targets,
with platform-specific backends behind a common contract. Fairness requires
bounded cooperative work or explicit safe points; never promise preemption of
arbitrary native calls. Measure against equivalent synchronous and asynchronous
baselines, including frame size, allocations, throughput, tail latency, idle CPU,
and cancellation latency. No fixed performance superiority claim.

## First compiler implementation boundary

ExecutionLowering classifies checked functions as Direct or Resumable from the transitive suspension fixed point. suspension_contract_violations checks explicit HIR-indexed no-suspension contracts; blocking alone is not a violation. Both APIs reject mismatched tables. Regression tests cover recursion and transitive contract violations. These APIs are connected to source sync contracts. Since ADR 0107's slice C1 (2026-12-15) the contracts are seeded with the one suspension point that exists, std.time's `sleep`, and the same classification (`fastc_check::suspension`) chooses which functions the emitter lowers to stackless frames, so a `sync fn` is refused exactly when its lowering would be resumable.


## Source syntax and implementation status

Plain fn infers execution effects. Contextual sync fn and async fn declarations parse without reserving those words globally. Explicit async permits suspension but does not itself spawn or force allocation. Public async ABI stability and generic contract propagation require further verification.

Proposed structured syntax (not implemented):

```fastc
fn dashboard(id: int) -> Dashboard ! {
    (user, orders, balance) = timeout(3.sec) {
        parallel {
            users.find(id)?
            orders.find_all(id)?
            accounts.balance(id)?
        }
    }
    Dashboard(user, orders, balance)
}
```

Parallel iteration preserves input order. Optional parallel(limit: 32) bounds concurrency. Race returns the first successful result and joins cancelled siblings; all-failure selection remains to be specified. Duration suffixes ns, us, ms, sec, min, hour are proposed typed values. sleep and yield suspend cooperatively. Channels are bounded by default; atomic and shared APIs require explicit synchronization. Named parallel results remain optional future syntax. No mandatory await, detached tasks or exposed continuation types.

## Next implementation batch

Superseded by ADR 0107's slices. C1 (done 2026-12-15) is the production lowering with one root task: live owned values preserved across suspension, exactly-once cleanup at every resume point. C2 adds the scheduler with timers and `epoll` and runs several tasks: since 2026-12-17 std.http's request handlers are tasks with overlapping timers (`crates/cli/tests/std_http_tasks.rs`); anywhere else a sleeping task still makes the thread wait, as before.

See roadmap M10.27 for milestone exit criteria and CI status.


## Contextual ownership research checkpoint

See [ADR 0035](adr/0035-managed-continuation-ownership.md). The contextual emitter
shares canonical managed layouts and records initialized owning slots. It retains
borrowed inputs, transfers last-read aliases, minimizes persistent local storage,
and preserves owning error results across failed-frame destruction. This is not
an exposed source future/borrow type or general suspension ABI. The old HFn-only
research entry point remains narrow. Branches, loops, nested suspending calls and
inner typed-error propagation remain rejected; production lowering must not treat
unsupported suspension as a synchronous no-op.

The M10.42 opt-in research source runner now binds `sleep(int)`, infers transitive
suspension, verifies `sync fn`, and fuses supported acyclic unit calls before owned
frame lowering. It executes one root task using the research timer scheduler.
This is not a stable language intrinsic, module ABI or production CLI feature;
see [ADR 0036](adr/0036-source-continuation-integration.md) for its exact boundary.

M10.43 adds supported owned results to bounded source call fusion: an entire
local binding or terminal return may call a suspending value-returning function.
Arbitrary nested expression calls and typed-error propagation remain rejected;
see ADR 0037. This does not change the production ABI.

M10.44 lets a direct main coexist with unreachable suspending functions: the
experimental source runner prunes the checked call graph before direct emission.
Type checking and sync contracts still apply to unused declarations. No scheduler
is linked on this path; this is not exported module reachability or a new ABI.

M10.45 adds experimental acyclic `if`/`else` suspension and joins, including nested
branches and canonical short-circuit conditions. Initialization is intersected
across incoming graph edges. The graph frame conservatively retains initialized
owners until terminal cleanup. Loops/backedges, early arm returns, mutation and
typed propagation remain unsupported; see ADR 0039. Production ABI is unchanged.
