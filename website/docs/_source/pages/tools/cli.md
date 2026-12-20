---
title: Command reference
description: Every fastc command with its arguments and status, generated from the compiler's own help and capabilities.
---
`fastc` is one executable. The commands most programs need:

| Command | Does |
|---|---|
| `fastc run app.fc [args…]` | compile (cached) and run |
| `fastc check app.fc` | type-check without compiling; `--json-v1` for tools |
| `fastc test [file\|dir]` | run the tests |
| `fastc fmt app.fc` | format in place; `--check` or `--stdout` |
| `fastc build app.fc -o app` | a native binary |

With no file, `run`, `build` and `check` use the project's entry (`main.fc` unless `fastc.toml` sets `entry`).

## Exit status

| Status | Means |
|---|---|
| 0 | done |
| 1 | the source has errors, a test failed, or the program's `main` failed |
| 2 | the command line is wrong (an invocation error) |
| 3 | a file couldn't be read or written |

A program run with `fastc run` exits with its own status: 101 after a panic.
