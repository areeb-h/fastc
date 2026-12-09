# Stabilization validation

## 2026-12-09

- `7f2cb3b`: full gate stages 1–6 passed, including GCC and Clang exhaustive generated success and failure oracles, 560 native and 558 sanitized runtime checks. Stage 7 failed solely on golden.rs exceeding 1000 lines. Stages 8–10 were not reached. Log: `target/gate/run.qpLwMhVS`.
- `bdbf437`: test-only extraction; quick gate passed 10/10 in 88 seconds. Both compiler suites passed, repository hygiene, strict benchmark builds, collection growth and formatting passed. Exhaustive success oracle excluded. Log: `target/gate/run.3xjuXbPY`.
- Performance baseline: `docs/performance/2026-12-09-b38d050.md`.

## Release boundaries

These are user-reported Linux x86_64 results. Do not combine runs into a claim that a single revision passed the full gate. Require full gate on exact merge candidate, inspect main divergence, document resource-exhaustion semantics and isolate research overrides. Native ARM and older x86 hardware evidence remain outstanding; do not claim certification for them.
