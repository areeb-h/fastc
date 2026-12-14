# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- Diagnostics from a zero-knowledge agent trial: `catch e => { … }` now says a handler is one expression (was a map-literal `:` error); a value `match` with a `{ … }` arm says it gives no value (was "expected int, found nothing"); `continue`/`break`/`return`/`fail` where a value is expected says it is a statement. No language change. `fastc docs std.MODULE --json` exports gain an optional `doc` field from the std source comment, and `--signatures` is accepted for modules (was invocation_error). Golden: err_catch_block, err_block_arm_value.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
