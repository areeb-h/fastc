# ADR 0037 — Owned results in fused continuations

Status: experimental extension of ADR 0036; no production calling-convention change.
Date: 2026-12-10.

## Decision

Allow a bounded, acyclic, straight-line source function to suspend and return a
supported value. Expand a call only when it is the entire value of a local
binding or terminal return. Bind the terminal value to a fresh owned result
local, then pass its local expression to the caller. Existing final-read alias
transfer moves the reference; later live aliases retain through the canonical
emitter. No second reference-counting or result-layout implementation is added.

| Phase | Ownership rule |
|---|---|
| Argument binding | Preserve source order; retain or move according to later reads |
| Suspension | Keep live argument/local owners in the continuation frame |
| Terminal result | Construct an owned canonical value exactly once |
| Caller binding | Transfer the result's final-read ownership |
| Later cancellation | Destroy each initialized frame owner once |

This supports scalars, strings and canonical composite values, including records
with nested arrays. A returned parameter can stay live in the caller; a nested
return can forward the result without a separate child-frame ABI. Existing
expansion budgets include synthetic result locals and statements.

## Evaluation order and alternatives

Do not lift arbitrary inner calls out of expressions. In `1 // divisor + count()`
a preceding division failure must happen before `count()` and its effects.
General expression lifting requires explicit ordered temporaries/control flow;
it remains rejected, including calls inside arguments or constructors. The
negative regression uses a dynamically bound divisor, so type checking succeeds
and the unsupported-expression diagnostic comes from continuation lowering.

Independent child frames with an owned result slot are still needed for general
recursion, branches and propagated errors. For the bounded fused subset, an
ordinary owned local is sufficient and reuses existing initialization/liveness
checks. This does not establish a production async result ABI.

## Evidence and limits

`research/continuations/results.fc` exercises returned heap strings, returning a
parameter while the caller still uses it, records containing arrays, a forwarding
return and a scalar result used as a timer duration. It calls the same functions
with different arguments and verifies exact output. A second native driver runs
the identical generated frame, cancelling before execution and after each of
seven suspension boundaries. It repeats cleanup and enables runtime allocation
tracking. These two fixtures extend the native matrix from 84 to 96 executions:
16 fixtures x GCC/Clang x debug, optimized and ASan/UBSan configurations.

Typed result errors/propagation, early control-flow returns, branches, loops,
recursive calls, general expression calls and source task spawning remain open.
The direct synchronous emitter is unchanged. No performance or release claim.

Completed validation: 145 development tests, 96 native executions, four scheduler
lifecycle executions and 16 module tests per compiler passed. LeakSanitizer is
disabled on the process-traced host; ASan/UBSan and Fastc tracking remain active.
