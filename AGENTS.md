# Working with Fastc

For Fastc language syntax and coding workflow, read [docs/agent-quickstart.md](docs/agent-quickstart.md) or run `fastc agent` using a current compiler. Use `fastc check app.fc --json-v1` for machine-readable validation. Treat checked examples and compiler diagnostics as authoritative; do not invent language features. For compiler changes, preserve existing tests and distinguish experimental features from supported commands. Run targeted tests and report actual results; do not claim unexecuted tests passed.

## Mandatory language change completion rule

Every language or public API change must update affected tooling, examples and agent-facing interfaces in the same change batch. Follow the [language change completion contract](docs/language-change-contract.md). Record validation and justify unaffected surfaces before marking a milestone complete.

### Documentation integrity gate

Every change requires a repository-wide search for affected documentation claims,
including README, references, ADRs, research, benchmarks, examples, editor and
agent documentation. Correct stale claims in the same batch, label historical
evidence and distinguish planned from validated features. Follow the mandatory
repository-wide documentation integrity section of the language change contract.

## Current capability discovery

Run `fastc capabilities --json` before selecting APIs. In the v1 schema, `supported` means Preview, not Stable; `experimental` may change, and `in_progress` / `not_available` are not shipped contracts. ADR 0064 numerical foundations and ADR 0066 systems memory are accepted directions, not permission to generate tensor, arena, raw pointer or resource-contract syntax. Use `fastc docs --logs --check-index app.fc` and `fastc docs --openapi app.fc` for static inspection. Never reveal credentials merely to satisfy Log; removed log calls are still checked. Operational logs are not durable audit records.
