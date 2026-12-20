---
title: Output and panics
description: print and eprint, when output is written, logging for services, and panic.
status: stderr_print, checked_logging
---
@example output/print.fc run

## print and eprint

- `print(a, b)` writes its arguments, separated by spaces, as one line to stdout: the program's results.
- `eprint(…)` writes the line to stderr: messages for a person, such as usage text or a command-line tool's fatal error (Preview).
- To a terminal, each line is written at once. To a file or pipe, lines are gathered and written in whole lines before the program waits (on input, a socket, a sleep), before an `eprint` or a log event, at a panic or exit, and within 10 ms while it computes. There is no `flush()`; `FASTC_STDOUT=line` writes every line at once.
- No function or import can take the names `print`, `eprint` or `panic`.

## Logging in services

A service's operational events go through [std.log](../std/log.html) (experimental): checked message templates, JSON lines on stderr, and request and trace IDs under `serve`. See [Logging and secrets](../guides/logging.html).

| Use | For |
|---|---|
| `print` | the program's results |
| `eprint` | messages for a person |
| `std.log` | events in a service |

## panic

`panic("message")` stops the program with the message, its location and exit status 101. Interpolated holes in a written-out panic message need the `Log` constraint, so a secret can't leak through one. Panics also come from bugs the runtime catches: see [Errors](errors.html#panics).
