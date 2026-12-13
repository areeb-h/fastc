# Engineering assurance

Extends principles.md; does not supersede accepted ADRs or the existing gate.

Every new capability preserves existing guarantees. Every optimization reduces cost without reducing capability. Intentional incompatibilities require explicit ADR and migration.

| Risk | Required evidence before graduation |
|---|---|
| Documentation drift | Contract and feature inventory updated with implementation |
| Feature loss | Positive and negative compatibility fixtures, historical audit |
| Semantic optimization | Independent reference, boundary/failure order and differential tests |
| Ownership | Alias isolation, transfer, early exit and failure cleanup under sanitizers |
| Concurrency | Race detector where supported, deterministic cancellation/join tests, stress and lifetime tests |
| Compiler complexity | Existing hygiene gate, clean/incremental build time and peak RSS |
| Research leakage | Existing production policy tests, portable fallback, full certification |
| API drift | Signature/effect/failure inventory and compatibility tests |

## Semantic tooling assurance

The [SE0–SE8 plan](agent-native-semantic-engine.md) adds clean-vs-incremental
analysis equivalence, exact source provenance, protocol conformance, bounded
resource and malformed-input tests, stale-result rejection, session isolation,
no-write previews, authorization and recovery tests. Agent task/token metrics
require matched workloads. Do not advertise unsupported LSP capabilities or
promote a milestone without its executable acceptance evidence.

## Validation policy
Use scripts/gate.sh --dev for small changes, focused golden tests for affected behavior, --quick for integration during development, --full for CI, release and graduation. Cross-cutting ownership, concurrency and semantic changes require full validation before acceptance. Never report a skipped gate as passed. Record revision, dirty state, compiler, target, commands and results.

## Open work
1. Audit historical revisions and ADRs against feature-matrix.md; resolve constructor policy explicitly.
2. Map each feature to executable positive/negative fixtures; add missing boundary tests.
3. Establish machine-readable builtin API baseline and compatibility checker.
4. Audit optimization failure ordering and resource-exhaustion contracts.
5. Add ownership and concurrency stress suites, validate race tooling and deliberate failure controls.
6. Establish compiler clean/incremental resource benchmarks and regression thresholds from repeated measurements.
7. Certify current branch with full gate; record evidence in performance and resource ledgers.

No item is complete solely because this document exists. Keep research and production states separate.

## Validation checkpoint — 2026-12-10

- 0380490: workspace check, 180 unit tests (2 ignored), 77 golden fixtures and embedded examples passed in user-supplied local logs.
- 7d157d9: strict development gate passed in 9 seconds, 181 unit tests passed, 2 ignored. Clippy fixes preserve mutation lookup and documentation coverage labels.
- Full certification remained pending at this checkpoint (2026-12-10): the working tree had six untracked entries. Superseded: full gates from clean checkouts are recorded in the roadmap (`9597bc6`, 2026-12-13), and ADR 0065 defines what they certify.

## API compatibility checkpoint

- fcbbb42: versioned API baseline, 112 receiver-specific entries, 108 documented signatures across ten receiver categories.
- 43626d1: API checker integrated into dev, quick and full gate profiles. User local dev gate passed: 181 Rust tests, two ignored, three Python compatibility tests and baseline comparison.
- EA8/EA9 initial scope validated; four undocumented signatures, additional receiver types, effects and historical compatibility remain open. Full gate not yet run.
