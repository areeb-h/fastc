# ADR 0034 — Validation execution isolation

Status: staged implementation; local validation pending.

## Audit findings

The existing golden runner already enforces a 60-second deadline per
Fastc invocation and drains stdout/stderr concurrently. It kills only
the immediate child on timeout, does not reap it on that path, and
ignores pipe read failures. Descendants can outlive the timeout.

The native cache keys include generated C, build mode, runtime source,
compiler command string and flags. They do not identify the resolved
compiler binary or its version. Temporary outputs use process IDs and
atomic renames, avoiding partial publication on the tested Unix host,
but duplicate builds and cross-run cache reuse remain possible.
A cached execution is not evidence of a fresh native compilation.

## Decision

First isolate the golden runner's cache to a unique test-process session.
All invocations in that session share the cache; retain it on disk for
reproduction. Do not mutate production cache policy in this milestone.
A per-session cache avoids stale results across separate test runs,
including compiler changes between runs. Compiler replacement during
a single session and hostile local filesystem access are outside scope.

Reap the immediate child on timeout and surface pipe read errors.
Do not claim full process-tree cancellation until a platform-specific
supervisor handles descendants and inherited pipe handles.

## Scheduling requirements

Introduce opt-in bounded concurrency only after the isolation changes
and existing gate are verified. Preserve all matrix entries and source
artifacts. Report actual completed invocations, not scheduled tasks.
Measure sequential versus concurrent cold runs; do not infer a speedup
from worker counts. CPU availability is an upper bound, not evidence
of a safe memory budget. Keep a sequential reference profile.

## Validation

Check cold cache isolation, compiler failure, timeout and output capture.
Run existing golden tests with both GCC and Clang. Record elapsed time,
peak memory and worker counts before changing scheduling defaults.
No language semantics, optimization defaults or corpus changes.
