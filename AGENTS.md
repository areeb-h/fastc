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
O2's snapshot elimination, O3's moves at the last use, RI1's pipelines run
as one loop and O4's reuse in place are automatic, not move, fusion or reuse
annotations. The experimental `name: borrow T` parameter (O2b) only asks the
checker to prove a function reads the parameter; it changes no code.
The experimental `name: mut T` parameter (ADR 0073) is the caller's `mut`
variable, changed in place; pass a plain `mut` variable name.
The experimental `std.process` (`args()`) and `std.fs` (`read_text`,
`write_text` and their byte forms) modules (ADR 0074) give programs their
arguments and whole files; an `extern` declaration of `read` is no
longer needed.
The experimental `region name { … }` statement (O5) frees every value
made inside it when it ends; the checker refuses values escaping it,
and `.copy()` takes one out.
The experimental `std.memory` blocks (O6) are allocated and freed by
the program; the checker refuses any path that leaks one, uses it after
it is freed or handed on, or frees it twice.
The experimental `layout(c)` and `layout(packed)` clauses (ADR 0069) fix
a record's bytes; `read_le`, `write_be`, `push_le` and the others read
and write values in `[byte]`, and `fastc explain layout FILE` shows the
offsets.
`compiler/` holds self-hosting research (ADR 0071): Fastc ports of compiler
components, checked against the Rust ones by `scripts/self-host-lexer.sh`
and `scripts/self-host-parser.sh`.
The Rust compiler in `crates/` is authoritative; a change to a ported Rust
component's output must change its Fastc port in the same batch.
Keep dependencies offline unless fetching is authorized. Inspect examples
before executing them; validate behavior, not only successful parsing.
For each public capability change, update the embedded guide and relevant
recipes, including rejection cases and resource evidence where applicable.

## Current capability discovery

Run `fastc capabilities --json` before selecting APIs. In the v1 schema, `supported` means Preview, not Stable; `experimental` may change, and `in_progress` / `not_available` are not shipped contracts. ADR 0064 numerical foundations is an accepted direction, not permission to generate tensor syntax. Of ADR 0066 systems memory only the experimental features listed above exist (`borrow` and `mut` parameters, `region`, `std.memory` blocks, record layouts); do not generate raw pointer or resource-contract syntax. Use `fastc docs --logs --check-index app.fc` and `fastc docs --openapi app.fc` for static inspection. Never reveal credentials merely to satisfy Log; removed log calls are still checked. Operational logs are not durable audit records.
