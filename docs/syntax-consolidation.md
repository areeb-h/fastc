# SC1 — Syntax consolidation

Status: proposed design, not an implemented language contract. Existing ADRs remain authoritative until the migration is validated.

## Design criteria

Prefer explicit semantic intent, locally understandable contracts, deterministic parsing, actionable diagnostics, and one canonical spelling. Optimize for human readers and automated coding agents alike. Do not change runtime semantics merely to change spelling.

## Proposed canonical grammar

- Single-statement conditionals: `if condition then statement`; optional binding: `if let name = value then statement`.
- Single-statement loops: `for pattern in iterable do statement`, `while condition do statement`.
- Multi-statement bodies retain braces. Empty blocks remain valid where semantically meaningful.
- Value conditionals retain `if condition then value else value`.
- Expression-bodied functions retain `= expression`. Do not mechanically convert a statement-only function body into an expression without checking semantics.
- Typed failure contracts: `fn load() -> str fails IoError`; multiple errors: `fails A | B`; inferred errors: bare `fails`. Specify the no-success-value form during parser audit. Preserve existing typed failure semantics, propagation `?`, and recovery `catch`. Prefer fails over or (ordinary union ambiguity) and throws (exception connotations).
- Preserve immutable bindings, mut, and/or/not, optional T?, exhaustive match, interpolation, checked arithmetic, and ownership semantics.
- Investigate explicit named argument shorthand `User(id:, name:)`, explicit lambda parameters, direct map entry iteration, integer naming, and module grammar. These are candidates, not approved semantic changes.
- Scoped external resource bindings require a separate lifetime/effects ADR.

## Migration

1. Inventory grammar, formatter, embedded examples, generated oracle sources, benchmarks, documentation and fixtures.
2. Specify conditional statement versus expression semantics, branch scoping, dangling else, contextual delimiters, and parser nesting budgets.
3. Implement canonical forms with positive and negative parser/checker tests and formatter idempotence.
4. Build a token-aware migration tool; migrate all maintained source producers and fixtures. Never use blind regex replacement across strings or comments.
5. Reject obsolete redundant spellings with actionable diagnostics after migration; no permanent legacy mode.
6. Compare normalized HIR/generated C and observable behavior, including ownership, failure ordering and concurrency.
7. Run dev, golden, quick and full gates. Record exact revision and results; update accepted ADRs and language contract.

The initial concise-body parser commit is unvalidated. Do not claim SC1 complete or remove existing syntax before repository migration and validation.

## Implementation checkpoint

All sixteen SC1 changes are approved. Scoped resources and automatic concurrency inference remain deferred. The concise control-flow parser passed the development and golden gates; dedicated syntax tests and the new `fails` parser remain unvalidated. Legacy failure markers are transitional only. Strict enforcement follows migration and semantic validation.
