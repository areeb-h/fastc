# ADR 0035 — Contextual ownership for research continuation frames

Status: experimental implementation, development validated; not production ABI
or release certification. Date: 2026-12-10. Base: `3460f04`.

## Decision and alternatives

Keep one native representation/ownership implementation. A checked-program
continuation entry point obtains layouts, constructors, retain/release operations,
and formatting from the existing C emitter. Bounded, verified expression helpers
remap only their read locals to borrowed parameters. They return owned values
using the existing temporary ledger. Do not maintain a second record/sum/map
layout system inside the continuation emitter.

Keep the existing HFn-only research API and its narrow subset compatible. The
contextual API adds maps with scalar keys, nested arrays, records, sums, tuples,
optionals, and borrowed managed parameters. Both use the same segment/frame
emitter. Refactoring generator construction changes no source calling convention.

Use explicit live bits for owning frame slots, not guessed ownership from zero
memory or a sum tag. Set a bit only after value construction completes. A
final-read alias transfers ownership and clears the source; a still-live alias
retains it. Destruction releases only live slots and clears them. Built-in
zero values make repeated generated cleanup safe; no user destructors or external
handles are supported. Ordinary thread-local reference counts remain non-atomic.

## Lifetimes and layout

Caller arguments are borrowed at initialization and retained into the frame.
The caller may subsequently release or COW-mutate its own reference. Frame and
result storage themselves are caller-provided and must outlive the task. The
scheduler destructor releases values, not that caller-provided storage.

Locals that do not cross suspension remain native segment locals. Their managed
references are released before suspension or terminal exit. Cross-boundary values
remain in aligned C fields. Explicit live bits protect cancellation before any
execution and at a suspension reached before later fields are initialized.
Segments do not suspend inside value construction, so running initialization is
not an externally cancellable state in this single-thread prototype.

```mermaid
flowchart TD
 A["Borrowed caller inputs"] --> B["Retain into frame"]
 B --> C["Run segment"]
 C --> D{"Outcome"}
 D -->|Wait| E["Preserve live slots"]
 E --> C
 E -->|Cancel| F["Drop live frame owners"]
 D -->|Complete| F
 D -->|Typed failure| G["Publish owned error result"]
 G --> F
 G --> H["Receiver takes or drops error"]
```

## Typed failure

The contextual planner accepts an explicit final typed error return. Unknown
calls, propagation/handlers, non-unit results, general branches and loops remain
rejected. Successful completion and failure are distinct scheduler states.
`fc_scheduler_run` reports scheduler execution success; it does not collapse a
failed task into success. Callers inspect the terminal state and result slot.

A caller-owned `generated_result` receives an owning error before frame cleanup.
The frame only borrows the result slot. `generated_take_error` moves its payload
once; generated result/error cleanup clears ownership and is safe to repeat.
Cancellation leaves a result empty. Both single errors and error unions use the
canonical representation. Source line is retained separately in the result;
production async error traces and nested propagation are not implemented.

This separate result ownership follows the existing borrowed-parameter/owned-
return convention. Putting the error inside the destroyed frame would lose it;
retaining all completed frames would delay cleanup and complicate admission.

## Verification boundary

Validate expression/type depth before generic HIR walking or native emission:
64 nested levels, 16,384 value nodes, 4,096 locals/statements in this research
entry point. Verify nominal identities/drop metadata and reject infinite inline
layouts. Array/map indirection permits finite recursive nominal layouts.
Reject unknown calls, mutation, failing inner expressions, arbitrary effects,
invalid reads and unsupported control flow. A rejected program produces no
continuation C, rather than silently taking a synchronous/no-op path.

## Evidence and remaining work

The development gate passes 138 tests, with the two existing ignored native tests
remaining opt-in. The expanded native continuation regression has 12 fixtures,
each compiled/executed under GCC and Clang optimized and ASan/UBSan: 48 successful
native executions. It covers composite ownership, borrowed-argument COW snapshots,
completion, cancellation before execution and after either wait, single/union
managed failures, result transfer and repeated cleanup. The standalone scheduler
lifecycle matrix passes four executions, including exactly-once failed-frame
cleanup. LeakSanitizer is disabled on the process-traced host; Fastc's tracker
remains active in managed native fixtures.

This does not close the entire concurrency milestone. Nested suspending calls,
general CFG/liveness, error propagation, a real language sleep primitive,
production integration, scalable timer queues, nonblocking I/O and structured
concurrency remain open. No new performance or memory-size target is claimed.

Resume validation additionally checks that the scheduler PC matches the frame
checkpoint and that required managed slots are initialized before resumed reads.
The composite fixture runs two isolated invalid-resume cases per configuration;
all eight children terminate with the expected guarded abort.
