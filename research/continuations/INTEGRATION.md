# Runnable source integration checkpoint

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
Branches, loops, recursive suspending calls, value-returning calls in a suspending
body, and failure propagation are not yet integrated. Source task spawning,
module suspension interfaces, nonblocking I/O and multicore scheduling are absent.

The emitted suspended program runs one root frame using the research scheduler.
The synchronous path uses ordinary emission and links no scheduler; unit tests
compare its C byte for byte with normal emission, including specialization.
The runner uses temporary build files and propagates compiler/program failure.

## Completed validation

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
