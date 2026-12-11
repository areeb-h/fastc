# Fastc examples

Run from the repository root with a freshly built compiler:

```sh
cargo build -p fastc
bash examples/check.sh
```

| Category | Entry points |
| --- | --- |
| Collections | collections/word_frequency.fc, collections/pipelines.fc |
| Types and ownership | types/ownership.fc, types/shapes.fc |
| Typed errors | errors/validation.fc |
| Text parsing | text/request_line.fc |
| Numeric and bytes | numeric/bytes.fc |
| Modules | modules/catalog/main.fc, modules/specialization/main.fc, modules/shapes/main.fc |
| C interop | interop/libc.fc |
| Sockets | applications/echo.fc (an echo server on one readiness loop, with `std.net`) |
| A database | applications/todos.fc (CRUD with `std.sqlite`, a duplicate answered as 409) |
| Everything together | tour/report.fc (modules, a C library, a sum type, typed failures, a map, pipelines) |
| Experimental concurrency | concurrency/README.md |

The ordinary examples use documented language features and local module
imports. Package manifests are not invented here: package examples require
verification against the actual package implementation. The existing examples
remain intact. Run the check script to validate this new collection.

Start with `basics/control_flow.fc` for concise loops and conditionals, then `collections/membership.fc` for map and string membership. `applications/ledger.fc` demonstrates integer minor-unit accounting aggregation (not a complete transactional ledger).

Additional examples: `basics/tuples.fc`, `collections/inventory.fc`, `ownership/nested_values.fc`, and `applications/expense_report.fc`.
