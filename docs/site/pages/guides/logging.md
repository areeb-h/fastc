---
title: Logging and secrets
description: Program output with print and eprint, checked log events with std.log, log settings, and keeping secrets out of output.
status: std:log, std:secret, checked_logging, stderr_print
---
## Three kinds of output

| Write | With | Goes to |
|---|---|---|
| The program's results | `print(…)` | stdout |
| A message for a person: usage text, a command-line tool's fatal error | `eprint(…)` | stderr |
| A service's operational events | `log.info(…)` and the other levels from std.log | stderr, as JSON lines (text on a terminal) |

Don't `print` diagnostics from a server: under `serve`, std.log's lines carry the request they belong to.

## Checked events

:::warning Experimental
std.log is experimental.
:::

`log.debug`, `log.info`, `log.warn` and `log.error` take a message written out in the call and an optional `event:` name. Each hole in the message is a name or a field path, and its type must be `Show` and `Log`; the compiler records it as a field of the event.

@example std/log.fc run env=FASTC_LOG:debug

- No path may pass through a type that isn't `Log`. Opaque types, records with `visible:` rules, types declared `without(Log)` and std.http's `Request` aren't, so copy the field out first: `id = card.id`, then `{id}`.
- A `Secret` is never `Log`: a call that would log one is refused when compiling, even a call below the level that runs.
- The holes of `panic("…")` need `Log` too.

## Settings

- `FASTC_LOG=warn,billing=debug` sets the level, by module. The default is `info`.
- `FASTC_LOG_FORMAT=json` or `text` chooses the format; without it, a terminal gets text and a pipe or file gets JSON.
- Under `serve(routes, …)` each line also carries `request_id`, `trace_id` (from a valid `traceparent`), `span_id` and `route` (the pattern, never the path, its first 255 bytes). Each request writes an `http.request` access line; `FASTC_LOG=std.http=warn` turns it off. A panic in a handler is an `error` event named `panic`.
- A pipe that can't keep up loses whole lines, counted as `"dropped"` on the next one. `FASTC_LOG_MAX_FIELD` (2048), `FASTC_LOG_MAX_EVENT` (8192) and `FASTC_LOG_BUFFER` (65536) set the limits in bytes.
- A project's `fastc.toml` may set these under `[log]`: `level`, `format`, `max_field`, `max_event` and `buffer`. The environment overrides them.
- `fastc build --log warn` (or `[log] remove_below = "warn"`) leaves the `debug` and `info` calls out of the binary, after checking them.

## Every event, without running

`fastc docs --logs app.fc` lists every event a program writes with its fields' types; `--check-index` fails when one key is written as two JSON kinds, which a log index would reject.

@cmd docs --logs std/log.fc --pretty

Operational logs aren't durable audit records: keep those in your database.

## Secrets {#secrets}

A password, token or key belongs in a `Secret[T]` from std.secret. It prints as `Secret(…)`, can't be logged, encoded to JSON or compared with `==` (which takes longer the more bytes match), and is read only with `.reveal()`, which a reviewer can search for.

@example std/secret.fc run

Where secrets come from:

- the environment, with `env_secret(name)` from std.process ([Files and the environment](files.html#environment-variables));
- a file, with `Secret(value: read_text(path)?.trim())`;
- never the command line, where other users can see it: an options record holding a `Secret` is refused.

Compare secrets with std.crypto's `same(a.reveal(), b.reveal())`, which takes the same time wherever they differ. Passwords are hashed with std.auth: see [Authentication](auth.html).
