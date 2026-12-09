# Fastc playground

Install the compiler from the repository root:
```sh
cargo install --path crates/cli --no-default-features --locked --force
```

Run from this directory:
```sh
fastc run 01_hello.fc
fastc run 02_transactions.fc
fastc run 03_wordcount.fc
fastc run 04_errors.fc
fastc run 05_shapes.fc
fastc run 06_sieve.fc
fastc run 07_value_semantics.fc
fastc run 08_symbolic_dot.fc
fastc run 09_pipeline.fc
```

Check all examples: `bash check.sh`. Examples are standalone and intentionally editable. Inspect generated C with `fastc explain-c 08_symbolic_dot.fc`. Optimization engagement depends on the compiler recognizing the pattern; inspect rather than assume. Expected sieve count is 168; pipeline result is 220. The dot example may allocate large arrays if the symbolic optimization does not engage. These examples require local execution validation.
