# ADR 0036 — Bounded source-to-continuation integration

Status: experimental, opt-in; no stable CLI or production ABI change.
Date: 2026-12-10. Builds on ADR 0035 / M10.41.

## Decision

Connect the existing parser, checker, execution-effect fixed point, contextual
ownership emitter and cooperative scheduler in one research source compiler.
The entry point is `continuation::pipeline::emit_source`; the executable example
and `research/continuations/run-source.sh` make the result directly runnable.

In this entry point only, reserve `sleep(int)` and bind a compiler-supplied AST
signature before name resolution. Seed its execution effect as suspending after
checking. Bind explicit synchronous contracts by resolved function name,
including specialization copies, and reject direct or transitive suspension.
The signature's empty body is never used to execute sleep: every supported sleep
call is lowered to the checked timer transition. Ordinary compiler invocations
are unchanged and do not acquire this intrinsic.

Fuse acyclic, straight-line, unit-returning calls into one continuation. Each
invocation receives fresh local IDs; argument expressions are bound in source
order. Reuse canonical owned value construction and final-read transfer from
ADR 0035. Recursion, general control flow, non-unit calls within a suspending
program, nested typed failure propagation and unsupported values fail closed.
Limit expansion to depth 64, 4,096 locals and 4,096 statements, so exponential
call graphs cannot cause unbounded continuation construction.

```mermaid
flowchart TD
 A["Source + sleep signature"] --> B["Parse and type-check"]
 B --> C["Infer suspension; verify sync contracts"]
 C --> D{"Main may suspend?"}
 D -->|Yes| E["Bounded call fusion + owned frame emission"]
 E --> F["Timer scheduler + runtime"]
 D -->|No| G["Existing direct C emitter"]
```

For programs without suspension, remove the synthetic intrinsic and remap any
specialization call indices before using the unchanged direct emitter. Tests
require byte-for-byte equality with ordinary emission, including specialization.
There are no scheduler includes, task frames or scheduler linkage on that path.
Dormant non-generic suspending functions are currently rejected when main is
direct; reachability pruning is a separate integration dependency.

## Alternatives and limits

General child-frame calls would allow recursion and independent lifetimes but
require a continuation calling convention, result propagation and parent-child
cancellation first. Bounded fusion provides an executable integration boundary
without claiming those mechanisms exist. Blocking sleep or an empty synchronous
stub would conceal missing suspension lowering and is therefore not a fallback.

This runner executes one root task. It does not introduce source task spawning,
structured parallelism, nonblocking output, multicore execution, module-interface
suspension metadata, production cache/ABI integration or release certification.
The scheduler remains the existing research implementation. Root typed failures
are rejected by this source pipeline; the lower-level owning-result regression
continues to validate them independently. Diagnostics are currently research
messages rather than the stable CLI's rendered diagnostics.

## Validation

The native regression includes the source integration fixture and a direct
source fixture alongside the previous twelve lifecycle/ownership fixtures.
Each is compiled and executed with GCC and Clang in debug, optimized and
ASan/UBSan configurations: 84 native executions. Expected output is compared
exactly, including two calls to the same nested suspending function with different
arguments and a caller string used after both returns. Runtime allocation tracking
is enabled for the suspended source launcher. Negative tests cover malformed
sleep arguments, reserved-name conflicts, sync contracts, branches, loops,
recursive calls, nested value calls and exponential expansion limits.

No throughput, latency or memory improvement is claimed. The next implementation
boundary is explicit CFG/continuation calls and error propagation, followed by
stable source/module/ABI integration and production scheduler admission.

Follow-up: ADR 0037 extends this bounded integration to owned returned values
and terminal return forwarding. The unit-only restriction above records the
M10.42 boundary, rather than the current experimental subset.

Follow-up: ADR 0038 replaces the dormant-suspension rejection on the direct path
with checked function reachability and call-index remapping. Source validation
still precedes pruning; production/module integration remains open.

Follow-up: ADR 0039 adds an acyclic graph path for joined source branches, with
per-edge definite initialization and conservative frame ownership. The original
straight-line emitter remains available; loop and production ABI work remains open.
