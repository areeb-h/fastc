# ADR 0063: Logging

- **Status:** Proposed 2026-12-13.
- **Date:** 2026-12-13

## Context

A fastc server can log with `print(…)` to stdout, std.http's worker
supervisor writes to stderr when a worker dies, and a panic prints a
stack trace. There is no `std.log`: no levels, no structured output, no
access log, no request IDs. The library roadmap lists `std.log` under
SL9 with "secret redaction" and nothing more.

Loggers elsewhere have each solved part of the problem, and each part
they leave open is one fastc's compiler is placed to close:

| | Go `slog` | Rust `tracing` | .NET `ILogger` | Java SLF4J / Log4j 2 | Node `pino` | This ADR |
|---|---|---|---|---|---|---|
| Structured fields | yes | yes | yes | Log4j 2 | yes | yes |
| Message template as event identity | no | no | yes | no | no | yes |
| A secret refused before the program runs | no | no | no | no | no | yes |
| Redaction | `LogValuer`, opt-in per type | none built in | classification attributes, replaced at run time when configured | none built in | path list, at run time | the type can't be logged |
| Data never interpreted as format | yes | yes | yes | Log4Shell (CVE-2021-44228) | yes | yes, the template is constant |
| Disabled call costs | a level check, arguments evaluated | a level check | a level check; source generation avoids allocation | a level check | a level check | a level check, nothing evaluated |
| Calls removed at build time | no | `max_level_*` features | no | no | no | yes |
| A field's type the same at every call site | no | no | no | no | no | checked |
| List of every event the program can emit | no | no | partly, source generation | no | no | `fastc docs --logs` |
| Request context on every line without code | no | with a subscriber layer | with scopes | MDC, by hand | child loggers, by hand | yes |

No single feature in the last column is new. Their combination is,
because each rests on something the fastc compiler already knows:
which types give up `Encode` (ADR 0062 slice 2), which strings are
constant (slice 3), which declarations are std's (slice 4), and every
route's pattern (ADR 0057, metadata in slice 5).

## Decision

### 1. `std.log`: four levels, one template each

```
import std.log

fn charge(account: Account, amount: int) fails PayError {
    log.info("charging {account.id} {amount}")
    …
    log.warn("retrying {attempt} of {limit}")
    …
    log.error("payment refused {reason}")
}
```

- `debug`, `info`, `warn`, `error`. No `fatal`: that's `panic`.
- The argument is a string literal. Its holes are the event's fields.
  A `str` value, a computed string or a concatenation is refused: the
  template is the event's identity, the same on every line it writes,
  and nothing a user sends can become part of it.
- A hole is a name or a field path (`{amount}`, `{account.id}`). The
  path is the field's key. Any other expression is refused: "name it
  first: `reason = e.message`, then `{reason}`; the name is the field's
  key". Holes have no calls, so skipping them when the level is off
  changes nothing the program does, unlike lazily evaluated arguments
  elsewhere.
- A hole's type must be `Encode`, the constraint JSON uses. `Secret`,
  any record holding one, an opaque type outside its module and
  anything `without(Encode)` are refused with the message JSON gives.
  A password can't reach a log line by mistake, and no redaction list
  needs maintaining.
- `debug`, `info`, `warn` and `error` are `= builtin` (ADR 0062 section
  4): the compiler writes each call site's encoder, with no reflection
  and no format string read at run time.

### 2. Credentials stop being encodable

std.http's `Request`, `Header`, `Cookie` and `Bearer` can be encoded
today, so `log.info("{token}")` would print a bearer token. They become
`without(Encode)`. `Request` holds every header, `Authorization`
included, and the body. Reading `token.token` as a `str` stays possible
and is visible in review; making credentials `Secret` throughout waits
for the secret providers ADR.

### 3. Output

One JSON object per line on stderr, format `fastc.log/1`:

```
{"ts":"2026-12-13T10:15:02.123456Z","level":"info","event":"charging {account.id} {amount}","msg":"charging 42 5000","module":"billing","at":"billing.fc:31","request":"4bf92f3577b34da6a3ce929d0e0e4736","route":"POST /accounts/{id}/charge","fields":{"account.id":42,"amount":5000}}
```

- The program's own fields sit under `fields`, so none can collide with
  the fixed keys.
- `ts` is RFC 3339 in UTC with microseconds. `at` is the call site.
- A string field is escaped as JSON. In the text format, below, control
  characters are escaped too, so a value can't forge a second line.
- When stderr is a terminal, the same event is written as text:
  `10:15:02.123 INFO  billing  charging 42 5000  account.id=42 amount=5000`.
  `FASTC_LOG_FORMAT=json` or `text` overrides the choice.
- The version is written by slice 5's versioned writers and listed
  with the other formats in `capabilities-v1.json`.
- Rotation and shipping are left to what runs the program (systemd,
  a container runtime, a collector reading stderr).

### 4. Choosing what's written

- At run time: `FASTC_LOG=warn,billing=debug`. The default is `info`.
  A call below its module's level costs one comparison.
- At build time: `fastc build --log warn` removes `debug` and `info`
  calls from the generated C. They're still checked.

### 5. Request context, written by std.http

- Each request gets an ID: the trace ID of a valid W3C `traceparent`
  header, so the line joins the caller's trace, or 128 random bits.
- While a handler runs, every line it writes carries `request` and
  `route`, the route's pattern and not the path, so IDs and tokens in
  URLs stay out of logs. A worker handles one request at a time, so
  this is one slot per worker, set and cleared by std.http, and needs
  no code in the program.
- A problem response (`problem(…)`) carries the request ID, so a user
  reporting an error can quote it.
- Context the program adds itself (a tenant, a user ID) waits for the
  scoped values ADR (ADR 0062 section 6).

### 6. The access log

`serve` writes one `info` event when each request is answered:

```
{"ts":"…","level":"info","event":"http.request","module":"std.http","request":"…","route":"GET /accounts/{id}","fields":{"method":"GET","status":200,"duration_us":412,"bytes":187}}
```

- No path, query string, header, body or client address. A request no
  route matches has `route` "unmatched".
- `FASTC_LOG=std.http=warn` turns it off.

### 7. Panics

A panic writes an `error` event with its message, its stack trace (the
runtime's existing trace) and the request's context, before the worker
exits and is replaced.

### 8. The event catalogue

Every template is known at compile time, so the compiler lists them:
`fastc docs --logs` prints each event's template, level, module, call
site, and its fields' keys and types, without running the program.
Log pipelines can be configured from it, and a change to it shows in
review.

A field key with two types in one program is refused: `{id}` an `int`
in billing.fc and a `str` in auth.fc. Indexes such as Elasticsearch map
a key to one type and reject or drop the lines that disagree. The fix
is renaming one hole's local.

### 9. Writing never fails or stalls the program

- Lines go into a per-worker buffer, written when a request is
  answered, when the buffer fills, at an `error` event, at a panic and
  at exit.
- If stderr can't take more (a full pipe), the line is dropped and
  counted, and the next line written carries `"dropped": n`. A request
  never waits on a slow log reader.

### 10. Cost, measured rather than promised

- A disabled call: one comparison, no allocation, holes not evaluated.
- An enabled call: no heap allocation beyond the worker's buffer.
- These two are checked deterministically, by counting allocations in
  a test, so they can fail the gate on any machine.
- Plaintext HTTP throughput with the access log on, against off, is
  reported by the benchmark stage. The target is within 5%. Its result
  is statistical, and on an overloaded machine it reports inconclusive
  rather than failing or passing.

## Order of implementation

1. `std.log`: levels, templates, holes, the `Encode` requirement, JSON
   and text output, `FASTC_LOG`, per-call-site encoders. std.http's
   `Request`, `Header`, `Cookie`, `Bearer` become `without(Encode)`.
2. std.http: request IDs and `traceparent`, context on every line, the
   access log, request IDs in problem responses, panic events.
3. `fastc build --log`, `fastc docs --logs`, the field type check,
   `fastc.log/1` in capabilities.
4. The buffer, drop counting, the allocation test and the benchmark
   stage.

Each slice updates the agent quickstart, language spec, feature matrix,
roadmap, std README, editor grammar where syntax is touched, and
capabilities, per the language change contract.

## Not decided here

- Context the program adds (scoped values ADR).
- Spans and `std.trace`.
- Export over OTLP, which needs std.http's client.
- Sampling and collapsing repeated events.
- Logging a client address, which is personal data in many
  jurisdictions; it would be opt-in.

## Consequences

- A secret in a log line is a compile error, not an incident.
- Programs that encode `Request`, `Header`, `Cookie` or `Bearer` today
  stop compiling and must name the fields they mean.
- `print(…)` stays for programs' output on stdout; logs go to stderr.
- std.log is std-only machinery recognised through the registry: no
  annotation system, no new syntax.
