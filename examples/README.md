# Fastc Examples

Every example in this directory is validated against the compiler. Run the full example check suite from the repository root:

```sh
cargo build -p fastc
bash examples/check.sh
```

The compiler also embeds **26 self-contained recipes** (`fastc agent recipes`, `fastc agent recipe NAME > app.fc`) and **22 built-in examples** (`fastc examples`, `fastc examples NAME`) that work completely offline.

## Core language & basics

| Example | What it demonstrates |
| --- | --- |
| `basics/control_flow.fc` | Concise loops, conditionals and expressions |
| `basics/tuples.fc` | Tuple destructuring and parallel assignment (`(a, b) = (b, a + b)`) |
| `collections/word_frequency.fc` | Maps, string splitting and deterministic sorting |
| `collections/pipelines.fc` | Fused `filter` / `map` / `sum` collection pipelines |
| `collections/slices.fc` | Array slices (`xs[a..b]`) and `append` |
| `collections/membership.fc` | `in` / `not in` membership on arrays, maps and strings |
| `collections/inventory.fc` | Record grouping and aggregation |
| `types/shapes.fc` | Sum types and exhaustive `match` |
| `types/match_values.fc` | `match` expressions with block arms and `truncate` |
| `types/handlers.fc` | Stored function values in a route table (Preview, ADR 0008) |
| `errors/validation.fc` | Typed failures (`fails`, `fail`, `catch`) |
| `testing/prices.fc` | Inline `test` blocks and `assert` (`fastc test examples/testing/prices.fc`) |
| `text/request_line.fc` | Byte/string parsing of an HTTP request line |
| `modules/catalog/main.fc`, `modules/shapes/main.fc`, `modules/specialization/main.fc` | Multi-file modules, imports and generic specialization |
| `tour/report.fc` | End-to-end tour: modules, C interop, sum types, typed errors, maps and pipelines |

## Finance, exact math & security

| Example / Recipe | What it demonstrates |
| --- | --- |
| `recipes/secure_ledger.fc` | Double-entry postings with exact `decimal[18, 2]` + `HalfEven` rounding, `Secret[str]` operator keys checked via `std.crypto.same`, typed `LedgerError` failures, and a property test verifying balance conservation |
| `recipes/invoice.fc` | Exact `decimal[18, 2]` invoicing, named rounding modes, exact JSON, and fair bill splitting with property tests |
| `recipes/transfer.fc` | Atomic multi-statement SQLite `transaction` blocks with rollback on `fail` and idempotency keys |
| `recipes/reconciliation.fc` | Signed difference aggregation across ledger extracts |
| `recipes/risk_rules.fc` | Pure rule evaluation separated from I/O |
| `recipes/credentials.fc` | Argon2id password hashing and signed tokens (`std.auth`) with `Secret[str]` |
| `recipes/authorization.fc` | Capability-based route guards (`sealed` principals + `.through(guard)`) |
| `applications/ledger.fc` | Integer minor-unit account aggregation |
| `applications/expense_report.fc` | Category totals with map lookups and `catch` |

## Web APIs, databases & CLI tools

| Example / Recipe | What it demonstrates |
| --- | --- |
| `applications/todo_server.fc` | Full CRUD HTTP + SQLite server with per-core workers (`curl localhost:8080/todos`) |
| `applications/todos.fc` | Compile-time checked `sql { … }` queries, typed rows, and unique-constraint handling |
| `applications/echo.fc` | Non-blocking TCP echo server on `std.net` |
| `recipes/library_api.fc` | Production-style SQLite WAL HTTP API with `serve`, `log.info`, and in-process route tests |
| `recipes/route_tests.fc` | In-process route testing with `std.http.handle` and typed JSON assertions |
| `recipes/typed_routes.fc` | Typed path/query/JSON route handlers |
| `recipes/json_roundtrip.fc` | Typed JSON encoding, decoding and field defaults |
| `recipes/api_views.fc` | `visible:` field-level JSON projections |
| `recipes/cli_options.fc` | Typed `--flags` + generated `--help` (`std.process.options()`) with property tests |
| `recipes/uuid_keys.fc` | Time-ordered RFC 9562 `v7()` UUID primary keys stored as 16-byte BLOBs |
| `recipes/timing.fc` | Wall clock (`now().rfc3339()`), monotonic timers (`monotonic`/`elapsed`), and retry deadlines |

## Parallelism, ownership & systems

| Example / Recipe | What it demonstrates |
| --- | --- |
| `recipes/parallel_stats.fc` | Deterministic data parallelism (`std.par.map_reduce` and `par.sum`) with unit and property tests |
| `ownership/loops.fc`, `ownership/moves.fc`, `ownership/chains.fc`, `ownership/reuse.fc` | Compiler static ownership elision (borrowed loops, last-use moves, pipeline fusion, in-place reuse) |
| `ownership/borrow.fc`, `ownership/region.fc`, `ownership/blocks.fc`, `ownership/nested_values.fc` | `borrow` parameters, scoped `region` arenas, and `std.memory.Block[T]` owned buffers |
| `types/ownership.fc`, `recipes/memory_values.fc`, `recipes/memory_slices.fc`, `recipes/resource_scan.fc` | Value semantics, copy-on-write isolation, and `fastc explain resources` |
| `systems/wav_header.fc`, `numeric/bytes.fc`, `recipes/byte_buffer.fc`, `recipes/byte_scanner.fc`, `recipes/bucket_counts.fc` | `layout(packed)` wire structs, endian reads/writes (`read_le`, `read_be`, `push_le`), byte literals, and in-place range sorting |
| `interop/libc.fc` | Calling C functions via `extern` |
| `concurrency/README.md` | Experimental concurrency notes |
