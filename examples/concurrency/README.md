# Experimental concurrency

The ordinary CLI does not yet expose the experimental timer pipeline. Run the
existing research fixtures from the repository root:

```sh
bash research/continuations/run-source.sh research/continuations/branches.fc
bash research/continuations/run-source.sh research/continuations/loops.fc
```

The loop fixture passed native validation in the 120-execution matrix. Network I/O, multicore
scheduling and structured parallel scopes are not supported by these examples.
