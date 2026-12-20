---
title: Diagnostics
description: How fastc reports errors, the --json-v1 format for editors and agents, and exit statuses.
status: cmd:check, cmd:check-buffer
---
`fastc check` reports every error it finds, each with where it is, what is wrong and, usually, what to write instead:

@example sums/arm-assign.fc error

## JSON for tools {#json-v1}

`fastc check FILE --json-v1` prints one JSON object on stdout, whatever happened:

@cmd check sums/arm-assign.fc --json-v1 --pretty

| Field | Holds |
|---|---|
| `schema_version` | `1` |
| `status` | `ok`, `source_error`, `invocation_error` or `io_error` |
| `diagnostics` | each with `file`, `line`, `col`, `end_line`, `end_col` (1-based), `message` and `help` |
| `error_code` | for an invocation or I/O error, a stable code such as `FC_SOURCE_READ_FAILED` |

The exit status follows `status`: 0 `ok`, 1 `source_error`, 2 `invocation_error`, 3 `io_error`. Source diagnostics have no codes: there is no catalogue of numbered errors; match on the status and read the message and help.

A file that can't be read:

@cmd check missing.fc --json-v1 --pretty --exit=3

`fastc check FILE --json` is the older format, kept for compatibility; new tools use `--json-v1`.

## Checking unsaved text

`fastc check-buffer FILE` checks UTF-8 source given on stdin as if it were `FILE`, and answers in the same v1 JSON. Imports are read from disk. Editors use it for live diagnostics.

## When a program fails

- A panic (an index out of range, an overflow, `panic(…)`) prints its message and where it happened, and exits 101.
- An error leaving `main` prints a report and exits 1. See [Errors](../language/errors.html#errors-that-leave-main).
- `fastc build --debug` and `fastc run --debug` add AddressSanitizer, UBSan and the leak tracker.
