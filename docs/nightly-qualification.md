# 0.3.0 nightly qualification (proposed, not achieved)

The current approved design and security guidelines remain authoritative.
The baseline is the immutable main revision 9873b0876889016d3ffe4b721f1ea40fd32d3da3 (v0.2.9 era). Also compare the latest accepted main at integration, without replacing or weakening the original baseline. No release on a skipped, failed, unexecuted or inconclusive required gate. Do not reset a baseline to hide a regression.

## Failure inventory and countermeasures

| Boundary | Failures to exercise | Required evidence |
|---|---|---|
| Scheduler | Lost/duplicate readiness, stale tickets or fd reuse, timer ties/wrap, cancellation before first step and after readiness, nested join deadlock, starvation, zero/full budget, late cleanup | Independent deterministic event model, 200+ seeds, exhaustive small schedules, real epoll faults, no live frames or reservations after join |
| Memory | Use after free, double release, leaks, RC overflow, alias/COW races, invalid pointer/stride/size, failed allocation, stack exhaustion, region escape | ASan/UBSan, TSan for threads, allocation failure injection, negative checks, debug resource facts |
| CPU parallel | Thread creation failure, worker exit, nested oversubscription, work stealing races, false sharing, uneven chunks, cancellation during reduction, shared foreign state | 1/2/4/8 worker parity, fixed numerical order when promised, bounded fallback, TSan, stress and scaling |
| Numerics | Overflow, NaN, infinity, signed zero, subnormals, rounding and reduction order, SIMD tail/misalignment, invalid shape and aliasing | Independent exact or specified tolerance oracle; scalar vs vector vs multicore; no silent fast-math |
| HTTP | Request/response limits, slow clients, disconnect during write, fragmented requests, stale registration, overload, pipeline ordering, worker shutdown | Fault injection, fuzz, full bounded-load tests, p99 latency and resource caps |
| PostgreSQL/finance | Unknown commit, concurrent cancellation, partial responses, connection pool exhaustion, transaction overlap, deadlock, retry/idempotency and rounding | ADR 0107/C4 state table, actual DB fault injection; no retry of unknown writes, no false success |
| Self-hosting | Wrong types or diagnostics, hidden skips, non-deterministic ordering, generic recursion, changed codegen, bootstrap corruption, shared bug in two ports | Exact covered parity, independent oracles, mutation tests, explicit skip accounting, stage2/stage3 reproducibility |
| Compiler tooling | Parser depth, huge tokens, malformed Unicode, invalid module/cache identity, stale LSP state, nondeterministic builds | Fuzz and resource limits, API/diagnostic compatibility, pinned dependencies, editor/agent examples |
| Native/FFI | Incorrect alignment/ABI, invalid foreign ownership and callback lifetimes, blocking worker, partial output, untrusted library inputs | C ABI probes, explicit contracts, sanitizer tests, failure injection and scalar fallback |
| Packaging | Wrong revision/version, incomplete artifacts, accidental latest tag, dependency drift, broken installer, bad hashes | Clean release build, provenance, verified installer, prerelease only and exact SHA |

## Runtime ownership checks

Run `make -C runtime clean` before changing compilers. For each of GCC
and Clang, set `CC` and run `make -C runtime test metrics check check-debug`.
The two sanitizer builds cover the ordinary and `FC_DEBUG` paths.
The internal [ownership tests](../runtime/tests/ownership_guards.h) check
reference count boundaries, sum tags, consistent decoder element types
and nested cancellation across a spill. A local tracker measures allocations
and live blocks across the unwind.
The [region tests](../runtime/tests/regions.h) cover size and range
checks, nested routing, table growth and a failed resize followed by a
successful retry and cleanup.

Build the production compiler with
`cargo build --locked -p fastc --no-default-features`. Run
`python3 scripts/test-ownership-model.py` with each C compiler. The
script checks seven rejected fixtures against their required diagnostics
using `check --json-v1`. It runs only the generated legal program.
Each release and debug run compares 120 array cases and 22 block cases
against Python values, including every ordering of an indexed write,
an append and a snapshot. The `--self-test` flag checks the harness alone.

Run `bash scripts/test-json-ownership.sh`. Both release and debug outputs must
match the nested-array and 3,000-document mutation goldens. Replaying a
deterministic corpus does not establish coverage of arbitrary documents.
The [runtime contracts](runtime-architecture.md#ownership-checks-on-the-engineering-branch)
are internal. The language, public APIs, layouts, tools, examples and
capability levels are unchanged.

## Cryptographic buffer cleanup

`make -C runtime test check` includes the optimized and sanitized
[cleanup tests](../runtime/tests/crypto_cleanup.c). They inject failures
at each of three random draws, check adjacent bytes and final hash
contexts, and inspect Argon2id work memory before it is freed. The
Argon2id result must still match RFC 9106 section 5.3.

With the compiler built as above, run
`python3 scripts/test-crypto-diff.py --goldens`. The engineering workflow
does this with GCC and Clang. It compares 700 outputs with Python's
`hashlib` and `hmac`, then checks the crypto, authentication and mutated
input fixtures in release and debug builds. These checks do not establish
constant-time execution or erase caller-owned secrets. See
[ADR 0061](adr/0061-authorization.md) for the remaining review work.

## Performance contract

The goal is no known regression. Exact zero regression on every possible program cannot be proved by finite measurements. A non-regression decision requires stable measurements and declared detection resolution, not an average speedup hiding a slower workload.

The first paired runner, scripts/nightly-regression.py, builds both production compilers with --locked and --no-default-features. It uses the pinned baseline's unmodified workload sources and identical inputs, warm-up and 15 alternating pairs per case. It compares output and captures wall time, CPU time, RSS and executable size. Each measured resource metric requires a median candidate/baseline ratio at most 1.00 and a median interval upper bound at most 1.02; lower bound above 1.00 is a regression. Otherwise the result is inconclusive and blocks qualification. The interval assumes independent pairs; interference, throttling or unstable results require controlled measurement, not repeated runs until a pass. Size is recorded for review, not automatically gated. The runner covers eight CPU/JSON cases only; it is not full performance certification.

Still required: paired compiler cold/warm/large project and bootstrap benchmarks; allocation counters and instruction counts; controlled runs of the direct HTTP comparison below, waiting requests, overload and disconnect; database and scientific workloads, thread scaling and idle CPU; stripped binary and installation/cache footprint. Preserve historical fixtures and independent correctness references. Compare on identical machines and pinned toolchains. An optimization must not change output, failures, cleanup or documented numeric semantics.

## Direct HTTP comparison

`scripts/nightly-http.py` builds two detached revisions with locked, offline
release builds and no default compiler features. Both compilers build the
same baseline `bench/http/fastc/app.fc` using separate caches. The five
direct routes are plaintext, JSON, typed JSON, POST orders and a fixed
SQLite lookup at id 42. This isolates the direct-only server. The mixed
server with a sleeping route, random database IDs in `bench/http/run.sh`
and measurements against other frameworks are separate workloads.

```sh
python3 scripts/test-nightly-http.py
RUSTUP_TOOLCHAIN=1.97.0 python3 scripts/nightly-http.py --smoke
```

The smoke job checks 20 responses per compiler, including repeated
requests on a single connection. Its `smoke_only` report has no performance
verdict. For timing, use a clean Linux checkout with the selected commits
available locally, Python 3.9+, GCC, SQLite development files, taskset,
Rust 1.97.0 and oha with JSON and worker-thread support. Use a quiet host.
Choose disjoint physical cores and leave capacity for the load generator.
The CPU numbers below are examples for a suitable four-core machine.

```sh
export RUSTUP_TOOLCHAIN=1.97.0
python3 scripts/nightly-http.py --server-cpus 0 --load-cpus 2,3
python3 scripts/nightly-http.py --baseline v0.2.7 --server-cpus 0 --load-cpus 2,3
```

The default pins 9873b087. The second command separately pins ADR 0107's
v0.2.7 (dd91a981). Use `--baseline v0.2.9` for the exact release b4fd1244.
Do not substitute a more favorable baseline. Specify one logical CPU per
server worker and one per oha thread. Record topology, competing load
and throttling alongside the JSON under `target/nightly-http/`.

Each route has 15 alternating pairs. Each side starts a fresh supervisor,
checks responses before and after load, and uses 128 keep-alive connections
for a 2 s warm-up and a 10 s measurement. The runner rejects any transport
error, non-200 response, worker replacement or failed response probe.
Only probes check bodies. CPU is user plus system time across the
supervisor and its workers during the measured oha invocation. Each
route applies the paired decision rule above to reciprocal throughput,
CPU microseconds per request, p50 and p99. A reciprocal throughput ratio
above 1 means slower. Exit 0 on a timed run means every metric passed,
1 means regression and 2 means inconclusive or invalid. A saturated
client, shared host or inconclusive result cannot establish the ADR's
2% throughput target. The smoke job never qualifies a release.

## Timers during a socket backlog

On Linux the generated scheduler suite runs a real Fastc worker with
129 established connections. A test-only gate holds a handler until all
129 requests are queued. The handler then sleeps. A second gate in the
first queued request lets the timer become due before that request
returns. The test checks that the timer runs within the first 64 work
replies, that all 129 complete and that the server exits normally.
The gates are synchronous test controls. This checks ordering without
using a shared-runner latency threshold.

Run `CC=gcc bash scripts/test-generated-scheduler.sh` and repeat with
`CC=clang`. The separate `scripts/test-scheduler-components.sh`
checks the kernel event counts and the one-shot limit across retries,
errors, empty polls and the older Linux wait fallback.

## HTTP cancellation stress

The Linux `std_http_tasks` suite exercises the real, single-worker
`serve_count` loop with 65 task slots. It holds 64 handlers asleep
while admitting and cancelling the last slot 10,000 times per build.
Each iteration requires an independent 503 with Retry-After before
the half-close and a clean EOF with no additional bytes afterwards.
The test compares live socket identities every 1,000 cancellations,
checks that only the original listener remains after cleanup, then
spends all 65 reserved replies on new sleeping handlers. The worker
must drain normally without any cancelled handler finishing.

```sh
mkdir -p target
for cc in gcc clang; do
    samples=$(mktemp -d "$PWD/target/http-cancel-$cc.XXXXXXXX") || exit 1
    CC="$cc" FASTC_HTTP_CANCEL_OUTPUT="$samples" cargo test --locked \
        --no-default-features -p fastc --test std_http_tasks \
        cancel::sustained_disconnects_release_sockets_slots_and_finite_replies \
        -- --exact --nocapture || exit 1
    test -s "$samples/optimized.csv" && test -s "$samples/debug.csv" || exit 1
done
```

Each completed profile writes one CSV in arrival order when given a
fresh output directory. CI retains these as `http-cancel-gcc` and
`http-cancel-clang`. Latency runs from the client's write half-close
through EOF, including TCP and scheduling overhead. Percentiles use
nearest rank. The optimized build also reports worker user plus system
ticks over five quiet seconds with the 64 handlers still parked. Use
`getconf CLK_TCK` on the measuring host for the tick rate. Zero observed
ticks only bounds CPU use at that resolution.

Shared CI enforces correctness and records timing without deciding the
controlled C2 p99 target. These are HTTP sockets. ADR 0107's C4 check
for PostgreSQL connection leaks still requires its own fault tests.

## WSL verification

Run in a clean separate worktree with Rust 1.97, GCC, Clang, Python, GNU time, Node and the full gate's oha/taskset prerequisites. Avoid competing workloads and Windows updates; use the Linux filesystem. Record available CPUs and runner conditions. Run:

- bash scripts/parallel-selfhost-baseline.sh
- cargo test --locked -p fastc --test testing
- python3 scripts/nightly-regression.py --self-test
- python3 scripts/nightly-regression.py
- bash scripts/gate.sh --full (no skipped required stages)
- python3 scripts/security-lint.py and the repository security workflow

Retain all logs and JSON, including failures and inconclusive evidence. GitHub Actions tests correctness; shared CI timing is useful evidence but not a substitute for controlled release timing. The current nightly workflow does not publish a release. The distribution workflow's accepted tag format must be reviewed before a 0.3.0 prerelease is tagged; do not replace stable v0.2.9.

No component is considered complete by this document alone.
