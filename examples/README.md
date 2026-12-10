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
| Modules | modules/catalog/main.fc, modules/specialization/main.fc |
| Experimental concurrency | concurrency/README.md |

The ordinary examples use documented language features and local module
imports. Package manifests are not invented here: package examples require
verification against the actual package implementation. The existing examples
remain intact. Run the check script to validate this new collection.

Additional examples: `basics/tuples.fc`, `collections/inventory.fc`, `ownership/nested_values.fc`, and `applications/expense_report.fc`.
