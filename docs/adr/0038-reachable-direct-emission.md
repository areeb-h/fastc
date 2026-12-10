# ADR 0038 — Reachable direct emission beside dormant suspension

Status: experimental source integration; stable CLI and module ABI unchanged.
Date: 2026-12-10.

## Decision

When checked `main` cannot suspend but another function has a possible suspension effect, build
its reachable static call graph and emit only that graph with the ordinary C
backend. Do not reject the whole program because dormant suspension exists.
Do not send the synthetic sleep signature to ordinary code generation.

Discover function reachability iteratively from main, including specialized call
targets and recursive groups. Discard unused generic templates with suspension
effects too, so removing the intrinsic cannot leave a stale call in their HIR. Preserve the original relative order of retained
functions. Rebuild the function-index map and every retained call target, while
preserving function names, specialization labels and source locations. Preserve
the canonical nominal type table. Reject an intrinsic reaching this direct graph,
an invalid target or a missing mapping rather than silently emitting a no-op.

Type checking, specialization, effect inference and explicit sync contract checks
all precede pruning. Unused declarations must still type-check and uphold their
sync contracts. This is static function reachability, not branch feasibility or
an excuse to ignore source errors. Reflection, dynamic linking and externally
callable module exports are outside this source-only research entry point.

| Source graph | Emission |
|---|---|
| Main can suspend | Existing bounded continuation pipeline |
| No source function can suspend | Existing direct path, unchanged |
| Only unreachable functions can suspend | Reachable direct graph, no scheduler |
| Unused function breaks a type or sync contract | Diagnostic before pruning |

## Alternatives and evidence

Rejecting every program with dormant suspension unnecessarily couples unused
functions to runtime selection. Compiling sleep's signature as an empty ordinary
function would conceal a missing implementation. Unconditionally emitting all
frames/scheduler support would impose unnecessary integration dependencies.
Reachability pruning supplies a smaller checked input to the existing emitter.

The fixture `research/continuations/direct-reachability.fc` includes an unused
suspending function, an unused recursive suspending group, a specialized live
function and ordinary recursive factorial with branches. Native expected output
is exactly `10 120`. The research shell runner compiles it without scheduler
linkage. Unit checks assert the absence of task/frame/scheduler references and
compare a simple retained graph byte for byte with ordinary C emission at the
same source lines. Negative tests retain unused type/contract diagnostics.

The native matrix adds this fixture to the previous sixteen: 17 x two compilers
x debug/optimized/ASan+UBSan = 102 executions. No benchmark, executable-size target,
full release certification or production async ABI is claimed.

Completed validation: 147 development tests, 102 native executions, four scheduler
lifecycle executions and 16 module tests per compiler passed. Emitter all-target
Clippy passed. LeakSanitizer remains disabled for the process-traced host;
ASan/UBSan remain enabled.
