# Offline application recipes

These new recipes are candidate examples awaiting compiler validation. They use
existing collection and record patterns from expense_report.fc. Run
`fastc check FILE --json-v1` before use and `fastc run FILE` only when execution
is authorized. No network or external packages are needed.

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

These are extracted from the existing agent reference; the standalone copies
still require local validation. HTTP examples use in-process request handling,
not a listening socket. Credentials are demonstration values only.

| Name | Expected behavior |
|---|---|
| typed_routes | Statuses 200, 404, 200 |
| authorization | Statuses 401, 401, 200; demo token only |
| credentials | Password verification true, signed value user:1 |
| json_roundtrip | Typed record encoding and defaults on decode |
| api_views | Only id, email and createdAt appear in JSON |
| generic_interfaces | Areas 3.0 and 13.0 |
| expense_report | food 40; travel 40 |
| pipelines | 24 |

Use `fastc agent recipes --json` for names and source byte sizes, then
`fastc agent recipe NAME` for source. The catalog does not certify execution.

## Systems and memory recipes

| Name | Expected behavior |
|---|---|
| memory_values | 10 99; copy isolation test |
| memory_slices | 2 3; bounds panic test |
| byte_buffer | 4096; zero initialization and checked mutation |
| resource_scan | 10; sum test |
| byte_scanner | 6; 6; 0, and `7, x9` skipped on stderr; two tests (ADR 0082 byte literals, arm jumps, `catch e { … }`, experimental) |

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

Future recipe admission checklist (not executable examples):

| Capability | Required implementation | Required negative tests |
|---|---|---|
| Borrowed parameters | S2 / O2 | escape, invalidation, returned alias |
| Explicit layouts and endian access | S3 | padding, alignment, overflow, bounds |
| Read-only mapped files | S4 | empty file, bounds, mapping lifetime |
| Regions | S5 / O5 | escape via return, capture, failure cleanup |
| Generational pools | S6 | stale handle, reuse, exhaustion |
| Linear heap blocks | S7 / O6 | double free, leak, use after free |
| Resource contracts | S8 | hidden allocation, opaque foreign call |
| Unsafe boundary | S9 | capability admission, effect propagation |

Do not emit illustrative ADR syntax as compilable code. Add runnable recipes
and rejection fixtures in the same change that implements each capability.

## Coverage inventory

Track recipes for scalar arithmetic and conversions, control flow, records,
sum types, errors, generics, interfaces, collections, strings, byte encoding,
parsing, modules, packages, testing, CLI, file and network I/O, SQLite,
HTTP, authentication, authorization, JSON, logging, C interop, memory,
concurrency, numerical kernels and distributed infrastructure. For each
domain record implemented versus planned, exact source paths, required
capabilities, expected outputs and failure tests. Future features stay
unavailable until compiler-backed discovery and validation agree.
