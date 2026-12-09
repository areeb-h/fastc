# Contextual continuation ownership checkpoint

Date: 2026-12-10. Main source baseline: `3460f04`.

The checked-program API is `fastc_emit_c::continuation::emit_timer_task_in_program`.
It builds on the existing straight-line planner and canonical emitter; the old
HFn-only API remains compatible. The timer remains a trusted research marker.
This does not enable source `sleep`, production task spawning, or arbitrary async
calls. Unsupported bodies return `None` before any C is published.

## Completed in this batch

- Canonical layouts/constructors/retain/release/formatting for nested arrays,
  scalar-key maps, records, sums, tuples and optionals.
- Float, bool and fixed integer frame fields exercised across repeated waits.
- Borrowed parameter capture with an owning frame reference, checked against a
  caller COW mutation and immediate caller release.
- Final-read ownership transfer and retained live aliases; native local storage
  when no suspension crosses a local's lifetime.
- Explicit owning-slot initialization bits, with cleanup only for live fields.
- Cancellation before execution, after the first wait and after the second wait;
  later fields are not assumed initialized. Repeated terminal cleanup is safe.
- Terminal typed failure, distinguishing `FC_FAILED` from `FC_DONE`.
- Caller-owned single-error/error-union result, ownership transfer out of the
  result slot, and idempotent result/error cleanup after frame destruction.
- Bounded value/type validation before generic recursive HIR inspection;
  invalid nominal metadata and infinite inline layouts fail closed.

```mermaid
stateDiagram-v2
 direction TB
 [*] --> Ready
 Ready --> Running: dispatch
 Running --> Waiting: suspend
 Waiting --> Ready: deadline
 Running --> Done: complete and drop frame
 Running --> Failed: publish error and drop frame
 Ready --> Cancelled: drop captured owners
 Waiting --> Cancelled: drop initialized owners
 Done --> [*]
 Failed --> [*]
 Cancelled --> [*]
```

The scheduler still runs tasks cooperatively on one thread. Running constructors
are not cancellation points; external cancellation is accepted only in ready or
waiting states. Result storage and frame storage are supplied by the native
caller and must outlive the task. Built-in managed values have no observable user
finalizers, external handles or atomic reference counts in this subset.

## Validation

| Command | Completed evidence |
|---|---|
| `bash scripts/gate.sh --dev` | 138 passed; two existing opt-in tests ignored; Clippy passed |
| `bash research/continuations/test.sh` | GCC/Clang optimized and ASan/UBSan: four lifecycle executions passed |
| `cargo test -p fastc_emit_c generated_c_executes_with_native_scheduler -- --ignored --nocapture` | 12 fixtures × two C compilers × optimized/sanitized: 48 native executions passed |
| `CC=gcc cargo test -p fastc --test module_run` | 16 passed |
| `CC=clang cargo test -p fastc --test module_run` | 16 passed |

On this process-traced host, `ASAN_OPTIONS=detect_leaks=0` is necessary because
LeakSanitizer cannot operate under tracing. ASan/UBSan remain enabled in the
native matrix; managed fixtures initialize/finish Fastc's own allocation tracker.
The scheduler descriptor is 40 bytes on this host, excluding frame, result,
allocation metadata and caller-owned storage. No new speed, memory target or
release-certification claim follows from the validation.

Exact expected output checks retained snapshots and repeated resume values.
Failure fixtures inspect payload contents after failed-frame destruction, move
the payload to its receiver, and repeat cleanup. The development unit tests also
reject mutation, unknown calls, mistyped layouts, invalid nominal identities,
uninitialized reads, and excessive expression nesting.

## Remaining implementation boundary

The contextual subset is unit-returning, straight-line and explicitly bounded.
A typed failure may be the final statement; inner failure propagation/handlers are
not implemented. General branches/loops, recursive/nested suspending calls,
production error traces, language-level timer primitives and native scheduler
linkage remain open. The next batch must establish a real suspension operation
and a fail-closed calling convention; marker execution is not language support.
Scheduler queues, scalable timers, readiness I/O, structured scopes, multicore
ownership and full release/performance certification remain later milestones.

See [ADR 0035](../../docs/adr/0035-managed-continuation-ownership.md) for why result
ownership is separate from frame ownership and why canonical layouts are reused.

Resume validation additionally checks that the scheduler PC matches the frame
checkpoint and that required managed slots are initialized before resumed reads.
The composite fixture runs two isolated invalid-resume cases per configuration;
all eight children terminate with the expected guarded abort.
