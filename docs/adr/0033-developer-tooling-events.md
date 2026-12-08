# ADR 0033 — Developer tooling events

Status: proposed implementation foundation; validation pending.

## Context

The independent integer oracle passed the default C compiler locally in
342.36 seconds (user-reported, revision 0af36d9). The existing gate hides
individual test progress. Clang and the full gate remain unvalidated.

## Decision

Separate typed task events from presentation and compiler semantics.
Start with repository validation, not a new application testing language
or a package manager. Preserve the standard-library-only policy.

- Task start and verified completion events carry stable task identity,
  ordinal, total, label, and monotonic elapsed duration.
- Count completed work only after assertions pass. Requested optimization
  configurations are not proof of hardware-path coverage.
- Render human progress on stderr; application stdout, stderr and exit
  status remain unchanged. Captured compiler diagnostics are not progress.
- Interactive output may update a single line; noninteractive output is
  append-only. Never require ANSI support or use an alternate screen.
- A future JSON Lines v1 renderer must specify framing, escaping, ordering,
  failure events and schema compatibility before becoming public.
- A future scheduler must bound jobs and memory, preserve deterministic
  failure artifacts, and terminate entire owned process trees on timeout
  or cancellation. Do not enable parallel native builds before cache and
  temporary-file isolation are audited.

## Delivery sequence

1. DX0.1: this contract.
2. DX0.2: shared progress model and oracle integration, preserving the
   complete existing test matrix.
3. DX0.3: gate live progress and terminal capability handling.
4. DX0.4: measured scheduling, cancellation and process supervision.
5. DX0.5: dedicated validation command and machine output.
6. DX0.6: measured compiler-phase and resource telemetry.

Keep existing Cargo tests and gate entry points. A quick profile must not
replace the full required gate. Do not change optimization defaults.

## Acceptance

Unit-test progress invariants, failure reporting and plain rendering.
Run the complete GCC and Clang oracle and existing quality gate. Verify
redirected output, narrow terminals, NO_COLOR, cancellation and preserved
application streams before graduating interactive tooling. Benchmark
cold and warm runs separately; no speed claims without measurements.

## DX0.3 implementation checkpoint

The gate creates an isolated event directory for each compiler stage and
passes its absolute path through the internal test-only FASTC_GATE_PROGRESS
setting. Each oracle owns a separate append-only TSV file. Records contain
version, phase, verified invocation count, total invocations, verified
comparison count, elapsed milliseconds and an internal ASCII label. This
is an internal transport, not a public JSON or CLI compatibility promise.

The gate samples the last complete record from each stream once per second
in an interactive terminal and reports heartbeats every 15 seconds in CI
or redirected output. Terminal width bounds the live line; no alternate
screen is used. Complete logs and the authoritative child exit code remain
unchanged. Missing progress events never constitute a successful test.

Committed implementation is pending local Rust compilation, full gate and
terminal/redirected-output tests. Process-tree cancellation, scheduling,
precise per-phase timing and public machine output remain future work.
