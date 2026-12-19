# Fastc examples

Run from the repository root with a freshly built compiler:

```sh
cargo build -p fastc
bash examples/check.sh
```

| Category | Entry points |
| --- | --- |
| Collections | collections/word_frequency.fc, collections/pipelines.fc, collections/slices.fc (array slices and `append`) |
| Types and ownership | types/ownership.fc, types/shapes.fc |
| Function values (Preview) | types/handlers.fc (a route table of stored handlers, ADR 0008; `fastc examples handlers`) |
| Typed errors | errors/validation.fc |
| Tests | testing/prices.fc (`test` blocks and `assert` beside the code; `fastc test examples/testing/prices.fc`) |
| Text parsing | text/request_line.fc |
| Numeric and bytes | numeric/bytes.fc |
| Modules | modules/catalog/main.fc, modules/specialization/main.fc, modules/shapes/main.fc |
| C interop | interop/libc.fc |
| Sockets | applications/echo.fc (an echo server on one readiness loop, with `std.net`) |
| A web API | applications/todo_server.fc (CRUD over HTTP and SQLite, one worker process per core; runs until stopped, then `curl localhost:8080/todos`) |
| A database | applications/todos.fc (CRUD with `std.sqlite`'s `sql { … }` blocks and typed rows, a duplicate answered as 409) |
| Everything together | tour/report.fc (modules, a C library, a sum type, typed failures, a map, pipelines) |
| Experimental concurrency | concurrency/README.md |

The ordinary examples use documented language features and local module
imports. A package needs a folder of its own, so packages (ADR 0051) are
shown in the README and tested end to end in `crates/cli/tests/packages.rs`
rather than in this collection of single files. Run the check script to
validate this collection.

Start with `basics/control_flow.fc` for concise loops and conditionals, then `collections/membership.fc` for map and string membership. `applications/ledger.fc` demonstrates integer minor-unit accounting aggregation (not a complete transactional ledger).

Additional examples: `basics/tuples.fc` (tuple assignment to existing `mut` names: a gcd, a Fibonacci loop and a swap), `collections/inventory.fc`, `ownership/nested_values.fc`, `ownership/loops.fc` (which loops read their array in place and which keep a snapshot), `ownership/moves.fc` (values handed over at their last use, with no new syntax), `ownership/chains.fc` (pipelines run as one loop with no temporary arrays, and the chain kept because a stage can fail), `ownership/reuse.fc` (a `map` or `filter` writing into the array it replaces, and the copy when another binding holds it), `ownership/borrow.fc` (a Preview `borrow` parameter the checker proves only read, and one it refuses), `ownership/region.fc` (Preview regions: values made in a block freed together when it ends, and `.copy()` taking one out), `ownership/blocks.fc` (experimental owned blocks from `std.memory`: allocated and freed by the program, written in place, each freed exactly once on every path), `systems/wav_header.fc` (experimental record layouts: a packed WAV header written and read back with `push_le` and `read_le`, and a big-endian length read with `read_be`), `types/match_values.fc` (Preview values from `match` block arms, and `truncate` keeping an array's first elements), and `applications/expense_report.fc`.
