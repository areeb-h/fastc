---
title: The development loop
description: The loop Fastc is built around — check, format, test, run, build — and the debug and fast build modes.
status: cmd:check, cmd:test, cmd:run, cmd:build, cmd:fmt
---
Write tests first, then loop until everything passes:

1. `fastc check app.fc --json-v1` until the status is `ok`.
2. `fastc fmt app.fc`.
3. `fastc test` (every `.fc` file under the folder) or `fastc test app.fc` (that file and the project modules it imports). Exit status 0 means every test passed.
4. `fastc run app.fc` and look at the output.
5. `fastc build app.fc -o app` for a native executable.

## Check

`fastc check` type-checks without compiling. Given no file, it checks the project's entry (`main.fc` beside `fastc.toml`, or the file `[package] entry` names). A library, a file that exports and has no `main`, is checked as the build checks a module.

With `--json-v1`, the exit status says what happened: 0 `ok`, 1 `source_error`, 2 `invocation_error`, 3 `io_error`. See [Diagnostics](../tools/diagnostics.html).

## Test

```sh
$ fastc test                        # every .fc file under this folder
$ fastc test app.fc                 # app.fc and the project modules it imports
$ fastc test geo.shapes             # a module, by name: geo/shapes.fc
$ fastc test --filter "adds [2]"    # one test, or one case of a test
$ fastc test --verbose              # every test with its time, then the three slowest
$ fastc test --release              # optimized, without sanitizers
```

Each test runs in its own process, in a debug build (AddressSanitizer, UBSan and the leak tracker) unless `--release`; the default timeout is 10 seconds (`--timeout`). Finding no tests is a failure. Before shipping, also run `fastc test --release`, which builds the tests as `run` and `build` do, so a fault only an optimized build shows fails a test. `--json` prints the results as JSON. See [Tests](../language/tests.html).

## Run and build modes

| Command | What you get |
|---|---|
| `fastc run app.fc` | An optimized build, cached; then runs it. Arguments after the file go to the program. |
| `fastc run --debug app.fc` | AddressSanitizer, UBSan and the leak tracker. The option goes before the file. |
| `fastc run --fast app.fc` | Experimental: the quickest build, the same behaviour, a slower program and no sanitizers. Not with `--debug`, and not for timing. |
| `fastc build app.fc -o app` | A native executable. Takes `--debug` and `--fast` too. |
| `fastc build --log warn app.fc -o app` | Experimental: leaves `std.log`'s `debug` and `info` calls out, after checking them. |

Optimizations are chosen automatically; there are no tuning flags. `FASTC_TARGET_CPU` picks an instruction set (portable by default; `x86-64-v2`, `v3` or `v4`), and `FASTC_STRICT=1` compiles the generated C with `-Wall -Wextra -Werror`. Every variable is on [Environment variables](../tools/environment.html).

## When a program panics

Integer overflow, an index out of bounds, a missing map key and a failed `assert` stop the program with a panic, its location, and exit status 101:

@example output/panic.fc run exit=101

An error (not a panic) that leaves `main` ends the program with exit status 1 and a report of where it was raised and each `?` it passed through. See [Errors](../language/errors.html#errors-that-leave-main).

## Inspect what the compiler did

- `fastc explain resources app.fc` lists each retain, release and copy in the generated C, with its reason; `--facts` gives the ownership facts.
- `fastc explain layout app.fc` prints each record's bytes; `fastc explain sql app.fc` each SQL statement as checked.
- `fastc explain-c app.fc` prints the generated C.

See [Inspecting the compiler](../tools/explain.html).
