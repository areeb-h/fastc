# Stabilization validation

## 2026-12-09

- `7f2cb3b`: full gate stages 1–6 passed, including GCC and Clang exhaustive generated success and failure oracles, 560 native and 558 sanitized runtime checks. Stage 7 failed solely on golden.rs exceeding 1000 lines. Stages 8–10 were not reached. Log: `target/gate/run.qpLwMhVS`.
- `bdbf437`: test-only extraction; quick gate passed 10/10 in 88 seconds. Both compiler suites passed, repository hygiene, strict benchmark builds, collection growth and formatting passed. Exhaustive success oracle excluded. Log: `target/gate/run.3xjuXbPY`.
- Performance baseline: `docs/performance/2026-12-09-b38d050.md`.

## Release boundaries

These are user-reported Linux x86_64 results. Do not combine runs into a claim that a single revision passed the full gate. Require full gate on exact merge candidate, inspect main divergence, document resource-exhaustion semantics and isolate research overrides. Native ARM and older x86 hardware evidence remain outstanding; do not claim certification for them.

## Integrated twelve-stage quick gate

Developer-reported clean pass at `ace40c187fd9efdf5ceba89d96c7cd8376352fd0`: 12/12 stages, 117 seconds, Linux x86_64 WSL2. Log: `target/gate/run.83fKhj8R`. Native 580 checks, ASan/UBSan 578, GCC and Clang workspace passed (31 golden tests each, exhaustive success oracle excluded), production isolation three tests per compiler, strict benchmark builds, formatting, and all ten allocation-work and latency workloads passed. Allocation counts and bytes reproduced the standalone measurements at `59c9850`. Nested array latency median ratio 5.3x, maximum large-input sample 366560 us; variability remains unresolved. Huge-page default and 8x threshold unchanged. Full gate still required; this is not merge certification. Next run the full gate on the pinned candidate `ace40c1` without source changes. Documentation-only follow-up records evidence but does not itself constitute a tested revision.
