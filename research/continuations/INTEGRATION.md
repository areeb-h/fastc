# Runnable source integration checkpoint

> Historical research record (M10.41–M10.45). The production lowering is
> ADR 0107's slice C1 (2026-12-15): `crates/emit_c/src/frame.rs`,
> `crates/emit_c/src/frame_c.rs` and `runtime/include/fastc/task.h`, used by
> every build. This research emitter and scheduler are kept as they were.

M10.42; experimental opt-in runner. No stable CLI change.

From the repository root:

```sh
bash research/continuations/run-source.sh research/continuations/integration.fc
CC=clang bash research/continuations/run-source.sh research/continuations/integration.fc
```

The fixture uses ordinary `sleep(milliseconds)` and nested calls, retaining a
heap-formatted caller string across both calls. No user timer-marker declaration
or hand-written C launcher is needed. Its exact output is:

```text
starting
caller
caller
starting
second
second
caller
```

To inspect generated C separately:

```sh
cargo run --quiet -p fastc_emit_c --example continuation -- \
    research/continuations/integration.fc > /tmp/fastc-integration.c
```

The compiler example writes no C on rejection. For example, `sync fn main() {
sleep(1) }` is rejected, as is a `sync fn` calling a suspending function indirectly.
Loops, recursive suspending calls, calls nested inside larger expressions,
and failure propagation are not yet integrated. Source task spawning,
module suspension interfaces, nonblocking I/O and multicore scheduling are absent.

The emitted suspended program runs one root frame using the research scheduler.
The synchronous path uses ordinary emission and links no scheduler; unit tests
compare its C byte for byte with normal emission, including specialization.
The runner uses temporary build files and propagates compiler/program failure.

## Completed validation at M10.42

| Check | Result |
|---|---|
| Development gate | 143 passed, two existing opt-in tests ignored; Clippy passed |
| Generated native matrix | 84 passed: 14 fixtures x two compilers x three configurations |
| Standalone scheduler lifecycle matrix | Four passed |
| GCC module integration | 16 passed |
| Clang module integration | 16 passed |

Native configurations are debug (`-O0 -g -DFC_DEBUG`), optimized (`-O2`),
and ASan/UBSan (`-O0 -g -fsanitize=address,undefined`, no recovery), each with
strict compiler warnings. The source launcher enables Fastc allocation tracking.
LeakSanitizer is disabled because this host is process-traced; address and
undefined-behavior sanitizers remain active. No performance benchmark or full
release gate is claimed.

[ADR 0036](../../docs/adr/0036-source-continuation-integration.md) records the
binding, call-fusion strategy, direct path and remaining dependencies.

Module suites initially hit the host LeakSanitizer restriction and then collided
in PID-derived temporary directories when run in parallel command namespaces.
Final runs used `ASAN_OPTIONS=detect_leaks=0` and distinct fresh `TMPDIR` roots
per compiler; all 16 tests passed for each. No test assertions were weakened.

## M10.43 — Owned returned values

The same runner now accepts `research/continuations/results.fc`. Suspending
functions can return scalars, strings and supported composite values into an
explicit caller binding, or forward another function's result in a terminal
return. Expected output:

```text
seed seed seed! seed seed!! seed!!
```

The fixture also returns a borrowed parameter while its original caller remains
live, and returns an integer used as a timer duration. A native driver cancels
the same generated frame before execution and after each of its seven waits,
then repeats cleanup. General calls inside expressions and arguments still fail
closed; typed-error propagation, branches, loops and recursion remain pending.
See [ADR 0037](../../docs/adr/0037-owned-results-in-fused-continuations.md).

The native composite fixture now establishes output order by explicit scheduler
phases, rather than assuming equal timer deadlines impose an order on independent
tasks. Cancellation after its second wait is triggered directly after the step
returns waiting, avoiding a polling task racing completion under host delays.
Exact output and lifecycle assertions remain enabled.

## Completed validation at M10.43

| Check | Result |
|---|---|
| Development gate | 145 passed, two existing ignored; Clippy passed |
| Generated native matrix | 96 passed: 16 fixtures x two compilers x three configurations |
| Standalone scheduler lifecycle matrix | Four passed |
| GCC / Clang module integration | 16 passed per compiler |

ASan/UBSan and runtime allocation tracking remain enabled. LeakSanitizer remains
disabled on this traced host. No full release gate or performance benchmark was
run for this experimental checkpoint.

## M10.44 — Direct programs with dormant suspension

```sh
bash research/continuations/run-source.sh research/continuations/direct-reachability.fc
```

Expected output is `10 120`. This program contains unused suspending functions
and an unused recursive suspending group, alongside a live specialized call and
ordinary recursive factorial. The compiler removes unreachable functions and
remaps checked calls before ordinary emission. The runner links no scheduler.
All declarations still undergo type and sync-contract checks, including unused
ones. This replaces the earlier rejection of dormant suspension with direct main.
See [ADR 0038](../../docs/adr/0038-reachable-direct-emission.md).

M10.44 validation completed: 147 development tests (two existing ignored),
102 native executions, four scheduler lifecycle checks and 16 module tests per
compiler passed. Clippy also passed for all emitter targets. Native configurations
remain debug, optimized and ASan/UBSan; LeakSanitizer remains disabled on this
process-traced host. No benchmark or full release certification.

## M10.45 — Branches that suspend and rejoin

```sh
bash research/continuations/run-source.sh research/continuations/branches.fc
```

Expected output:

```text
left:yes left:shared
nested
left:shared
2
right:no right:shared
right:shared
joined
short
```

The selected arm can suspend; the other arm does not execute. Conditions run once,
including canonical short-circuit operations. The graph verifies definite
initialization at joins and guards frame reads at runtime. Cancellation tests use
`branches-cancel.fc`, covering before execution and each of five reached waits,
followed by repeated cleanup and an ordinary completion run.

This graph path keeps initialized owners in the frame until task cleanup. Frame
minimization and per-edge releases remain open; the branch-free emitter keeps its
existing optimizations. Loops, mutation and early returns inside arms remain
unsupported. See [ADR 0039](../../docs/adr/0039-acyclic-suspending-branches.md).

M10.45 validation completed: 152 development tests (two existing ignored),
114 native executions (19 fixtures x two compilers x three configurations),
four scheduler lifecycle checks and 16 module tests per compiler passed.
Emitter all-target Clippy passed. Invalid checkpoint and missing-initialization
resumes are checked in isolated child processes. LeakSanitizer remains disabled
on the traced host; ASan/UBSan and managed allocation tracking remain active.
No full release gate or benchmark was run.
