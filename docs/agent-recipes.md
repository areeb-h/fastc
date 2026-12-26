# Offline application recipes

Every recipe here is checked, run and, when it has tests, tested with the
compiler that embeds it (`embedded_recipes_check_run_and_pass_their_tests` in
crates/cli/tests/embedded_examples.rs), so start from the closest one:
`fastc agent recipe NAME > app.fc`. Still run `fastc check FILE --json-v1`
after editing, and `fastc run FILE` only when execution is authorized. No
network or external packages are needed.

## Application recipes: tests, options and an HTTP API

| Name | What it shows | Expected behavior |
|---|---|---|
| route_tests | Testing routes in process with `handle`: the body decoded into its record and compared with `==`, request bodies as raw strings | prints 200; four tests pass |
| cli_options | `std.process.options()` into a record with defaults; `--help` prints the generated usage text, other refusals go to stderr with `eprint`; tests call `options_from`, one a property test over generated ports | prints `8080 library.db 0`; five tests pass |
| library_api | A route table over SQLite in WAL mode (set once before the workers start), `sql { … }` queries read as typed rows with `one` and `run`, `serve(routes:, state:, errors:, port:, workers:, max_in_flight: 128)` with a per-worker limit for sleeping handlers, a `log.info` start event, and route tests on an in-memory database | serves until stopped, so only checked and tested; three tests pass |
| invoice | Money with exact decimals (experimental, ADR 0086): `decimal[18, 2]` fields, a `0.075d` rate, tax rounded with a named mode, exact JSON, a bill split into shares that add up to it, amounts read from text without rounding | prints net 149.95, tax 11.25, due 161.20, `[53.74, 53.73, 53.73]`, `12.50 none`; three tests pass |
| secure_ledger | Double-entry postings with `decimal[18, 2]` + `HalfEven` rounding, `Secret[str]` operator keys verified via `std.crypto.same`, typed `LedgerError` failures, and a property test verifying balance conservation | prints `fees: 6.00`, `merchant: 234.00`, `treasury: 760.00`, `sum: 1000.00`; two tests pass |
| parallel_stats | Deterministic data parallelism with `std.par.map_reduce` and `par.sum`, producing identical results at any thread count, checked by unit and property tests | prints `36 204`; two tests pass |
| transfer | Two updates in one `transaction db as tx { … }` block, kept together or not at all; `fail` rolling it back; `claim(tx, key)` so a request sent twice moves money once | prints `true 70 35`, `false 70 35`, `refused: InsufficientFunds(have: 70)`, `false 70 35`; two tests pass |
| uuid_keys | Rows keyed by `v7()` UUIDs stored as 16-byte BLOBs, sorting in the order they were made; a `Uuid` bound with `$id` and read back as a field; a literal read as a `Uuid` when compiling; `parse` for text from a request | prints `milk eggs bread true`, `milk not a UUID no order`, `true`; two tests pass |
| timing | A record stamped with `now().rfc3339()`, its run measured with `monotonic()` and `elapsed`, a retry loop that sleeps with growing waits until a deadline's `remaining()` is zero, and the age of a stored timestamp read with `parse` | prints `sum true` and `2026-12-15T08:00:00Z 30m0s`; three tests pass |

Tests may live beside the code or in their own file: `books_test.fc` importing
`books.{routes, errors, Book}`, with no `main`, is run by `fastc test .`.
Read configuration from the environment with `std.process.env` (and secrets
with `env_secret`), from options with `process.options[T]()`, or from a file
with `std.fs.read_text`. std has no exit-status API yet, so a usage error exits 0.

| Recipe | Source | Expected output rows (space-separated) |
|---|---|---|
| Reconciliation | examples/recipes/reconciliation.fc | B 100; C 500; D -300 |
| Risk rules | examples/recipes/risk_rules.fc | 1 approve; 2 review; 3 reject |
| Inventory aggregation | examples/recipes/inventory.fc | A 13; B 5 |

## Composition guidance

Reconciliation aggregates signed differences by reference, including missing
references on either side. Use integer minor units and separate currencies
before aggregation. This is not a production ledger: duplicate identifiers,
overflow, currency validation and durable audit need explicit policies.

Risk rules separate pure decisions from transport and persistence. The thresholds
are fictional examples, not lending policy. Add boundary tests before changing
rules.

Inventory aggregates movements; it does not enforce stock availability or
transactional isolation. Add validation before applying a movement in a real app.

For backend composition, consult the existing checked HTTP, SQLite, authorization
and logging examples and query the compiler's API signatures. Do not invent
transaction, TLS or distributed APIs from roadmap entries.

## Advanced reference recipes

These are extracted from the existing agent reference. HTTP examples use
in-process request handling, not a listening socket. Credentials are
demonstration values only.

| Name | Expected behavior |
|---|---|
| typed_routes | Statuses 200, 404, 200 |
| authorization | Statuses 401, 401, 200; demo token only |
| credentials | Password verification true, signed value user:1 |
| json_roundtrip | Typed record encoding and defaults on decode; JSON written as a raw string |
| api_views | Only id, email and createdAt appear in JSON |
| generic_interfaces | Areas 3.0 and 13.0 |
| expense_report | food 40; travel 40 |
| pipelines | 24 |

Use `fastc agent recipes --json` for names and source byte sizes, then
`fastc agent recipe NAME` for source.

## Systems and memory recipes

| Name | Expected behavior |
|---|---|
| memory_values | 10 99; copy isolation test |
| memory_slices | 2 3; bounds panic test |
| byte_buffer | 4096; zero initialization and checked mutation |
| resource_scan | 10; sum test |
| bucket_counts | `5 3`; codes bucketed by their top bits in two passes and each bucket sorted in place with `xs.sort(a..b)` (ADR 0110, Preview), so repeats are neighbours; three tests |
| byte_scanner | 6; 6; 0, and `7, x9` skipped on stderr; two tests (ADR 0082 byte literals, arm jumps, `catch e { … }`, Preview) |

Inspect with `fastc explain resources FILE --json` and `--facts`.
These are observational reports on the current ownership foundation, not
guarantees of zero allocations. Run debug tests to exercise the runtime tracker.
Large slices can retain their entire backing allocation. Scalar records use
compiler-selected layout; do not assume offsets or ABI.

### Low-level capability boundaries (ADR 0042, 0066, 0067)

Current: automatic RC/COW, checked byte arrays, sized integers, slices,
compiler-selected scalar layout, debug tracking, resource observations.
C interop is in progress: consult ADR 0042 and actual compiler capabilities
before using extern declarations, destructor-backed handles, or mutable byte
buffers. Do not invent raw-pointer operations or user C shim support.

Recipes for features not yet implemented are planned in
docs/agent-recipe-planning.md; don't write their syntax.
