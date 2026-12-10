# SC1 — Syntax consolidation

Status: approved sixteen-item migration, partially implemented and validated on
`language/sc1-consolidation`. The full consolidation is not complete. See the
execution checkpoint below; legacy forms remain temporary compatibility.

## Design criteria

Prefer explicit semantic intent, locally understandable contracts, deterministic parsing, actionable diagnostics, and one canonical spelling. Optimize for human readers and automated coding agents alike. Do not change runtime semantics merely to change spelling.

## Approved canonical target (partly implemented)

- Single-statement conditionals: `if condition then statement`; optional binding: `if let name = value then statement`.
- Single-statement loops: `for pattern in iterable do statement`, `while condition do statement`.
- Multi-statement bodies retain braces. Empty blocks remain valid where semantically meaningful.
- Value conditionals retain `if condition then value else value`.
- Expression-bodied functions retain `= expression`. Do not mechanically convert a statement-only function body into an expression without checking semantics.
- Typed failure contracts: `fn load() -> str fails IoError`; multiple errors: `fails A | B`; inferred errors: bare `fails`. Specify the no-success-value form during parser audit. Preserve existing typed failure semantics, propagation `?`, and recovery `catch`. Prefer fails over or (ordinary union ambiguity) and throws (exception connotations).
- Preserve immutable bindings, mut, and/or/not, optional T?, exhaustive match, interpolation, checked arithmetic, and ownership semantics.
- Investigate explicit named argument shorthand `User(id:, name:)`, explicit lambda parameters, direct map entry iteration, integer naming, and module grammar. These are approved migration scope; only the validated subset below is implemented.
- Scoped external resource bindings require a separate lifetime/effects ADR.

## Migration

1. Inventory grammar, formatter, embedded examples, generated oracle sources, benchmarks, documentation and fixtures.
2. Specify conditional statement versus expression semantics, branch scoping, dangling else, contextual delimiters, and parser nesting budgets.
3. Implement canonical forms with positive and negative parser/checker tests and formatter idempotence.
4. Build a token-aware migration tool; migrate all maintained source producers and fixtures. Never use blind regex replacement across strings or comments.
5. Reject obsolete redundant spellings with actionable diagnostics after migration; no permanent legacy mode.
6. Compare normalized HIR/generated C and observable behavior, including ownership, failure ordering and concurrency.
7. Run dev, golden, quick and full gates. Record exact revision and results; update accepted ADRs and language contract.

The initial concise-body and `fails` parsers passed workspace tests and native
golden regression validation at this checkpoint. Do not claim SC1 complete or
remove remaining legacy syntax before source-producer migration and validation.

## Implementation checkpoint

All sixteen SC1 changes are approved. Scoped resources and automatic concurrency inference remain deferred. The concise control-flow and `fails` parsers passed development/native regression
validation. Explicit `fail` and labeled `name:` shorthand now have dedicated
positive, negative, equivalence, ownership and cross-module tests. Legacy failure markers are transitional only. Strict enforcement follows migration and semantic validation.

## Current batch: explicit failure and constructor shorthand

- `fail Error(...)` is a statement; it requires a record, sum or caught error union.
- Explicit/inferred contracts and catch jump handlers use the existing typed
  failure/cleanup ABI. Caught unions can be re-failed into a compatible wider set.
- `User(id:, name:)` lowers to existing labeled name arguments. It does not enable
  general named function or method calls, new coercions or map shorthand.
- Displayed failure types and builtin discovery use `fails`; JSON schemas and
  exit statuses are unchanged.
- The compiler example `sc1_fail_migrate --write FILE.fc ...` updates checked
  standalone legacy contracts/error returns only when full typed HIR is identical.
  Modules, unchecked negative fixtures, generated templates and implicit tail
  error expressions still require further migration; no permanent legacy mode
  is approved.

Validation completed: workspace development gate (185 unit passes, two existing
ignored tests), API/cache/runtime-capability checks, 31 native golden tests per
compiler under GCC and Clang (generated integer success oracle filtered out),
12 new parser/checker/emitter integration tests, cross-module debug/release
execution, checked examples, migration idempotence and editor tests. See ADR 0040
for exact evidence and limits. Full release gate/benchmark not claimed.

[ADR 0040](adr/0040-sc1-explicit-failure-and-shorthand.md) records semantics,
migration limits, tooling coverage and the completed validation audit.
