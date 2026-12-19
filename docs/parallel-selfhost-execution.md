# Parallel execution, self-hosting and application-driven compiler work

Status: proposed execution sequence on an isolated engineering branch. Base: 9873b087. This is not an implementation or a promotion of a language feature. Accepted ADRs 0107, 0071, 0097, 0064 and 0096 remain authoritative. Do not create a competing scheduler, memory model or IR.

## Ordering and ownership

Maintain three coordinated tracks. Keep changes to shared checker/HIR/runtime contracts serialized; rebase dependent branches before integration. Each slice must include applicable Rust/Fastc parity, negative tests, documentation integrity, security review, and measured evidence. Keep main and release tags unchanged until release qualification. No new external Rust crates without an ADR.

### Track A: C2 -> C4 -> C3 -> C5 -> C6 -> C7

- C2a: inventory C1 frame allocation, cancellation, task lifecycle, HTTP readiness loop and net shims. Preserve direct native code and the existing worker isolation. Define scheduler-owned ready queue, timer heap, I/O registration and exactly-once destruction contracts. Implement deterministic clock/readiness test seam before integrating real epoll.
- C2b: implement bounded ready/waiting tasks, timer expiry, stale-event protection, root/worker budget reservation, chain reserves, and background closes under ADR 0107. Test nested admission, queue exhaustion, disconnects, repeated cancellation and fairness. No detached tasks.
- C2c: integrate non-blocking net and HTTP request roots, max_in_flight, backpressure, 503, deadlines and cancellation. Keep current direct HTTP path for non-suspending handlers where equivalent. Record request frame memory, p50/p99, idle CPU, 100ms-wait scaling and direct throughput against the ADR baseline.
- C4: non-blocking PostgreSQL connection/pool wait and statement state machine. Never hide CommitUnknown under timeout or cancellation; reuse only ReadyForQuery idle; no automatic retry of unknown writes. Fault-inject every state; test 10,000 cancellations, pool exhaustion, exclusive connection/transaction refusal and idempotency reconciliation.
- C3: expose only accepted structured expressions (parallel, parallel for ... limit, timeout, deadline); no required async/await and no spawn. Place-sensitive isolation, unique-before-fork, admission error inference, source-ordered results, fail-fast cleanup and deterministic seeded scheduler. Include parser/checker/formatter/LSP/self-host ports and all ADR refusals. Do not ship syntax until C2/C4 gates pass.
- C5: bounded blocking bridge with verified transfer; do not move thread-affine values. Test cancellation and cleanup even when foreign calls finish late.
- C6: actual CPU multicore execution, not just overlapping I/O. Start with explicit bounded pure array kernels, owner-thread release or verified shared representation as ADR 0107 specifies; avoid global atomic reference counts. Prove disjoint ranges and prevent resizing/retaining during writes. Establish TSan and memory-model tests before enabling work stealing. Measure 1/2/4/8 threads, speedup, RSS, overhead and saturation with matched scalar C/Rust. Numerical NC7 must reuse this mechanism rather than create a separate scheduler. [ADR 0117](adr/0117-std-par.md) (accepted for P0–P2 on 2026-12-19; P0 and P1 implemented, experimental) takes the converse order with the same single mechanism: `std.par`'s thread pool (`runtime/src/par.c`) is the first piece of C6, which C6 then reuses (its open question 3, decided by default pending the owner).
- C7: promotion only after ADR acceptance criteria, full release gate, sanitizers, deterministic/fault-injection stress, security review and documentation audit.

### Track B: self-hosting closure

- B1: complete SH4c and SH4d (generic calls, inferred/propagated error sets, catch and fixed point) in the existing checker port. Inspect current coverage first, do not reimplement completed steps.
- B2: SH4e modules and SH4f domain features in independent slices; close skip rules deliberately with named fixtures, track counts of actually checked functions and files, not just equality of skip output.
- B3: SH4g generic instantiation, specialization and defunctionalization, canonical typed HIR and diagnostic parity.
- B4: SH5 ownership/borrow/region/linear/effect checks. Use shared semantic facts to support parallel place isolation; port new checks in the same batch. Mutation tests must detect missing releases, unsafe escapes and changed diagnostics.
- B5: SH6 semantic optimizations with off switches and independent oracles; SH7 C emission with matched executable output and resource behavior, not textual parity alone where C is structurally different.
- B6: SH8 driver compiles itself using reviewed bootstrap; SH9 stage2/stage3 reproducibility with pinned toolchains and normalized metadata. SH10 remove Rust from normal builds only after equal coverage, correctness and competitive performance. Retain the Rust oracle during migration. C backend remains independent of replacing Rust.
- Parallelize compiler work itself only after deterministic semantic ordering, independent module/function work and measured allocation costs are established. Do not parallelize mutable checker state or alter diagnostic order.

### Track C: application-derived compiler improvements

- T1: inspect assert ... fails lowering in syntax/checker and self-host parser. On unexpected success, drop the returned value exactly once without requiring Log/printability; retain existing failure matching and evaluation count. Include opaque records, arrays, resource-bearing results, unit, incorrect error variants and unexpected success. Verify test failure status and diagnostics.
- T2: audit the borrow rejection from FastBio using a minimized non-sensitive reproduction (not the unavailable local project). Extend field-sensitive provenance and interprocedural return/retention summaries conservatively; unknown foreign calls and opaque boundaries cannot be assumed safe. Include positive fresh record/array construction and negative retained slices, nested aggregates, closure captures, region escape and cancellation. Never remove checks to make the sample compile.
- T3: design shared read-only byte/array views under existing systems-memory and numeric ADRs. Checked offset/length/stride arithmetic, owner lifetime, COW aliasing and no implicit copies. Start with string UTF-8 byte view (not writable), then array and mapped-file views. Specify escape, iteration, suspension, FFI and thread-transfer semantics before syntax. Compare allocations and peak RSS, not only elapsed time.
- T4: NC0/NC1/NC2: inventory exact scalar types, packed layouts and dense storage; implement packed data and checked shape/stride support in the accepted order. Ambiguous DNA bases require separate representation; do not claim all DNA fits two bits.
- T5: SIMD scanning, specialized integer maps and allocation reuse only after profile evidence; preserve collision resistance for untrusted keys and scalar parity for tails/misalignment. Avoid duplicate find_all if find_from already suffices; optimize common primitives instead.
- T6: expand safe C ABI in explicit slices (layout probes, lifetime contracts, zero-copy views, optional foreign dependencies, static/shared exports). Header declarations cannot prove foreign behavior. Reuse numerical buffers for BLAS and later scientific integrations.

## First execution batches

1. Record baseline on a reviewed Linux checkout with GCC, Clang, Rust 1.97 and existing gates. Run scripts/parallel-selfhost-baseline.sh; then full scripts/gate.sh and relevant security workflow. Record exact commit, toolchain, timing, skips and failures.
2. Start C2a/C2b with deterministic tests and no public syntax. In parallel, close the next unfinished SH4 sub-slice. Do T1 on a separate small branch once its lowering is located. Review shared checker contracts before combining.
3. Integrate batches only on actual pass evidence; do not publish 0.2.10 merely because a plan is committed. Use the existing release workflow, attestation, installer/version pins and website deployment after release qualification.

## Evidence requirements

For each batch: commit, compiler and flags, workload, oracle, commands, pass/fail/skip counts, sanitizer and negative-control results, median and spread on matched workloads, peak RSS and allocated bytes where relevant, unresolved limitations. Compare plain direct HTTP, waiting HTTP, database cancellation, scientific kernels and compiler bootstrap separately. A FastBio distinct count is not a frequency map benchmark. A partial self-hosted dump is not a self-hosted compiler. An event loop is not CPU parallelism.

This branch begins with a baseline runner only. No scheduler, borrow checker, assertion lowering, self-hosting port, language syntax, or release is changed by this document. The local FastBio code is not available here. The runner invokes existing tests; it cannot certify release readiness.

## C2a engineering checkpoint (2026-12-17)

The timer heap, indexed readiness FIFO and root/worker reservation ledger now
exist as internal C headers with independent randomized model tests. They are
not linked into the production C1 runtime. No generated code, language syntax,
HTTP path, ABI or self-hosting port changed in this batch. The ledger charges
both limits before admission and consumes a scheduler-owned token on release;
tokens must not be copied and their owners must outlive them. It does not
implement chain-reserve calculation, permit lending, I/O and queue/depth limits,
or task-generation validation. Those are integration requirements, not claims
of scheduler completion. The FIFO and timer queue rely on non-reused tickets.

The owner's WSL log for revision 1a8f29b reports both C1 compiler suites and all
nine existing self-hosting parity scripts succeeded; the testing suite passed
15/15 including the nested opaque-record regression. The eight paired runtime
benchmarks were all inconclusive; no demonstrated regression or equivalence
claim is made. This is evidence for that revision, not this new batch.

Focused validation: CC=gcc bash scripts/test-scheduler-components.sh and
CC=clang bash scripts/test-scheduler-components.sh. Each runs all three
independent models under optimized and ASan/UBSan builds. The branch workflow
runs the same commands. Record actual job results before accepting the slice.
Next: compose these primitives into a deterministic task lifecycle, explicitly
check generation and wake/cancellation transitions, and prove admission
progress before connecting epoll or changing the production path.

## C2b lifecycle checkpoint (2026-12-17)

The owner's WSL run at c6ed77eb reports all 12 component configurations
(GCC/Clang, optimized/sanitized, three suites) passed; 4.8 million model
operations in total. These results apply to the C2a checkpoint only.

task_lifecycle.h now composes the timer heap, FIFO and budget ledger. Its
caller supplies bounded storage and stable root ledgers. Task generations
and wait tickets never wrap; stale events cannot wake a new task or a later
wait of the same task. One dispatch at a time; yield appends to the FIFO;
cancel marks a live task, removes a sleeping timer and wakes a waiter once.
Cancelled tasks may not begin another ordinary wait. Finish requires the
current dispatch, disposes its frame after the adapter has taken the result
and completed cleanup, consumes the reservation and recycles the slot.
The disposal callback cannot reenter the scheduler. Admission failure leaves
ownership with the caller. There are no per-operation allocations.

task_lifecycle.c compares transitions against a flat state-table/array-FIFO
oracle with 200 deterministic seeds and 2,000 operations per seed, checks
queue membership and root/worker accounting after every operation, and
drains every admitted frame. Edge cases include ticket exhaustion, stale
wake, cancellation before dispatch, cancellation during execution, duplicate
completion and reuse. The component runner now includes this suite under
GCC and Clang in optimized and ASan/UBSan builds.

Remaining: adapter for generated C1 frame operations, actual frame-allocation
accounting, explicit cleanup waits, cancellation propagation, chain reserve
lending, I/O registration retirement, admission waiters and epoll. No claims
of production scheduler integration, multicore speedup or completed C2.
Existing direct code and compiler ports are unchanged. Validation of this
checkpoint is pending.

## C2b Linux poller checkpoint (2026-12-17)

Owner WSL validation at 30d21814: all 16 scheduler component configurations
passed (6.4 million randomized operations across configurations); this is
not evidence for subsequent commits.

This batch adds task_epoll.h and task_loop.h. One owner thread manages a
CLOEXEC epoll descriptor, one registration per waiting task, one-shot
readiness and a bounded caller-provided event buffer. Kernel event tokens
pack a slot index and a nonwrapping registration serial; at most 20 slot
bits leave at least 44 serial bits per slot. Old events do not affect a
new wait. ADD failure leaves dispatch running; DEL precedes wake/cancel.
Unexpected retirement/poll failures poison the poller and require worker
teardown, not speculative descriptor reuse. The adapter borrows descriptors:
the caller keeps them nonblocking and must not close or replace them until
retirement. A cancelled wait does not dispose the frame. Closing a healthy
poller requires no active registrations.

Poll turns service due monotonic timers, then a bounded readiness batch,
then newly expired timers. Busy ready queues poll without blocking, idle
workers sleep in epoll until I/O or the next timer, and a stalled task
with no registered work is reported explicitly. Millisecond conversion
rounds up and caps at INT_MAX without overflow; EINTR returns to the
caller to recompute the deadline. The clock is injected, and regressions
or failure poison the poller. Kernel order of simultaneous I/O is not
promised. No request deadline or hard real-time guarantee is inferred.

The new socketpair and poll-turn tests exercise actual Linux epoll,
read/write readiness, hangup, duplicate registrations, stale delivery,
rearm, cancellation, retirement failure, timer/ready ordering, time
boundaries and clock failure. The component runner includes both, with
a 30-second timeout per binary. Validation of this batch is pending.

Generated frames remain deliberately disconnected. Inspection of
runtime/include/fastc/task.h and crates/emit_c/src/frame.rs shows that C1
shares current cancellation, timer and frame-accounting state in one
translation unit; the JSON scratch stack and region allocator also need
a task-context audit. The next integration must preserve these semantics,
including nested calls, cancellation cleanup and result extraction.
Do not simply multiplex existing C1 steps with shared globals. No
production HTTP, C1 code generation, self-host port or release changed.

## C2b execution-context checkpoint (2026-12-17)

Owner WSL validation at 5d4c5921 reports all 24 configurations passed,
including the real epoll and polling-turn tests. No new checkpoint is
certified by those results.

The next slice adds an internal execution-context adapter, deliberately
not yet included by generated code. It exchanges C1 cancellation,
pending timer and live-frame counters at dispatch, preserving the outer
direct state. All nested frame operations and result extraction use the
same root context. A context cannot enter during an active direct loop,
while another context is active or when the outer scratch stack is open.
The worker base allocator is captured outside regions; entry and exit
refuse a changed allocator, rather than allowing a region to cross a
suspension. Existing C1 cancellation injection is reserved for direct
roots; scheduled tests inject cancellation explicitly.

The JSON scratch descriptor can now be transferred between detached task
storage and the original thread-local scratch variable. The decoder's
normal mark/push/take path does not gain a pointer lookup or branch.
Detached empty scratch storage is disposed through the heap. Open
scratch frames must be unwound by the frame's own cleanup first.
The existing thread-local storage remains for ordinary programs.

The new task_context.c tests use hand-written C1-shaped step functions
and the actual task.h and runtime implementation. They interleave 96
roots with nested frames, independent scratch arrays (including spill),
timers, cancellation before and after the first step, successful result
extraction, nested direct calls, outer-state preservation and allocator
guards. The lifecycle owns each admitted wrapper and releases its
reservation only after context disposal. No generated compiler frame or
production HTTP path uses the new adapter yet. The context runner
compiles the native runtime with GCC/Clang and uses FC_DEBUG for
sanitized builds, disabling the frame cache in that configuration.

Remaining integration requirements: actual compiler-generated
start/step/take adapters; admission before allocating root frames; enforce
byte budgets for root/child frames, scratch retention and worker cache;
bounded cleanup and join propagation; audit other global runtime
state, foreign calls and nested direct wrappers that can block. A region
must not span a yield. Do not treat the shared allocator or non-atomic
reference counts as thread-safe. This is single-owner execution,
not multicore. Tests and performance verification are pending.

## C2b generated-frame bridge checkpoint (2026-12-17)

Owner WSL validation at 449d9115: all 28 scheduler configurations
passed, including context switching. The native runtime reported
1569 checks / 0 failures in each of its two ordinary builds and
1567 checks / 0 failures under sanitizers. The intentionally injected
leak-report fixture is expected. These results apply to 449d9115.

The new task_driver.h adapter admits a caller-owned stable descriptor
before allocating the root frame. It defers the generated start callback
until dispatch. Each step enters its isolated C1 context, and routes
FC_WAIT to a timer or FIFO yield; terminal callbacks take/free the root
while the context and reservation are live. Failed admission invokes
no callbacks. Cancellation before first dispatch still executes start
then step, so generated cleanup can run. Invalid internal transitions
fail closed. Callback ownership and non-reentrancy are explicit contracts.

scripts/test-generated-scheduler.sh compiles a small Fastc program with
the real compiler, discovers its generated frame symbol, renames only
the generated C entry point, and appends the C test harness. The fixture
uses an owned Block and a nested sleeping function. The harness compares
direct and scheduled results against independent arithmetic, exhausts
admission, cancels before dispatch and at a suspension, verifies stale
identities cannot cancel a recycled slot, and checks complete frame and
budget cleanup. It runs optimized and FC_DEBUG ASan/UBSan configurations
with GCC/Clang; a dedicated branch CI job runs the same script.

This is opt-in integration, not production code generation: ordinary
programs still emit the existing C1 entry points. The fixture supplies a
conservative reservation of 4096 bytes per root. Actual root/child frame
byte accounting, compiler-computed chain reserves, allocator failure
handling, cleanup waits, joins, cancellation propagation and HTTP
integration remain incomplete. No performance improvement or equivalence
claim is made. New tests must pass before this checkpoint is accepted.

## C2b frame-byte enforcement checkpoint (2026-12-17)

Owner WSL validation at b773322d: all four generated-frame configurations
passed (512 roots). These results predate this checkpoint.

The opt-in FC_TASK_FRAME_BUDGET path charges each live heap frame's
actual rounded allocation size against its admitted root reservation,
including nested resumable calls. It rejects size arithmetic overflow
and aggregate underflow. Each context preserves live/peak charges across
dispatches. The driver rejects an undersized root reservation before
admission and retains the measured peak after disposal. Budgeted frames
bypass the C1 free-list cache, so released bytes do not remain held by
that cache. Ordinary generated code does not define this macro; its
existing allocation path is preserved.

The generated-frame fixture now uses the emitted C frame layouts for its
known call chain rather than a guessed 4096-byte allowance. It checks
exact simultaneous live bytes and terminal peak, including the sleeping
wrapper if present. An intentionally underestimated child reservation
must fail with the specific frame-reservation panic (exit 101), not a
successful result, timeout or sanitizer failure. This is an internal
invariant violation, not a recoverable BudgetExceeded path; the worker
would terminate. The negative control is deliberately isolated in a
separate process.

Limitations: this charges heap frame payload rounded to 16 bytes, not
malloc metadata, C stack frames, task descriptors, owned application
data or scratch memory. It does not prove ownership of arbitrary C
pointers. Compiler-generated chain bounds, recursive admission,
recoverable typed budget failures, bounded cache reuse and hierarchical
permit lending remain to be implemented. No production scheduler or
self-hosting port has changed. No measured performance claim is made.
Run CC=gcc and CC=clang bash scripts/test-generated-scheduler.sh;
both normal and negative controls must pass before acceptance.

## Batch 8: finite chain metadata, first-child lending, and self-hosted graph primitive (2026-12-17)

Owner WSL validation at 39c8dc19: all four generated-frame configurations
passed, covering 512 roots; each underestimated-reservation negative control
exited 101 with the expected diagnostic. Evidence predates the changes below.

The Rust emitter's new frame_reservation module derives a conservative
dependency order from the checked HIR using iterative reverse-edge traversal.
Known acyclic C1 chains have a bound of their own actual rounded C frame
layout plus the maximum child chain; direct nodes have zero heap-frame
weight. Sibling sequential calls share capacity. Generic templates,
recursive cycles, unknown external calls (other than the known sleep shim),
residual function-value/callback operations and regions are conservatively
excluded, and their callers inherit unknown. This is a restricted C1
heap-frame analysis, not proof of all suspension effects or of structured
scope resource requirements. The generated table is evaluated once per
worker, in leaf-first order, with checked size arithmetic; SIZE_MAX is the
unknown/overflow sentinel. The opt-in driver rejects it before admission
and checks that lazy start allocated exactly the declared root layout.

The research-controls compiler recognizes FASTC_RESEARCH_FRAME_BOUNDS=1
only for explain-c. The build/cache path does not run this analysis.
The generated-frame test now consumes emitted bounds, compares against
independent layout and live-allocation measurements, and compares ordinary
C byte-for-byte with metadata removed. It also checks an actual emitted
program with different sibling chain lengths, recursive and mutually
recursive chains, and an unknown foreign descendant.

The existing reservation ledger now lends a first child's whole reserve
from the already charged parent chain. The parent retains its own capacity;
the child can lend a sub-reserve in turn; only the outer token charges the
root and worker. A parent cannot release until its lent descendant has
returned. Invalid splits and duplicate releases are rejected without
changing either ledger. The scheduler must separately enforce generation,
depth, actual child-slot allocation, runnable permits, retained parent
frame limits, structured joins and cancellation. This primitive alone
does not certify deadlock freedom.

Local independent C validation: extracted task_budget.h and task_chain.c
matched repository Git blobs 7f72cd8b7e7e680891e1edc6de784ca2e78f94c8 and
86750443cbd5ec91fa7553411ea1296febc4be39, respectively. GCC and Clang
optimized and ASan/UBSan builds all passed the chain lending model
(200000 operations per configuration). This is targeted evidence, not
full runtime/compiler qualification.

A new Fastc-written dependency closure primitive under compiler/check/
uses flat reverse adjacency storage rather than nested mutable arrays.
The separate script self-host-frame-graph.sh compares its deterministic
order with the Rust emitter's research implementation on all 4096
three-vertex graph/unknown-mask combinations, malformed and duplicate
edges, and a 50000-vertex chain. Rust unit tests independently check
closure against a fixed-point model. The Fastc primitive is not connected
to the production compiler or counted as completion of SH4c/SH4.
No generated-frame or self-hosted graph tests have been confirmed for
this batch yet. The nightly workflow runs all new targeted gates.

Next: integrate the lending ledger with generation-safe task hierarchy,
separate runnable permits from allocated slots, enforce parent and child
limits across actual execution, implement bounded joins/cancellation and
typed impossible-admission errors. Recursive scope bounds via depth
limits, total scratch/application memory budgets and HTTP remain open.
No production scheduler, release, or measured performance equivalence
is claimed.

## Batch 9: structured task hierarchy and generated-child joins (2026-12-17)

Owner WSL validation at ef65025d: all 32 scheduler configurations,
four generated-frame and four compiler-bound configurations, all
underreservation controls and all three Rust graph unit tests passed.
The Fastc dependency order matched Rust on 4096 graph/mask combinations
and the 50000-node chain. CI run 49898087657 also completed all six jobs
successfully, including the nine existing self-hosting parity checks.
These results validate batch 8, not the changes below.

The lifecycle now has a JOIN state and stable generation-checked parent
identities. A task can atomically lend its first child's entire reserved
chain and enter JOIN; independently charged additional children may
be admitted by the owner between dispatches. The worker task ceiling
is clamped to the actual slot capacity, so another root cannot consume
the slots already reserved for an admitted chain. Children attach and
detach using intrusive sibling links. Joining parents remain allocated
but are never dispatched until the last child has disposed its frame
and returned its reservation. Nesting is bounded (default 16 edges
below a root). Failed admission leaves arguments and frame ownership
with the caller. Extra admission WAIT has no implicit queue.

Cancellation walks the structured subtree iteratively in admission order.
It marks joining ancestors but does not resume them prematurely.
The Linux poller retires each descendant's descriptor before marking it
runnable. Failed kernel retirement poisons the worker; a partially
cancelled tree is not treated as successful cancellation. Only after
destroying the poller can the owner drain the remaining tasks without
outstanding registrations. Unrelated roots are not cancelled. Completion
still occurs leaf-first; stale identities cannot cancel recycled slots.

The opt-in driver now admits generated children at a safe step boundary.
The suspended parent's measured retained heap-frame bytes cannot be
lent to the child, whose own context enforces its chain limit. A
manual C1-style parent adapter requests a join; its children are
actual compiler-generated frames. The new harness exercises successful
joins, cancellation during generated child sleeps and impossible
admission delivered back to the parent as an internal outcome (not
yet a language-level typed BudgetExceeded). The old direct driver
remains a wrapper with no join hook. This does not implement parallel
syntax or generated join lowering.

The hierarchy suite covers fully reserved physical capacity, nested
joins, independent sibling reservations, leaf-first disposal, stale
identities, bounded depth, real socket cancellation and partial
retirement failure, plus 1000 reuse rounds. The generated harness adds
24 parent scope rounds to its existing 128 generated root tests.

On the self-hosting track, weighted_bounds in compiler/check/frame_graph.fc
now computes the maximum weighted chain with a ceiling, propagates
unknowns, and rejects overflow without wrapping. The Rust comparison
uses an independent fixed-point oracle for small graphs and a
closed-form result for a 50000-node chain. The existing parity script
checks 4099 canonical output lines, including signed overflow,
invalid weights and malformed edges. This is a research compiler
primitive; Rust still emits target-layout metadata and SH4 remains
incomplete.

Remaining: independent runnable-permit budgets, queued extra admission
and scope limits, error selection and typed failure lowering, recursive
structured-scope bounds, bounded cleanup waits, HTTP integration and
production security/performance qualification. The implemented JOIN
state parks the parent; this is not a separate configurable runnable
permit ledger. All new tests require validation. No change to main,
stable release or production code generation is made.

## Self-hosting as a language improvement feedback loop

Owner direction, 2026-12-17: self-hosting is not a mechanical Rust
translation. Use compiler workloads to discover and remove general
language, library, runtime, and optimizer limitations. Preserve the
existing correctness, security, and no-regression release requirements.

For each obstacle, record a minimal reproducer, affected compiler phase,
measured time/allocation/peak-memory cost where applicable, and whether
the root cause is an algorithm, implementation defect, missing library
primitive, or language limitation. Prefer algorithm/library fixes over
new syntax. Generalize only when justified by reusable workloads.
Language changes must follow the language-change contract, including
Rust and Fastc parity, diagnostics, documentation and negative tests.
Keep the Rust oracle independent; do not change both implementations
merely to make a differential test pass. Retain minimized regressions.

Architecture directions (research targets, not shipped capabilities):
- Compact indexed syntax/IR storage, source spans and safe borrowed
  views; profile arena lifetimes, interning, allocation and COW costs.
- Explicit phase boundaries and immutable interfaces; stable semantic
  identities, deterministic diagnostics and bounded parallel checking.
- Dependency-aware incremental queries with versioned cache keys,
  target/options/import fingerprints, corruption handling and atomic
  publication. Compare incremental output with clean builds.
- Semantic IR independent of C or a future native backend; preserve
  ownership/effects and source provenance through lowering. Validate
  transformations against independent oracles; do not remove checks
  without proof.
- Profile-guided optimization of compiler workloads, bounded scratch
  storage, allocation telemetry and reproducible benchmark corpora.
- Native backend as a separately qualified track: ABI, relocations,
  object formats, debug info, unwind and target-specific correctness.
  Keep the C backend as a portable reference/fallback.
- Reproducible stage-2/stage-3 bootstrap, pinned trusted seed, offline
  builds, cross-target checks and independent bootstrap verification.
  Do not remove Rust until qualification and recovery paths exist.

Measure cold/warm/incremental builds separately, with phase timings,
CPU time, peak RSS, allocations, executable/install footprint and
generated program correctness/performance. Separate Fastc frontend,
optimizer, C emission, external compiler and linker costs. Evaluate
scaling at 1/2/4/8 workers and deterministic outputs. Include hostile
source inputs and resource ceilings. Aspirational 1.5–3x compilation,
3–6x suitable eight-core scaling and 20–50% memory reduction are not
predictions or release evidence. No target justifies weaker safety.

Keep an obstacle ledger with evidence, chosen remedy, rejected
alternatives, parity coverage and measured outcome. Review it at each
self-hosting checkpoint. Do not broaden the current nightly scope into
an unqualified native-backend rewrite; prioritize existing gates and
introduce major architecture changes through reviewed ADRs.

## Long-term competitive position (design objectives, not release claims)

The goal is a practical native language with low developer complexity,
strong checked safety, semantic optimization, predictable resources and
a compact independent toolchain. Use Rust, Go and C as comparative
reference implementations rather than syntax or architecture templates.
The existing foundational principles and accepted ADRs remain authoritative.

- Memory: retain checked ownership and value semantics; measure reference
  counting, COW, allocator traffic, peak retained memory and tail latency.
  Absence of a tracing collector alone is not proof of low memory cost,
  absence of pauses, or memory safety. Explicitly qualify FFI, races,
  resource exhaustion and release paths.
- Concurrency: preserve simple synchronous-looking code and structured
  lifetime/cancellation rules. Measure CPU parallel scaling independently
  of I/O concurrency; include overload, fairness, blocking foreign calls,
  database transaction correctness and bounded cleanup.
- Toolchain: aim for a compact install (5–20 MB is an aspirational target,
  not a limit that can justify dropping checks or diagnostics). Report
  stripped executable, complete installed files, all mandatory external
  dependencies, clean build workspace and deployable artifact sizes
  separately, per target. Self-hosting does not itself remove the C
  compiler/linker dependency. Qualify an independent native backend and
  object/link pipeline separately, with C as a reference/fallback.
- Semantic tooling: make diagnostics, ownership/effect facts, API
  discovery, SQL schema checks and machine-readable compiler interfaces
  useful to both humans and agents. Treat generated code as untrusted;
  require deterministic check/build/test results and reproducible inputs.
- Comparative evidence: benchmark equivalent, verified implementations
  against pinned Rust, Go and C toolchains with comparable safety,
  optimization and dependency settings. Report workloads separately:
  CLI startup, build latency, allocation-heavy JSON, numeric kernels,
  HTTP and database workloads. Include throughput, latency distributions,
  CPU, RSS, output correctness and binary/deployment footprint. Do not
  select only wins or average away a regression. Safety assurance requires
  independent verification and a sustained security record, not benchmark
  rankings or claims of equivalence to another language.

Prioritize a trustworthy core and backend/CLI workloads before broad
domain expansion. Libraries for scientific computing, bioinformatics,
image processing, databases, embedded and inference are future use cases
that need separate correctness and portability evidence. Developer trust,
documentation, compatibility policy, package provenance and independent
adoption are first-class product requirements.

These objectives guide self-hosting obstacle remedies and future ADRs.
They do not expand or relax the agreed v0.3.0 nightly qualification
scope, change language semantics, or declare any competitive result.

## Cross-language research discipline (2026-12-17)

Study upstream developments continuously at engineering checkpoints,
not as a feature-copying exercise. Record source, mechanism, applicability,
alternatives, minimal reproducer and measured outcome before adopting
a change. Preserve Fastc semantics and independent correctness oracles.

Primary references:
- https://docs.python.org/3.15/whatsnew/3.15.html
- https://go.dev/doc/go1.27
- https://blog.rust-lang.org/2026/11/16/enabling-parallel-frontend-on-nightly/

Python 3.15: investigate static elimination of redundant ownership
operations, unique-owner in-place updates, register allocation, CPU
pipelining in byte codecs, initialization dependency pruning, immutable
shared data, profiler/unwind support and stable FFI contracts. Do not
adopt dynamic tracing JIT or LLVM merely because CPython uses them.
Preserve initialization side effects and failure ordering.

Go 1.27: investigate allocation size specialization versus elimination,
portable SIMD with scalar parity, strict streaming JSON, task leak
diagnostics, closure code sharing and generic inference. Evaluate code
size costs and preserve distinct closure identity where observable.
Use established audited cryptographic implementations rather than
inventing primitives.

Rust nightly parallel frontend: benchmark full dependency graphs and
incremental builds, not just isolated functions. Bound total frontend
and backend worker resources together; deterministic diagnostics and
reproducible outputs are correctness requirements, not optional polish.

Further research directions (not verified latest release claims):
Swift ownership and isolation, Zig compile-time evaluation and native
linking, Koka effect analysis, Lean proof tooling, Julia specialization,
and OCaml compact representations. Prefer simple general primitives
and explicit proof obligations to feature proliferation. Research
current primary sources before proposing concrete adoption.

Prioritize measurable obstacles in self-hosting, JSON, scheduler and
native backend work. No automatic expansion of nightly release scope,
no new dependencies or semantics without review, and no performance
or safety claims without evidence.

## C2c transport checkpoint (2026-12-17)

The engineering branch now supports an independent ERR/HUP watch on a
sleeping or ready task. The owner retires the watch before resuming it.
An input half-close wakes reads and leaves a backpressured write asleep.
A full hangup cancels the task through the poller. The internal overload
response includes Retry-After with a one-second delay (ADR 0107 section 7).

The previous checkpoint 7af6618f passed all six nightly jobs. On this change,
GCC 14.2 passed all 11 scheduler component suites in both profiles, including
the blocked writer, timer cancellation and stale registration cases. The
runtime suite passed 1,569 regular checks, 1,569 scalar checks and 1,567
sanitized checks. Local ASan/UBSan used ASAN_OPTIONS=detect_leaks=0 after
LeakSanitizer failed to inspect sandbox threads. The branch workflow retains
its normal sanitizer settings. The generated 503 byte check needs that build.

This is internal Linux scheduler work. No change to shipped std.http, the
compiler, public APIs, syntax, diagnostics, tools, examples or self-hosted
ports. The older checkpoints above describe their individual revisions.

## C2c single-request exchange (2026-12-17)

The internal Linux adapter in runtime/include/fastc/task_http_exchange.h
composes admission, the C1 driver, indexed deadlines and the existing epoll
turn. Each accepted socket holds one request slot, including while reading
a fragmented request or writing a partial reply. The owner passes an absolute
monotonic deadline at admission, before the lazy first dispatch. The worker
reserves the rounded wrapper plus the verified handler chain. Unknown bounds
and configuration errors fail admission. Temporary exhaustion gets one
nonblocking 503 attempt. A short or blocked send is reported separately.
The caller closes every rejected fd and every completed connection.

The fixtures bind the scanner to std/http.c. The adapter passes exactly the
first request to start while the scanner's spans are current. The handler
must capture per-request data before it yields. Each turn performs at most
one 64 KiB transfer. Input and reply buffers have separate caller limits and
must remain valid until completion. The frame charge excludes those buffers,
the descriptor, scheduler tables, scratch and application allocations.
Completion returns the descriptor after frame disposal and release of the
root, worker, gate and lane charges. ERR/HUP on a suspended handler cancels
its task. A TCP FIN alone can also mean the peer still expects a reply, so
the deadline still bounds the wait.

Validation on Linux x86-64 with GCC 14.2 ran all 12 component suites in
scripts/test-scheduler-components.sh at -O3 and under ASan/UBSan at -O1
with local leak inspection disabled as recorded above. The standalone
fixture peaked at 32 bytes of charged frames, including the 16-byte wrapper.
The 32 interleavings each exercise a slow reader, two concurrent handlers,
overload, distinct response bytes, stale delivery, cancellation and reuse.
Additional cases cover registration failure, invalid sizes, EOF, malformed
requests, expiry while queued, reading, sleeping or writing, and a 128 KiB
body under backpressure. The same cases run with the compiler-emitted
scheduled_probe in scripts/test-generated-scheduler.sh. Its frame size and
CI results must be measured separately.

Scope and review at 9dc559dd. This exchange handled one request per fd.
The listener checkpoint below adds accept and shutdown handling. Connection
reuse, route selection, background closes and production integration remain
open. No syntax, public API,
standard module, diagnostic, editor, agent, compiler or port changes apply.
The roadmap and status notes now separate internal C2 from C3 syntax.
Review covered branch changes, the execution plan, ADR 0107, the concurrency
contract, roadmaps, stability and capability metadata, and available README,
agent, benchmark, editor, runtime, HTTP and CLI sources. GitHub code search
returned no indexed results, so a complete checkout audit remains pending
before promotion along with the security review and release gates.

## C2c loopback measurement (2026-12-17)

Run `CC=gcc bash scripts/test-generated-scheduler.sh --http-bench`
or set CC to clang on Linux. The default suites include a four-connection
TCP check. The flag adds the optimized 64-request sweep, which also runs
on GitHub Actions. Only correctness is asserted. Each request uses three
suspensions totalling 100 ms. A single worker accepts a fixed number of
preconnected loopback requests at a time. The harness checks every byte
of each response, the arithmetic result, the frame high-water mark and
that no tasks, registrations, timers, lanes or charges survive.

Wall time covers the entire batch through its last server write. Request
percentiles use nearest rank from admission through the final server write.
They exclude time queued before admission. TCP setup, initial client writes
and final client verification are outside both measurements. CPU time is
for this one process during the batch. Linux max RSS is cumulative for the
process. Descriptor and per-slot table sizes are separate from live frames.
The harness holds 64 preconnected peers even at lower concurrency.

Five local GCC 14.2 -O3 runs of the **standalone C fixture** on Linux x86-64
gave these medians and observed wall ranges. It uses 32 bytes of charged
frames. At revision 9dc559dd both compiler-generated CI jobs independently
reported 224 bytes for the earlier generated fixture in both profiles.
Measure the current generated fixture separately.

| Active limit | Batch median (ms) | Range (ms) | CPU median (ms) | Median of admitted p99s (ms) |
|---|---:|---:|---:|---:|
| 1 | 6431.144 | 6429.115–6458.638 | 15.135 | 102.297 |
| 8 | 804.412 | 803.876–805.160 | 2.316 | 100.686 |
| 64 | 101.055 | 100.926–101.476 | 0.799 | 101.047 |

All five runs reached the configured number of simultaneous sleepers.
Process max RSS ranged from 912 to 940 KiB. The local standalone fixture
also passed the optimized and sanitized loopback checks with the sandbox
limitation described above. These results show overlapped waits on one
worker. They do not measure the production server, direct throughput,
end-to-end latency, CPU parallelism or a comparison with another release.
The four-worker and no-regression gates in ADR 0107 remain open.

## C2c listener and shutdown checkpoint (2026-12-17)

The opt-in Linux listener in runtime/include/fastc/task_http_listener.h
uses the same poller and FIFO as its request tasks. Provision one extra
control slot and one extra lane when using permits. This listener holds
no C1 frame. The owner supplies separate stable bindings, each with a
bounded input buffer and application state. Reset the application state
after completion, before the next turn. A turn dispatches at most one
accept or request step. The listener borrows the listening socket and
closes each accepted socket exactly once. Admission failures never enter
a pending queue. A hard accept or rearm error stops new admissions and
leaves existing requests able to finish. A failed poller still requires
worker teardown.

The owner can stop admission, drain existing tasks and escalate to forced
cancellation. Drive the same worker to idle before releasing storage.
This is an internal one-request-per-connection adapter. The standard
server, public options, source lowering, editor, examples, agent guidance
and machine-readable API status are unchanged. It uses the existing
std.net accept shim and std.http parser in the integration tests.
It does not yet route production requests, implement keep-alive, track
background cleanup or qualify production worker pools. The existing audit and
security review requirements still apply.

GCC 14.2 passed the 12 component suites in both local profiles, with the
same local leak-inspection limitation. The listener suite now covers 16
real loopback TCP rounds of admission while a handler sleeps, overload
bytes, late events after reuse, graceful drain and forced cancellation.
It also checks a blocking listener refusal, a simulated accept error and
a real failed rearm after accept. Three more optimized executions passed
with the process fd limit set to 20.

The [624a34c8 measurements](https://github.com/areeb-h/fastc/actions/runs/49945267490)
used preconnected sockets, before this listener change. One optimized CI
run per compiler with 64 requests and the generated 100 ms handler gave
the following batch times in milliseconds.

| Compiler | Limit 1 | Limit 8 | Limit 64 | CPU at 64 | Admitted p99 at 64 |
|---|---:|---:|---:|---:|---:|
| GCC | 6424.459 | 804.063 | 101.450 | 1.280 | 101.446 |
| Clang | 6421.156 | 803.972 | 101.749 | 1.516 | 101.743 |

Both saw 64 simultaneously sleeping handlers. The timed fixture, which
computes its delay per call, peaked at 240 charged frame bytes per request.
On these runners the exchange descriptor took 432 bytes and scheduler
tables 340 bytes per provisioned slot. These numbers exclude buffers,
sockets, shared state, application data and allocator overhead. A single
run on shared CI provides no controlled regression or release evidence.

## C2c shared TCP listener checkpoint

A full worker can accept and reject a connection even when another
process has free slots on the same listener. In a local standalone C
probe at 57d397f6, four workers with 16 slots each served 198 out of
320 requests across five batches of 64. The other 122 received HTTP 503.

The internal Linux listener now supports an optional capacity hint.
The supervisor passes each process the same nonblocking listening socket
and a dedicated anonymous read/write file (one memfd per listener group).
Keep one descriptor for that file in each worker until shutdown. Closing
any alias in the process drops its POSIX record locks. A worker with room
holds a nonblocking read lock on byte zero. It withdraws the lock on
saturation or stop. The kernel releases it on exit. No Fastc values or
request buffers cross process boundaries.

A full worker checks for another holder before accepting. If a peer has
room, it leaves the connection queued, sleeps for one millisecond on the
scheduler and rechecks readiness. After eight deferrals it attempts an
accept even with a stale hint. This bounds retries, without promising a
wall-clock limit or perfect balancing. Local admission still enforces all
budgets. With no spare peer, overload follows the existing 503 path.

Run `CC=gcc bash scripts/test-generated-scheduler.sh --http-bench` on Linux
with Python 3.9+ for both the preconnected sweep and a four-process run
using the emitted handler. The latter includes connection setup, checks
every response and reconciles worker counts. The handler sleeps for 100 ms.
On the local standalone C fixture the new harness observed the following
totals over 20 batches per size.

| Requests per batch | HTTP 200 | HTTP 503 | Median batch ms |
|---:|---:|---:|---:|
| 48 | 960 | 0 | 105.597 |
| 64 | 1280 | 0 | 107.056 |
| 80 | 1280 | 320 | 107.551 |

A repeat served 1279 of 1280 requests at 64 per batch, with one 503.
Both other response counts were unchanged. The hint can reduce premature
rejections but cannot guarantee their absence. Separate pipe-synchronized tests
exercise handoff, worker exit, a stalled peer and shutdown during deferral.
Local GCC optimized and ASan/UBSan runs passed with local leak detection
disabled. The public std.http server, source language, compiler, examples,
editor and agent contracts remain unchanged. These internal tests provide
no release qualification for keep-alive or production worker pools.

## C2 request tasks in std.http (2026-12-17)

Production C2 integration took a different route from the C exchange
above: std.http's own Fastc loop parks and resumes request tasks through
std-internal builtins, so there is one server loop and the C exchange in
`runtime/include/fastc/task_http_*.h` is not used by std.http. It stays
research, checked by `scripts/test-generated-scheduler.sh`; whether to
keep or remove it is open. What was built, measured and left for later is
ADR 0107's *C2 implementation record, first part*.

### Request limits on the engineering branch

The [generated-frame jobs at bc96183b](https://github.com/areeb-h/fastc/actions/runs/50012328099)
passed the 11 server tests, seven request-task tests, four std documentation
tests and three library recipe tests with both GCC and Clang. That revision
shared the admission timestamp across a poll batch. The follow-up reads
the monotonic clock separately at admission and before each resume.
See [ADR 0107](adr/0107-structured-concurrency.md#c2-engineering-integration-2026-12-17)
for the defaults, scope and remaining work.

Run `CC=gcc bash scripts/test-scheduler-components.sh` for the runtime
checks. In the local optimized and ASan/UBSan runs the request table
completed 76,800 tasks, cancelled 25,600 and released all 102,400
reservations per run. Local leak detection was disabled.
`CC=gcc bash scripts/test-generated-scheduler.sh` exercises the live
server with research controls disabled for the HTTP tests. Repeat both
commands with `CC=clang`. The preconnected burst verifies response bodies
and prints elapsed time. It is a concurrency check, not a throughput gate.

At [fb5472c7](https://github.com/areeb-h/fastc/actions/runs/50014078742)
the two generated-frame jobs passed 11 server tests, 11 request-task
tests, two worker tests, four documentation tests and the embedded recipe
check. All 109 status entries agreed. One worker answered 128 preconnected
requests with a 100 ms sleep each in 102.87 ms on GCC and 103.18 ms on
Clang, one batch per shared runner. The runtime jobs passed the 102,400
reservation test in both profiles with both compilers.

The additional route-table test in `crates/cli/tests/std_http_workers.rs`
keeps two sockets per worker, identified by PID. Four workers can each
park a request when `max_in_flight` is one. The other socket must get 503
with a retry hint and then succeed on the same worker when its slot is
free. This tests per-worker admission independently of how the kernel
distributes new TCP connections.

The API review covers server and worker declarations, ADRs 0046, 0048
and 0107, the feature matrix, roadmap, stability guide, quickstart,
embedded recipe and generated std documentation. The new options use
existing named integer arguments. Syntax, editor grammar, CLI flags and
diagnostic schemas stay unchanged. API discovery reads the declarations
from std.http. Its capability remains experimental. The GCC job at
fb5472c7 listed tracked references to the entry points, limits and
request tasks across the checkout. Website onboarding files are pinned
to v0.2.9, and benchmark reports describe earlier runs. Neither describes
the new options. A full release audit,
security review and controlled performance checks are still required.
