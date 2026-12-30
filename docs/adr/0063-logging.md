# ADR 0063: Logging

- **Status:** Accepted in principle 2026-12-13; revised after review the
  same day (section "Revisions"). Slices 1 to 5 implemented,
  experimental (sections "Slice 1 as implemented" to "Slice 5 as
  implemented").
- **Date:** 2026-12-13

## Context

A fastc server can log with `print(…)` to stdout, std.http's worker
supervisor writes to stderr when a worker dies, and a panic prints a
stack trace. There is no `std.log`: no levels, no structured output, no
access log, no request IDs. The library roadmap lists `std.log` under
SL9 with "secret redaction" and nothing more.

Each logger elsewhere covers part of the problem:

| | Go `slog` | Rust `tracing` | .NET `ILogger` | Java SLF4J / Log4j 2 | Node `pino` | This ADR |
|---|---|---|---|---|---|---|
| Structured fields | yes | yes | yes | Log4j 2 | yes | yes |
| Stable event identity | no | by convention | event IDs | no | no | `event:`, or the template |
| Restricted types refused by the compiler | no | no | no | no | no | yes |
| Redaction | `LogValuer`, opt-in per type | none built in | classification attributes, applied at run time when configured | none built in | path list, at run time | the type can't reach a checked call |
| Templates interpreted at run time | no | no | no | lookups, Log4Shell (CVE-2021-44228) | no | no |
| Disabled call evaluates arguments | yes | no | no, with source generation | depends on the call | yes | no |
| Calls removed at build time | no | `max_level_*` features | no | no | no | yes |
| Each event's field types checked | no | no | no | no | no | yes |
| Every event listed without running | no | no | partly, source generation | no | no | `fastc docs --logs` |
| Request context without code | no | with a subscriber layer | with scopes | MDC, by hand | child loggers, by hand | yes |

None of these features is new on its own. The combination rests on
what the compiler knows already: what each type gives up through
`without(…)` (ADR 0062 slice 2), which strings are constant (slice 3),
which declarations are std's (slice 4), and every route's pattern
(ADR 0057, metadata in slice 5).

Logging here is operational: best effort, removable, filterable. Audit
records, which must not be lost, are a different thing (section 10).

## Decision

### 1. `std.log`: four levels and a template

```
import std.log

fn charge(account: Account, amount: int) fails PayError {
    log.info("charging {account.id} {amount}", event: "payment.charge.started")
    …
    log.warn("retrying {attempt} of {limit}")
}
```

- `debug`, `info`, `warn`, `error`. No `fatal`: that's `panic`.
- The first argument is a string literal. Its holes are the event's
  fields. A `str` value or a computed string is refused, so the
  template is the same on every line its call writes, and text from a
  request can't become part of it.
- A hole is a name or a field path (`{amount}`, `{account.id}`), and
  the path is the field's key. Any other expression is refused: "name
  it first: `reason = e.message`, then `{reason}`". Holes contain no
  calls, so skipping them when the level is off changes nothing the
  program does.
- `debug`, `info`, `warn` and `error` are `= builtin` (ADR 0062 section
  4): the compiler writes each call's encoder. No format string is read
  at run time.

### 2. The `Log` constraint

Being allowed in a response doesn't make a value safe for operational
logs: a customer record goes to its owner through an authorised route,
and shouldn't go to a log collector. Logging gets its own constraint,
`Log`, alongside `Encode` and `Decode` in ADR 0062's `without(…)`:

```
export type Customer(id: int, name: str, national_id: str, email: str) without(Log)

id = customer.id
log.info("customer loaded {id}")            # allowed: an int, named first
log.info("customer loaded {customer}")      # refused
log.info("customer loaded {customer.id}")   # refused: a path into a type that isn't Log
print("Dear {customer.name}")               # allowed: program output is `Show`
```

- A hole's type must be `Log`. A type is `Log` when its shape can be
  written (the shapes `Encode` accepts: no functions or handles) and it
  doesn't give `Log` up.
- `Log` is given up by `without(Log)`, by an opaque type outside its
  module, and by a record with field rules (`json(visible: …)`, ADR
  0060), so a log line can't show what a view would hide.
- A hole's path may not pass through a type that isn't `Log`. Taking a
  value out of one is an explicit step: name it (`id = customer.id`),
  then log the name. The step is visible in review, and its key is the
  name chosen.
- Like `Encode`, what a type gives up spreads outward through `holds`:
  an array, optional, map, tuple, record or sum type holding a type
  that isn't `Log` isn't `Log`, and a generic type argument decides
  each instance.
- `Log` is independent of `Encode`. A type may be sent and not logged,
  or logged and never sent.
- std.auth's `Secret` becomes `opaque without(Data, Eq, Hash, Log)`.
- `Log` governs operational diagnostics only. Each channel has its own
  constraint, and none stands in for another:

  | Where a value goes | Needs | A `without(Log)` value |
  |---|---|---|
  | `print`, string interpolation: the program's own output and text | `Show` | written in full: showing it is the program's decision |
  | A response or a decoded body | `Encode`, `Decode` | as its type and views allow |
  | A `std.log` hole | `Log` | refused |
  | A `panic` message's holes | `Log` | refused (section 9) |
  | The report of an error leaving `main` or a test | `Show` and `Log` | named by its type, not written out (revision 2026-12-18) |

  An opaque type, `Secret` among them, prints as `Secret(…)` wherever
  it's shown, as now: that comes from `opaque`, not from `Log`. A
  `without(Log)` record that also shouldn't be printed says
  `without(Log, Show)`.

### 3. Credentials restricted where they're read

std.http's `Request`, `Header`, `Cookie` and `Bearer` can be encoded,
printed and logged today: `log.info("{token}")` would write a bearer
token.

- In slice 1 they become `without(Data, Log)`. `Request` holds every
  header, `Authorization` included, and the body.
- In slice 2 a credential's value is a `Secret` from the moment it's
  read: `Bearer(token: Secret[str])` and `Cookie(value: Secret[str])`,
  `sealed opaque without(Data, Log)`. std.auth's functions that check
  a token or session take the `Secret`. Reading the text takes
  `.reveal()`, which a reviewer can find; nothing makes it a `str` by
  accident.
- `Header` stays a plain value for headers that aren't credentials
  (`user_agent: Header`), `without(Log)` until read.

The guarantee is that restricted types can't reach a checked logging
call. A value revealed as a `str` is unrestricted, and the compiler
can't follow it further.

### 4. Event identity and schemas

- `event:` gives an event a stable name: lowercase dotted words,
  `[a-z][a-z0-9_]*(\.[a-z0-9_]+)*`, a string literal. Dashboards and
  alerts key on it, so rewording the message doesn't break them.
  Without `event:`, an event is named by its module and template.
- Several calls may share an event name; their fields must then have
  the same keys and types. That is the event's schema, and a mismatch
  is refused.
- Field types are checked per event, not across the program: `{id}` may
  be an `int` in `account.loaded` and a `str` in `session.created`.
- Collectors that map a key to one type across all events
  (Elasticsearch, for one) can ask: `fastc docs --logs --check-index`
  lists every key with two types, and exits non-zero if there is one.

### 5. Output

One JSON object per line on stderr, format `fastc.log/1`:

```
{"ts":"2026-12-13T10:15:02.123456Z","level":"info","event":"payment.charge.started","msg":"charging 42 5000","module":"billing","at":"billing.fc:31","request_id":"9f1c…","trace_id":"4bf92f3577b34da6a3ce929d0e0e4736","span_id":"00f067aa0ba902b7","route":"POST /accounts/{id}/charge","fields":{"account.id":42,"amount":5000}}
```

- The program's fields sit under `fields`, so none can collide with
  the fixed keys.
- `ts` is RFC 3339 in UTC with microseconds; `at` is the call site.
- Strings are escaped as JSON. The text format (below) escapes control
  characters too, so a value can't start a second line. Both also
  escape the C1 controls (NEL among them), U+2028, U+2029 and the
  bidirectional marks, embeddings, overrides and isolates, which log
  viewers and terminals can take as a line break or use to reorder a
  line (2026-12-24).
- When stderr is a terminal the event is written as text:
  `10:15:02.123 INFO  billing  charging 42 5000  account.id=42 amount=5000`.
  `FASTC_LOG_FORMAT=json` or `text` overrides the choice.
- The format's version is written by ADR 0062 slice 5's versioned
  writers and listed in `capabilities-v1.json`.
- Rotation and shipping belong to what runs the program (systemd, a
  container runtime, a collector reading stderr).

### 6. Choosing what's written

- At run time: `FASTC_LOG=warn,billing=debug`. The default is `info`.
  A call below its module's level costs one comparison.
- At build time: `fastc build --log warn` removes `debug` and `info`
  calls from the generated C. They are still checked.

### 7. Context, scoped to the execution

std.http gives every request three identifiers:

- `request_id`: 128 random bits made by the server. Never taken from
  the request, so it is unique and can be trusted in this service's
  records. Problem responses (`problem(…)`) carry it, so a user can
  quote it.
- `trace_id`: from a valid W3C `traceparent` header (version `00`, 32
  lowercase hex digits, not all zero), so the line joins the caller's
  distributed trace; otherwise made like `request_id`. It is a
  correlation key, not an identity.
- `span_id`: 64 random bits for this request's work; the caller's span
  from `traceparent` is written as `parent_span_id`.

While a handler runs, every line it writes carries these and `route`,
the route's pattern rather than its path, so IDs and tokens in URLs
stay out of logs.

The context belongs to the execution, not the worker. Today a worker
handles one request at a time, so the context is held in one place per
worker, set and cleared only inside std.http, and no program or
library API reads it from there. When structured concurrency runs
several requests in one worker (roadmap C6 to C11), the same context
moves onto the scoped values mechanism (ADR 0062 section 6) and
follows each task. Context a program adds (a tenant, a user's ID)
waits for that ADR.

### 8. The access log

`serve` writes one `info` event, `http.request`, when each request is
answered: method, route pattern, status, `duration_us` and bytes sent,
with the request's context.

- No path, query string, header, body or client address. A request no
  route matches has `route` "unmatched".
- `FASTC_LOG=std.http=warn` turns it off.

### 9. Panics

A panic writes an `error` event, `panic`, with the request's context,
the call site, the runtime's stack trace (function names and source
lines) and the message.

- A panic message goes to operational diagnostics, so when `panic` is
  given a string literal, its holes follow a log hole's rules: each
  needs `Log`, and a path may not pass through a type that isn't `Log`.
- A message built elsewhere and passed as a `str` is the program's
  explicit disclosure and appears as it is. The language spec and
  quickstart say so next to `panic`.
- Messages the runtime writes (an index out of range, an overflow)
  hold only numbers, types and source positions.

### 10. Not an audit log

Operational logging may drop lines, be turned off at run time and be
compiled out. Financial and security audit records may not: they need
durability, consistency with the transaction that caused them, and
tamper evidence. They get their own ADR and library (`audit.record(…)`,
returning a failure the program must handle), not a level of this one.

### 11. Bounded resources

Limits, each with a default, set in `fastc.toml`'s `[log]` table and
overridden by the environment at run time:

| Limit | Default | Environment |
|---|---|---|
| buffer per worker | 64 KiB | `FASTC_LOG_BUFFER` |
| largest event | 8 KiB | `FASTC_LOG_MAX_EVENT` |
| largest string field | 2 KiB | `FASTC_LOG_MAX_FIELD` |

Memory for buffers is workers × buffer: 1 MiB for 16 workers at the
default.

- A string field over its limit is cut at a UTF-8 boundary and the
  event gets `"truncated": true`. An event still over its limit after
  that keeps its fixed keys and drops `fields`, again marked.
- The buffer is written when a request is answered, when it fills, at
  an `error` event, at a panic and at exit.
- A write that takes part of the buffer keeps the rest for the next
  write. Lines are dropped only whole, never cut.
- Sinks are handled by kind, found once at start:
  - Pipes, sockets and terminals are tested with a zero-timeout
    `poll` before each write. If one can't take more, the lines that
    don't fit are dropped and counted. The program never sets
    `O_NONBLOCK` on stderr, which other processes may share.
  - Regular files and `/dev/null` are written directly. A slow disk
    can make a write wait; the documentation says so.
- The count of dropped lines is written as `"dropped": n` on the next
  line that gets through, and at exit.

### 12. Cost: what's checked and what's measured

- A disabled call: one comparison, no allocation, holes not evaluated.
- An enabled call: no heap allocation beyond the worker's buffer, for
  events within the limits of section 11.
- Both are checked deterministically, by counting allocations in a
  test, so they can fail the gate on any machine.
- Plaintext HTTP throughput with the access log on, against off, is
  measured by the benchmark stage, with a target of within 5%. The
  result is statistical: on an overloaded machine it reports
  inconclusive rather than passing or failing.

## Order of implementation

1. `std.log`: levels, templates, holes, `event:`, per-event schemas,
   the `Log` constraint and its spreading, `without(Log)` and
   `without(Show)`, `Secret` without `Log`,
   `panic` literals' holes needing `Log`, JSON and text output, `FASTC_LOG`,
   per-call encoders. `Request`, `Header`, `Cookie` and `Bearer`
   become `without(Data, Log)`.
2. Credentials as `Secret` from extraction: `Bearer` and `Cookie`
   sealed and opaque, std.auth taking the `Secret`, examples and tests
   migrated.
3. std.http: `request_id`, `trace_id`, `span_id`, context on every
   line, the access log, request IDs in problem responses, panic
   events.
4. `fastc build --log`, `fastc docs --logs` and `--check-index`,
   `fastc.log/1` in capabilities, and `fastc.toml`'s `[log]` table
   (moved from slice 5).
5. Limits, the buffer, sink handling, drop counting, the allocation
   test and the benchmark stage.

Each slice updates the agent quickstart, language spec, feature matrix,
roadmap, std README, editor grammar where syntax is touched, and
capabilities, per the language change contract.

## Slice 1 as implemented

`import std.log`, then `log.debug`, `log.info`, `log.warn` and
`log.error`; `crates/check/src/log.rs` checks each call and writes it as
`if enabled(level, module) then write(…) else skip()`, and `std/log.c`
reads `FASTC_LOG` and `FASTC_LOG_FORMAT` once and writes each line with
one `write(2)` call. Tests: `crates/cli/tests/std_log.rs` (JSON and text
lines, the filter, escaping, a cut string and an event over its limit)
and `tests/golden/err_log.fc` (each refusal), with `err_without.fc`
now accepting `without(Show)`.

Where it differs from, or adds to, the decision above:

- A hole needs `Show` as well as `Log`: the message is the holes'
  printed text. A type parameter needs both, `[T: Show + Log]`.
- Field values: numbers and `bool` are written as JSON values, a float
  that isn't finite and every other type as a string of its printed
  text. A record field is the string `Order(id: 42, total: 19.5)`, not
  a JSON object, and a field whose type is a type parameter is a string
  whichever type it takes. Per-call encoders writing records as objects
  were to come with slice 5's allocation-free writer; they didn't (see
  "Slice 5 as implemented").
- Without `event:`, the event is the template with its holes, like
  `"note {note}"`; the schema check pairs it with the module.
- Limits are the defaults of section 11, fixed: a string (the message
  or a field) is cut at 2048 bytes on a UTF-8 boundary, and a line over
  8 KiB keeps its fixed keys and writes `"fields":{}`; both mark the
  event `"truncated":true`. The environment variables came in slice
  5; `fastc.toml` moved to slice 4.
- A call below its level evaluates nothing but the `enabled` check, a
  lookup with no allocation. One that is written allocates its message,
  its fields' text and three arrays; slice 5 removes those.
- Opaque types outside their module and records with `visible:` rules
  give up `Log`. `Secret`, `Request`, `Header`, `Cookie` and `Bearer`
  are declared without it; the generated C of the 25 tests and examples
  using them is byte-identical to the compiler's before slice 1, so
  the constraint costs no allocation, copy or reference count.
- A `panic` message written out has its holes checked against `Log`;
  a message built elsewhere is unchanged.

## Slice 2 as implemented

- `Bearer(token: Secret[str])` and `Cookie(value: Secret[str])`,
  `sealed without(Data, Log)`: only std.http makes one, and the text
  is `token.token.reveal()`. A comparison, log hole, encoding or
  `Viewer(name: token.token)` without it is refused
  (`tests/golden/err_credentials.fc`); printing one writes
  `Cookie(value: Secret(…))` (`routes.out`).
- `Secret` and `reveal` move from std.auth to a new module,
  `std.secret`, with no C. std.http importing std.auth would have
  pasted std.crypto's C into every HTTP program, measured at 1,739
  more lines and 0.06 s to 0.14 s of C compilation for a minimal one.
  `import std.secret.{Secret}` replaces `import std.auth.{Secret}`;
  std.auth imports it for its keys.
- `reveal` is compiler-known: `s.reveal()` and `reveal(s)` are the
  field read in place, borrowed like `token.token` was. A guard
  comparing a token compiles to the same C as before slice 2 except
  for the member path, `((token).token_).value_`, the same address.
  Making a credential adds two by-value moves of a one-pointer struct,
  no allocation or reference count.
- Differs from the decision: `Bearer` and `Cookie` are `sealed`, not
  `sealed opaque`, since their one field is already an opaque `Secret`
  and `opaque` would hide even that. std.auth's `unsign` still takes
  a `str`: overloads are chosen by their first parameter, so
  `unsign(key, session.value.reveal(), purpose: "session")` reveals
  at the call, where a reviewer sees it.
- `Header` stays `without(Data, Log)` with a `str` value.

## Slice 3 as implemented

- `serve(routes, …)` runs each request between
  `fastc_log_request_begin` and `fastc_log_request_end` (std/log.c,
  declared in std.http's extern block; no program can call them). Every
  JSON line written meanwhile carries `request_id`, `trace_id`,
  `span_id`, `parent_span_id` when `traceparent` gave one, and `route`;
  a text line ends with `request_id=… route="…"`.
- `route` is the matched route's method and pattern,
  `GET /orders/{id}`, or `unmatched`. The context keeps a copy of at
  most 255 bytes, cut before a character that doesn't fit whole
  (amended 2026-12-23). `traceparent` is accepted only as
  version `00` with lowercase hex IDs, neither all zero.
- IDs come from a 4 KiB buffer of `getrandom` bytes per worker, one
  system call per 170 requests; a forked process empties what it
  inherited (`pthread_atfork`), so workers never repeat each other's.
- The access log is `info`, event `http.request`, message
  `answered {status} in {duration_us} us, {bytes} bytes`: the method
  and pattern are in `route`, and no path, query, header, body or
  address is written. `FASTC_LOG=std.http=warn` turns it off.
- `problem(…)` answered during a request has `"request_id"`.
- A panic during a request is an `error` event, `panic`, with the
  context, the call site and the message, instead of the plain line;
  the worker then exits and is restarted as before. The runtime has a
  hook for this (`fc_panic_hook`), set only while a request runs.
- Differs from the decision: the panic event has no stack trace, since
  the runtime keeps none for panics (only for raised errors). `serve`
  over a `Listener` with a plain handler, and `serve_workers`, which
  `bench/http` uses, have no context or access log: routes are what
  give a request a pattern.
- Tests: `crates/cli/tests/std_log.rs` runs a server and checks the
  context on handler and access lines, a `traceparent` joining its
  trace, the request ID in a problem, `unmatched`, the panic event, the
  `std.http=warn` filter, and that no path or query reaches stderr.

## Slice 4 as implemented

- `fastc build --log level` leaves every std.log call below `level`
  out of the generated C, std's included (`--log warn` removes the
  access log). Each call is checked first, so a removed call holding a
  `Secret` is still refused. `off` removes every call. The C differs,
  so the build cache keeps the builds apart.
- `fastc.toml`'s `[log]` table, read from the current folder by
  `fastc build` and `fastc run`, each setting checked with its line:
  `level` (`FASTC_LOG`'s syntax), `format` (`json`, `text`, `auto`),
  `max_event`, `max_field`, `buffer` (whole numbers; the manifest
  parser now reads them) and `remove_below`. Precedence, lowest first:
  std/log.c's defaults, then `[log]`, compiled into the program as
  `#define`s, then the environment when it runs. The build floor is
  `--log`, else `remove_below`; nothing at run time brings back a call
  it removed.
- `fastc docs --logs app.fc` writes `fastc.log-catalog/1`: an entry per
  call (event, module, level, site, template, each field's key, type
  and JSON kind), then the two events std/log.c writes itself, `panic`
  and `log.dropped`. `--check-index` lists each key written as two JSON
  kinds (integer, float, boolean, string) with where, and exits 1. Both
  only check the program.
- A program that doesn't import std.log (directly or through std.http)
  has none of it in its C. One that does allocates its two buffers at
  the first line written, from the runtime's heap so allocation counts
  include them; with every call below its level it allocates nothing
  for logging (`logging_allocates_nothing_per_event` checks the
  difference is exactly those two).
- Several workers share stderr. To a pipe or socket a worker writes
  whole lines, at most `PIPE_BUF` (4096) bytes at a time, which a pipe
  writes without interleaving; a single line longer than that is
  written alone and may be. A worker stopped by SIGTERM (as `serve`'s
  supervisor stops them) writes its queue, from where an interrupted
  flush got to, and its dropped count, then dies by the signal as
  before; this is installed only when the program left SIGTERM at its
  default. A forked process starts with an empty queue and count, which
  its parent keeps. `log.dropped` lines now have the fixed keys, `ts`
  to `at`, with the count in `fields`.
- Tests: `crates/cli/tests/log_tooling.rs` (the floor, removed calls
  still checked, `[log]` and its precedence, the catalogue and the
  index check, no std.log in a program without it) and
  `crates/cli/tests/std_log_workers.rs`: four workers under eight
  clients pipelining requests, stopped by SIGTERM while busy; every
  line whole, and for every request answered both its lines written
  or counted. With the `PIPE_BUF` chunking or the SIGTERM write
  disabled, that test fails.
- Limits of what's guaranteed: a SIGTERM during the instant a flush
  moves the queue loses what's queued; SIGKILL, and the supervisor's
  SIGKILL five seconds after SIGTERM, lose it too. A count carried on a
  line queued just as SIGTERM arrives can be written twice, never
  lost.

## Slice 5 as implemented

- An enabled call is `if enabled(level, module) then <write> else
  skip()`, the write a compiler node (`LogWrite`) instead of a call.
  The emitted C formats the message, then each field, with the
  runtime's formatter into one fixed buffer of std/log.c, which
  escapes, cuts and appends it to the line. The runtime's `FcBuf` has
  a fixed mode for this: it never grows, and text that doesn't fit is
  cut and marked. Every kind of value formats in place, so an enabled
  event allocates nothing, whatever its holes' types; evaluating a
  hole is the program's own work (`{a + b}` on strings allocates).
- The formatter no longer allocates for a width, `{x:>10}`: the value
  is written in place and the padding moved in front of it. An `int`
  hole without a spec is written directly (`fc_buf_int`), in every
  string template.
- Limits are read from the environment once, each clamped:
  `FASTC_LOG_MAX_EVENT` 8 KiB (512 B to 8 KiB), `FASTC_LOG_MAX_FIELD`
  2 KiB (16 B to the largest event), `FASTC_LOG_BUFFER` 64 KiB (the
  largest event to 64 MiB). The buffer and the formatter's buffer are
  allocated once, at the first logging call; a worker forked after
  that has its own copy.
- Outside a request a line is written at once. Under `serve(routes,
  …)` lines are queued, and the queue is written when the worker
  finds nothing ready and is about to wait, when it fills, at an
  `error` event, at a panic and at exit. This differs from section
  11's "when a request is answered": a busy worker writes many
  requests' lines with one `write`, 0.006 writes per request under
  load in the measurement below, and an idle worker writes before it
  sleeps, so a line waits no longer than the worker is busy.
- Sinks are told apart with `fstat` at the first call. A pipe, socket
  or terminal is polled with a zero timeout before each write; at exit
  and at a panic, the last chance to write, it waits up to a second
  for a reader. Lines are dropped whole and counted; the next line
  written ends with `"dropped":n` (text: `dropped=n`), and a count no
  line carried is written at exit as
  `{"level":"warn","event":"log.dropped","dropped":n}`.
- The route's label, `GET /orders/{id}`, is made once with the table
  (`Route` gains `label`) instead of on every request, and the
  timestamp's date and time are formatted once a second.
- Tests (`crates/cli/tests/std_log.rs`): the allocator's calls are the
  same for 100 events as for 1000, with logging on and off, counted by
  the runtime's allocation instrumentation (`FC_RESEARCH_ALLOC_WORK`);
  20000 lines into a pipe nobody reads finish in time with whole lines
  only, and a file takes all 20000; after a reader comes late, the
  lines written plus the `dropped` count on the last are exactly
  20000.
- The benchmark stage is `bench/http/log_overhead.sh`, run by the gate
  as `log_cost` (skipped without `oha`): `bench/http/fastc/logged.fc`,
  one `serve` route, with the access log to `/dev/null` and off,
  alternating, one worker on one CPU. It fails only on a clear "over"
  verdict. On the development machine (Ryzen 7 7700X, WSL2), 7 rounds
  of 4 s: median 78 915 req/s on, 82 669 off, a cost of 4.5%, but the
  rounds of one setting spread 6.4%, so the verdict is inconclusive.
  Before batching and the changes above the cost was about 12%.
  Later gate runs: medians of 5.4% and 6.2%, inconclusive; then, on
  2026-12-13 (the ADR 0065 batch), 5.6% with a 4.6% spread, a measured
  verdict over the 5% target; at ADR 0067's O1, which changes no
  generated C, 8.9% with a 7.3% spread (over), then 5.1% with a 5.7%
  spread on a rerun (inconclusive). The cost is open, to be measured on a
  controlled machine; the target is unchanged.
  2026-12-30, on the gate's machines: 5.9% (spread 5.3%) and 5.1% (2.4%),
  over. Counted by callgrind, an access-log line took 2,339 instructions
  of a request's 43,860. Lines are now built where they wait in the
  queue instead of being copied there, the texts that come back line
  after line (level and event, module and call site, route) are kept
  whole, and short pieces are stored without a call.
- Not done, and moved: `fastc.toml`'s `[log]` table went to slice 4,
  with the other build-time settings. Records are still written as their
  printed text, not as JSON objects; per-call encoders aren't
  scheduled.

## Not decided here

- Audit records (section 10).
- Context a program adds, through scoped values.
- Spans inside a request, and `std.trace`.
- Export over OTLP, which needs std.http's client.
- Sampling, and collapsing repeated events.
- Logging a client address: personal data in many jurisdictions, and
  opt-in if added.

## Consequences

- Restricted types can't reach a checked logging call, and a type that
  shouldn't be logged says so once, where it's declared.
- Programs that encode, print or log `Request`, `Header`, `Cookie` or
  `Bearer` today stop compiling and must name the values they mean.
  Code reading a token as a `str` changes in slice 2.
- `print(…)` stays for program output on stdout; logs go to stderr.
- No annotation system and no syntax beyond a named argument: std.log
  is std machinery the compiler finds through its registry.

## Revisions

Revised 2026-12-13 after review of the first draft:

- `Log` is its own constraint instead of reusing `Encode`, and records
  with field rules give it up.
- Credentials become `Secret` from extraction (slice 2), not only
  unencodable.
- `event:` gives a stable identity independent of the wording.
- Field types are checked per event; the program-wide check is
  `--check-index`, on request.
- Audit records are kept out of this ADR.
- Limits, truncation, partial writes and each kind of sink are
  specified.
- `request_id` is made locally; a client's `traceparent` gives
  `trace_id` only; context is scoped to the execution.
- Panic messages follow section 9's rules.
- Second revision, 2026-12-13: `Log` no longer changes how values print.
  `Show` governs program output, `Encode` responses and `Log`
  diagnostics (section 2's table); paths through a type that isn't `Log`
  are refused, so taking a value out is an explicit, named step; panic
  literals' holes need `Log`.
- Claims are stated as what is enforced: restricted types can't reach
  checked calls, templates are never interpreted, supported sinks don't
  wait for readers, and enabled calls allocate nothing beyond the
  buffer within the limits.

### Exit checks for `without(Log, Show)` (ADR 0070, 2026-12-15)

This ADR had none for the two constraints it adds to ADR 0062's
`without(…)`. Written from section 2, they are all met at `3313d0d`,
in `tests/golden/err_log.fc`:

- A type declared `without(Log)` is refused in a log hole, and so is a
  type holding it (`Wallet` holds `Card`).
- A field path read out of such a type is refused, with the help to
  name the part first.
- A record with `visible:` rules gives up `Log`.
- std.secret's `Secret` is refused in a hole.
- A type declared `without(Show)` is refused by `print`.

They promote with `without_constraints` (ADR 0062). The rest of this
ADR (`checked_logging`, `std.log`) stays experimental until section
12's cost target is measured on a controlled machine.

### The report of an error leaving `main` or a test (2026-12-18)

The report written to stderr when an error reaches the end of `main` or
of a test is an operational diagnostic, so it follows the rule
`assert … fails` follows (ADR 0093 T2): an error whose type isn't
`Show` or `Log` (declared `without(…)`, holding such a type, with
`visible:` rules, or opaque outside its module) is named by its type,
`error: a value of type T, which can't be shown`, and each member of a
set of errors on its own; other errors are written out as before. The
checker records which (`HProgram::unshown_errors`) and the C backend
writes the name. Tests: goldens `fail_main_unshown` and
`fail_main_unlogged`;
`an_error_leaving_a_test_or_main_is_named_when_it_cant_be_shown` in
`crates/cli/tests/testing.rs`.

### An `assert`'s message (2026-12-22)

An `assert`'s message becomes a hole of the panic report the parser
writes for it (`crates/syntax/src/parser/test_decl.rs`), so a message
written out with holes of its own put them in the report without the
section 9 check: `assert ok, "card {card}"` wrote a `without(Log)`
value. The checker now checks a string written out in a hole of a panic
message hole by hole, as it checks the message itself, so that line is
refused as `panic("card {card}")` is. Found while porting the check to
Fastc (ADR 0097 section 27). Test: golden `err_log`.

### What an `assert` in a test may read (2026-12-25)

`assert a.balance == 5` becomes a panic whose message holds `a.balance`,
so section 9's rule refused it when `a`'s type isn't `Log`, one with
`visible:` rules for example, and the help spoke of a log line. In a
`test` block the message goes to who runs the tests, on data the test
made, so there the value's own type decides: a `str` or an `int` read
out of such a record is shown, a `Secret` or another value that isn't
`Log` is refused as before, and so is a part of a type declared
`without(Log)`: CI keeps test output, and that type's author said it
holds what no log may. In every other function, an `assert` there
included, the rule is unchanged, and the help names the panic or
`assert`. Test: `assert_reads_parts_of_records_left_out_of_logs` in
`crates/cli/tests/testing.rs`. A function is a test's by where it was
written, not by its name: one declared as `__test_7` follows the rule.
A side holding a call, `assert load().email == "x"`, follows it too; it
is bound to a name before the report is written, which hid what it read.
So do an `assert`'s own message, which went into the report as one
finished string, a string written inside another, and a message that is
only a field, `panic(p.value)` (golden `err_panic_message_log`).
An index, a slice, `?` and `catch` give what they read as it is, so the
rule follows them, and it looks into the branches of an `if` and a
`match` and the items of an array, a tuple and a map written there,
also where a path starts at one (`[p.value][0]`), and at the fields of a
record or a variant built there, by its name or by `with` (golden
`err_panic_message_through`). A value computed from a field,
`p.value.upper()`, a function call's result and a name are the program's
own and
are shown, as in a log line.
