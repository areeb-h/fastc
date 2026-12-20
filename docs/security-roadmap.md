# Security roadmap

Status: active (2026-12-15). Rules for every change are in
[security-guidelines.md](security-guidelines.md); reporting is in
[SECURITY.md](../SECURITY.md).

A source-level audit of v0.2.7 (`2075cf3`) covered six areas: the HTTP
server and networking, the C runtime, data/secrets/crypto, files, processes,
JSON and packages, the checker's safety guarantees, and the installer and
release process. Findings were reproduced against builds where possible. They
are tracked privately and will be described here once fixed and released
(guidelines §1). None came from a third-party dependency: Fastc has none, so
its risk sits in its own checker, standard library and release process.

The SQLite bundled in the compiler (3.55.0) is not affected by the 2026 SQLite
CVEs fixed in 3.54.0/3.54.1. Programs link the system's libsqlite3, so their
exposure follows the distribution's updates.

## Phases

Each phase has an exit test; the next starts when it passes.

### Phase 0: repository settings

- Private vulnerability reporting enabled, as SECURITY.md promises.
- Rulesets protecting `main` and `v*` tags; release publishing behind an
  approved environment.
- **Exit:** reporting shows as enabled; a direct push to `main` is refused.

### Phase 1: critical and high findings

- Checker soundness: review every expression form in the linear-type and
  ownership passes for how often and in which order its parts run, not
  only the reported cases; one negative test per form.
- HTTP server resource bounds under adversarial clients.
- Release 0.2.8 with neutral notes; details published afterwards.
- **Exit:** every reproduction refused or harmless in `--debug` and release
  builds; `scripts/gate.sh --full` green; the HTTP fuzz in
  `bench/http/exit.sh` still passes.

### Phase 2: medium findings

- HTTP request handling: hostile input answered with an error status, never
  a worker crash; confined file serving; connection and deadline limits.
- Package pinning verified on full commit IDs, transitive dependencies included.
- Optimizations preserve every promised failure (RI1's oracle extended).
- Release integrity: GitHub artifact attestations (no new dependency),
  checked by the installer when possible; every action pinned by SHA.
- **Exit:** a regression test per finding; an attestation verified on a
  test tag.

### Phase 3: stop recurrence

The engineering branch has a bounded [ownership regression suite](../scripts/test-ownership-model.py)
for borrowed reads, owned block transfers, mutation, slices and copies
out of regions. It compares generated cases with a Python model and
checks diagnostics on existing rejected programs. Coverage of arbitrary
expression positions and the phase exit test remain open.

- A checker soundness fuzzer: generated programs placing owned blocks,
  borrows, `mut` parameters and region values in every expression position,
  with the debug build's ownership checks and AddressSanitizer as the oracle.
- A security CI workflow on every pull request: sanitizer suite, HTTP and
  JSON fuzz, time-boxed checker fuzz, action-pinning lint, ThreadSanitizer
  once ADR 0107's C1 lands.
- Low findings in batches, including SQLite build hardening (no extension
  loading, no URI filenames, `trusted_schema` off, defensive mode).
- **Exit:** the fuzzer runs in CI and re-finds the phase 1 checker bugs when
  their fixes are reverted locally.

### Phase 4: capability security

An ADR, after phase 1 (static authority is only as strong as memory safety):
- infer each function's authority (network, file paths, environment,
  processes, database read/write) from std calls, extending the `Log`
  constraint and ADR 0085's database effects;
- `fastc explain authority`, checked against a policy in `fastc.toml`;
- enforce that policy at run time with OS sandboxing (Landlock and seccomp on
  Linux) so `extern` code or a compiler bug cannot exceed it.

## Relation to other work

- docs/next-batches.md B10 schedules the remaining work: coverage-guided
  fuzzing (with phase 3's checker fuzzer), advisories and `fastc audit`,
  race rules per concurrency feature, a fix policy, an independent review
  before 1.0, and phase 4.

- ADR 0107 concurrency: runtime state that is process-wide today (the map
  hash seed, reference counts) needs review before threads can reach it.
- ADR 0096 native backend and the optimizations (O2–O4, RI1): guidelines §4
  on removing checks.
- ADR 0064 numerics: certified reference datasets as oracles, not agreement
  between two implementations.
