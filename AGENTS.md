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

## Offline agent development

Discover the installed compiler with `fastc capabilities --json`,
`fastc --help`, and `fastc examples`. Use `fastc docs RECEIVER --json`
for available APIs and `fastc symbols FILE --json --locals` for checked
standalone source. Do not assume proposed commands or ADR syntax exist.
Use `fastc explain resources FILE --facts` for ownership observations;
O2's snapshot elimination is automatic, not an explicit borrow annotation.
Keep dependencies offline unless fetching is authorized. Inspect examples
before executing them; validate behavior, not only successful parsing.
For each public capability change, update the embedded guide and relevant
recipes, including rejection cases and resource evidence where applicable.

On the selective-reference tooling branch, `fastc agent topics` lists guide sections and `fastc agent topic NAME` retrieves one. Fall back to `fastc agent` on older compilers.

For bounded offline reference retrieval, `fastc agent context 8192 workflow resources`
returns `fastc.agent.context.v1` JSON with complete selected guide sections in
request order. Budget is 128–262144 UTF-8 bytes including the final newline and
JSON escaping. Unknown or duplicate topics, empty requests and insufficient
budgets exit 2 without partial stdout. This experimental branch feature awaits
validation; it does not inspect project source or estimate model tokens.
