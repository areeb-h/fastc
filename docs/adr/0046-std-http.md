# ADR 0046 — `std.http`: an HTTP/1.1 server

- **Status:** Accepted 2026-12-12. Implemented 2026-12-12, experimental:
  see Implementation status.
- **Date:** 2026-12-12

The signatures below describe the original server. For the optional
request limits on `serve` and `serve_count`, see the
[C2 integration record](0107-structured-concurrency.md#c2-engineering-integration-2026-12-17).

## Context

Phase 6's `examples/todo-api` serves CRUD over HTTP. ADR 0004 puts the
HTTP layer in fastc source on top of `std.net` (ADR 0044), with a parser
fuzzed against a never-crash oracle. `std.net` and `std.sqlite` (ADR
0045) are implemented.

The language shapes the API:

- Functions can be passed to a function, but not stored or returned (ADR
  0007). ADR 0008, which would allow storing them, is proposed, not
  accepted. The route-table design in `docs/language/http-application.md`
  needs stored handlers, so it can't be built yet.
- Lambdas read the variables around them, so a handler can reach a
  database: `serve(l, req => app(db, req))`. A lambda can't use `?`.
- Values can't be changed through a parameter, so a server's connection
  state can only live inside the function running the loop.
- fastc has no clock and no threads a std module can use.

Phase 6's exit checks include a fuzzed parser and a slowloris client that
can't stop other connections.

## Decision

### Exports

```
export type Request(method: str, path: str, query: str,
                    headers: [(str, str)], body: [byte])
export type Response(status: int, headers: [(str, str)] = [], body: [byte] = [])   # defaults since ADR 0055
# Amended 2026-12-24: `file: FileBody? = none` added; see "Files are
# sent from the file".

export type Parsed = Complete(request: Request, used: int) | Incomplete
                   | Invalid(status: int)

export fn header(r: Request, name: str) -> str?
export fn text(status: int, body: str) -> Response
export fn json(status: int, body: str) -> Response
export fn parse(data: [byte]) -> Parsed

export fn serve(l: Listener, handler: fn(Request) -> Response) fails NetError
export fn serve_count(l: Listener, count: int, handler: fn(Request) -> Response) fails NetError
```

### Requests

- **`parse`** reads one request from the front of `data`. `Complete`
  carries the request and how many bytes it used, `Incomplete` asks for
  more bytes, and `Invalid` gives the status to answer with. The server
  uses it, and it is exported so it can be tested and fuzzed directly.
- **`method`** is case-sensitive, as sent. `path` is the target up to `?`
  and `query` what follows it, both raw: percent-decoding is `std.url`'s
  (SL8). Only origin-form targets (`/…`) are accepted.
- **Header names are lowercased**, values have surrounding spaces and tabs
  removed, and order is kept. `header(r, name)` finds the first one,
  ignoring case.
- **Framing is strict** (RFC 9112):
  - Lines end in CRLF. A bare LF, obsolete line folding, a space before a
    header's colon, or a request line that isn't `METHOD target
    HTTP/1.1` or `HTTP/1.0` gives 400.
  - Since 2026-12-25: HTTP/1.1 without a `Host` header, and two `Host`
    headers in either version or one that isn't a host and port, give 400 (RFC 9112 section 3.2); several
    `Connection` headers are read as one list, where `close` wins.
  - A body is read only from `Content-Length`. `Transfer-Encoding` gives
    501, so chunked request bodies aren't supported in v1. Both headers
    together, two different `Content-Length` values, or one that isn't
    digits give 400.
  - (Amended 2026-12-24.) An HTTP/1.1 request without a `Host` header,
    or any request with more than one, gives 400 (RFC 9112, section
    3.2). At most four empty lines before the request line are skipped;
    a fifth gives 400. Every `Connection` header counts: `close` in any
    of them closes. An HTTP/1.1 `Expect` other than one `100-continue`
    gives 417; with `100-continue` and a body still to come, the server
    sends `100 Continue` once the head has arrived, and a request it
    refuses (413, say) is answered without reading the body.
- **Limits are fixed:** the request line and headers fit in 16 KiB (431
  otherwise), with at most 100 headers (431). A body is at most 1 MiB
  (413). These become settings when a workload needs it.

### Responses

- **The server adds** `Content-Length`, a `Date` header, and
  `Connection: close` when it is closing. A handler's own headers come
  first and are sent as given. A header value holding CR or LF is a bug,
  and panics. (Amended 2026-12-24: a header that can't be sent, a value
  with a control character other than tab or a name the server writes
  itself, `content-length`, `transfer-encoding`, `connection`,
  `keep-alive`, `upgrade`, `te` or `trailer`, is answered 500 instead,
  and the access log says 500.)
- `text` sets `content-type: text/plain; charset=utf-8`. `json` sets
  `content-type: application/json` around a body the caller has already
  written as JSON. Encoding and decoding JSON is `std.json`'s, with its
  own ADR.
- **HEAD** gets the headers its GET would get, with the body left out.
- The reason phrase comes from the status code, and is `Unknown` for codes
  the module doesn't name. A status outside `100..=999` panics.

### Connections

- **One readiness loop** over a `std.net` `Poller` runs `serve`. Each
  connection keeps its unparsed input and unsent output. A slow or idle
  client holds one descriptor and stalls no one else.
- **Keep-alive is the default for HTTP/1.1.** `Connection: close`, or
  HTTP/1.0 without `Connection: keep-alive`, closes after the response.
  An HTTP/1.0 connection that stays open is answered with
  `connection: keep-alive`, without which the client waits for the close
  (fixed 2026-12-14, for 0.2.3).
  Pipelined requests are answered in order, one at a time.
- **After an `Invalid`,** the server answers with that status and closes,
  because the rest of the stream can't be trusted.
- **Timeouts:** a connection that has sent part of a request and nothing
  more for 10 seconds, or an idle keep-alive connection after 60 seconds,
  is closed. A client that stops reading has 10 seconds to accept any
  output before the server closes it. This is what stops slowloris.
  (Amended 2026-12-16.) A request must also arrive whole within 30
  seconds, however steadily its bytes trickle, and a new connection that
  sends nothing for 10 seconds is closed.
- **Bounds (2026-12-16):** the server stops reading and answering a
  connection's requests while more than 256 KiB of its responses are
  unsent, and goes on once the peer reads them; it answers at most 64 of
  one connection's requests per turn of the loop; and a worker serves at
  most its file descriptor limit less 64 connections, closing the rest
  as they arrive. A socket it isn't reading is watched without read
  interest (`std.net.watch(read: false)`), so the loop doesn't spin on
  it, and when no descriptor is left, `std.net` accepts and closes the
  waiting connection with one held in reserve rather than leave the
  listener readable.
- **Buffer budget (amended 2026-12-21):** a worker holds at most 64 MiB
  (`FASTC_HTTP_BUFFER_BUDGET` in `std/http.c`) of requests read but not
  yet answered and answers not yet sent, for all its connections
  together; each connection alone stays within the limits above. Past
  the budget, a connection with more to read is answered 503 with
  `retry-after: 1` and closed (after the answer a waiting handler owes
  it). A worker serves at most 65,536 connections
  (`FASTC_HTTP_CONNECTION_CEILING`), or its descriptor limit less 64
  where that is lower. What is left of a connection's input after a
  request, and of its output after a partial write, is counted with all
  the storage it keeps; once less than half of that storage is left,
  the rest is copied out and the storage freed, so each byte is copied
  at most once for each halving. The request of a handler that has
  suspended (ADR 0107) is counted with the storage it was read from
  until the handler answers or is cancelled. The budget is shared by
  all connections, so while it is held, other clients' requests are
  answered 503 as well; to bound how long that lasts, while more than
  half of it is held, a partial request the worker is waiting to read
  (it owes the connection no answer and holds no complete request of
  it) that makes no progress for 1 s, or arrives at under 64 KiB/s on
  average once the worker has waited 2 s for it, is dropped, in
  addition to the usual 10 s stall and 30 s request limits.
- **Every answer is charged to the budget (amended 2026-12-24):** the
  budget is checked wherever an answer is queued, not only before a
  read: for each request a connection's turn answers, pipelined
  requests left for a later turn included, and for the answer of a
  handler that resumes after suspending (ADR 0107). A request that
  arrives with no room left is answered 503 without running its
  handler; an answer that doesn't fit in the room left (the handler has
  run) is replaced by 503 with `retry-after: 1`. Either 503 takes the
  request's place, so pipelined answers keep their order, and the
  connection closes after it. While no other connection holds anything,
  a connection may queue one answer larger than the whole budget, one
  at a time. (Amended again 2026-12-24: an answer `file()` or `files`
  made isn't held, so it is never charged or replaced for its size;
  see the next bullet.)
- **Files are sent from the file (amended 2026-12-24):** `file(path)`
  and `files(prefix, dir)` no longer read a file into the response.
  They open it (as ADR 0057's `files` amendment says), take its length,
  time, device and inode from `fstat` on the descriptor, and answer
  with `Response.file`, a `FileBody` (sealed, never decoded from JSON):
  where it was opened (`dir`, `path`), its device and inode, the number
  of that opening (`opened`), an offset and a length, with `body`
  empty. `FileBody` holds no handle, so a `Response` stays data, `Eq`
  and `Log`, and a route test's `assert res.status == 200` still reads
  it; the descriptor is kept by std/http.c under the opening's number.
  The connection that sends the answer takes that descriptor and holds
  it (an ADR 0042 handle, closed on every path the connection ends by).
  Descriptors a handler opened that its answer doesn't send (a 304, a
  HEAD, an answer middleware replaced) are closed once it has answered
  or suspends, and at most 16 are kept at all, the oldest closed first,
  for answers made outside a server. An answer sent after its
  descriptor was closed (made before serving and sent many times, or
  made before its handler suspended) opens the path again as it was
  opened, a `files` path name by name again, and is answered 503 with
  `retry-after: 1` when the device or inode differ: another file is
  there now, and its head would describe the old one. The server writes
  the head, with the length, then sends the file from the event loop as
  the peer reads: each time the socket is writable it reads up to
  64 KiB with `pread` into a buffer on the stack and sends it with the
  bytes queued before it (`sendmsg`, so a small file goes in the head's
  packet), and what the socket doesn't take is read again next time,
  so a connection holds none of the file and only the head is charged
  to the budget. One connection is sent at most 1 MiB of a
  file per turn of the loop, so a fast reader doesn't keep the others
  waiting. While a file is being sent nothing more is read or answered
  on its connection: the requests pipelined after it wait in the kernel
  and are answered, in order, once it has been sent. Sending a file
  counts as unsent output for the 10 s stall rule (a peer that reads
  none of it for 10 s is closed); it holds none of the budget, so the
  pressed-budget rule below leaves it alone. It holds a second
  descriptor, though, and descriptors are kept as the budget is
  (amended 2026-12-25): a connection is accepted only while sockets and
  the files being sent stay under the worker's limit (its descriptor
  limit less 64), a file is taken for a connection only if that leaves
  room, else it is answered 503 with `retry-after: 1`, and once a
  second's sweep finds them past three quarters of the limit the
  connections making no progress (a file or answer not read, by the
  pressed-budget measures below; a request that stopped arriving; one
  idle for a second) are dropped, those waiting longest first, until
  they hold half. A connection whose handler is working is left alone;
  a client reading slower than those measures (64 KiB a second after
  2 s) can be dropped while the worker is short of descriptors, as it
  can while the budget is pressed. A closed or failed
  connection drops its answer, and the file with it. A file that ends before the length the head
  promised (it shrank while being sent) ends the connection, as nothing
  right can follow; one that grew is sent to the length promised.
  `sendfile(2)` was measured and rejected: the socket keeps the file's
  pages, not their bytes, until they are sent, so a file cut short
  meanwhile sends zeros it never held. Ranges, HEAD and `If-None-Match`
  (ADR 0057) answer a file part as they answer bytes; the access log
  counts the part's length. A worker with no descriptor left to open a
  file answers 503 with `retry-after: 1`, not 404. `res.body_bytes()`
  reads a response's body, whole, from either source (for tests); a
  response with both a `file` and a `body` is answered 500, as one with
  a header that can't be sent is. Rejected: a handle in `Response`
  itself, the simplest owner of the descriptor, which would take `Log`,
  `Eq` and `Data` from every response (ADR 0063 section 2: a handle has
  no written form), and with them the route tests' assertions.
- **Clients that don't read (amended 2026-12-24):** while more than
  half the budget is held, a connection's unsent output must move as a
  partial request must: at each sweep (once a second) the worker sends
  what the peer accepts, and a connection none of whose output was sent
  for 1 s, or sent at under 64 KiB/s on average once it has been owed
  for 2 s, is behind, as is a partial request too slow by the rule
  above. Connections behind are dropped, those making no progress first
  and then those holding the most, until the worker holds a quarter of
  its budget, but only while together they hold at least half of what
  the worker holds: a client that pauses while others hold the budget,
  or an upload arriving steadily while clients that read nothing hold
  it, is kept. A dropped connection's waiting handler is cancelled.
- **Errors on one connection close that connection** and never fail
  `serve`. `serve` fails only when the listener or poller does.
- **`serve` runs until the process ends.** `serve_count` returns after
  answering `count` requests. Goldens use it: a client connects and writes
  its request first, the kernel holds both, `serve_count` answers, and the
  client reads the response, all on one thread.
- **A handler that panics ends the process,** as a panic always does.
  Handlers report failures as responses: 404, 409, 500.

### Implementation shape

`std/http.fc` holds the parser, the loop and the helpers, in fastc as ADR
0004 requires. `std/http.c` is a std shim (ADR 0042, section 8) with two
functions that need the C library's clock: milliseconds from a monotonic
clock, for timeouts, and the `Date` header's IMF-fixdate text.

## Rejected alternatives

- **Routes as values** (`routes([get("/", home)])`). These need stored
  handlers, which ADR 0007 rules out until ADR 0008 is accepted and
  implemented. A handler matches on
  `(req.method, req.path.split("/"))` instead. The route-table design
  comes back once function values can be stored, with this `Request` and
  `Response` unchanged.
- **A blocking server, one connection at a time.** It's simpler, but one
  slow client stops every other, which fails the slowloris check.
- **Handlers that can fail** (`fn(Request) -> Response fails E`). A failure
  type parameter is generics fastc doesn't have, and an untyped failure
  would hide which errors map to which status. `todo-api` maps its
  `SqlError` to statuses in the handler, where `match` makes that
  exhaustive.
- **Chunked request bodies in v1.** They add a second framing path to
  fuzz, and `todo-api`'s clients send `Content-Length`. Refused with 501
  until needed.
- **A client.** Tests use `std.net` with raw requests. A client is a
  separate ADR.
- **Many cores.** The roadmap's one loop per core with `SO_REUSEPORT` needs
  threads or processes a std module can start. `listen` already sets
  `SO_REUSEPORT`, so this comes with the concurrency work, not before.

## Consequences

- A handler runs on the loop's only thread, so a slow handler (a SQLite
  query) delays every connection. Phase 6 measures it.
- Every request allocates its own strings and arrays. Phase 6 measures
  before any buffer reuse.
- The fuzz test feeds `parse` mutated requests under the sanitizers, and
  must never panic, hang or read past the input.
- An integration test serves real HTTP to `curl`, when it is installed.
- `serve_count` is in the public API for tests. It stays as a name to
  freeze at the first release.
- Like every std module, it is labeled experimental until the first
  release (ADR 0043).

## Implementation status

As of 2026-12-12, `std/http.fc` and `std/http.c` implement every export
and behavior above. Details settled in implementation:

- `serve_workers`, one process per core, was added by ADR 0048. `serve`
  and `serve_count` are unchanged.

- The citation of ADR 0008 for "functions can't be stored" was corrected
  to ADR 0007 after acceptance; the decision is unchanged. Since then, ADR
  0008's slice 1 lets functions be stored. The Context above describes
  the language when this ADR was written; a router type is left to its
  own ADR.
- **An error response counts toward `serve_count`,** as an answered
  request, so a test can wait for one.
- **Blank lines before a request are skipped,** as RFC 9112 section 2.2
  allows, and count toward `used`.
- **`Expect: 100-continue` gets no interim response.** The request is
  answered once its body arrives. `curl` sends that header for bodies over
  1 KiB and waits up to a second before sending the body anyway.
- **When accepting fails** (out of descriptors), the server stops
  accepting until the next wait. The listener stays readable, so the loop
  retries every pass, using CPU until a descriptor frees.
- **The parser and the response head are in C** (`std/http.c`), measured
  2026-12-12: the fastc version split, lowercased and trimmed strings, about
  50 allocations a request, and a profile put most of the server's own time
  in copying and allocating. `fastc_http_scan` runs the same checks in the
  same order as the fastc parser did, so every verdict in
  `tests/golden/std_http.fc` is unchanged, and records where each piece
  is, as `std.net` keeps its events. `read_request` makes the head one
  string, from a copy C makes with header names lowercased, and slices
  each piece from it. A `cstr` result becomes a `[byte]` before `to_str`,
  so one string per piece took three allocations; one head string and a
  slice per piece takes one each. With the runtime's ASCII fast path in
  `fc_utf8_invalid_at` and inline array storage, a request went from about
  50 allocations to 24.5. The shim includes `fastc/rt.h` for `fc_utf8_invalid_at`, the
  check `to_str` uses, so the two can't disagree.
- **The response head is built by `fastc_http_begin`, `fastc_http_header`
  and `fastc_http_head_end`,** with the Date header formatted once a
  second. A response header containing a NUL byte now panics, with the
  same message as CR or LF; it was sent before, which RFC 9110 forbids.
  (Amended 2026-12-16: such a response is no longer a panic, which ended
  the worker and every connection it held. It is replaced by a 500
  plain-text response, with a line on stderr that leaves the value out;
  the header is still never sent.)
- Input and output are cut and joined with array slices and `append`
  (ADR 0049). Before those existed, the module copied byte by byte in
  loops, then through a C `memcpy` helper. A response is written into one
  buffer of its exact size by `fastc_http_take_response`, head then body. Input is read in 64 KiB
  pieces, and reading stops after a short read: the socket is empty and
  the poller says when more arrives.
- **Pipelining during a parked handler** (Linux engineering branch).
  Once earlier output has drained, the next read notification while a
  handler is parked changes the watch to disconnects only. TCP retains
  the new bytes. The worker restores normal interest when the handler
  completes, preserving response order. Existing buffered input stays
  with the client. This does not change public `std.net.watch` semantics.
- **The loop polls without blocking for up to 100 µs before sleeping.** A
  worker that slept after each answer had to be woken for nearly every
  request; on the benchmark machine (WSL2) the wakeup cost the sending
  core more than the server's whole answer. With 4 workers on 4 threads
  this took plaintext from 138,000 to 225,000 requests a second. An idle
  worker pays the 100 µs once per wakeup. (Amended for the next release,
  in ADR 0048's implementation status: the loop spins only when its
  last wait for work ended within the 100 µs, and yields between polls.
  Spinning after every request took CPU from the load generator and from
  workers sharing cores.)

Tests:
- `tests/golden/std_http.fc`: the parser's verdicts, and a server
  answering pipelined, HEAD, closing, broken and stalled loopback clients;
- `tests/golden/std_http_fuzz.fc`: 3,000 mutated requests under the
  sanitizers, with the oracle above (200,000 were run once by hand, with
  no failures);
- `crates/cli/tests/std_http.rs`: `curl` against a running server,
  connection reuse, 32 clients at once, 413 and 501, a stalled client
  closed after 10 seconds while another is served, and the todo example's
  full cycle;
- `examples/applications/todo_server.fc`: CRUD over SQLite and HTTP.
- `crates/cli/tests/std_http_workers.rs`: workers serve when the
  supervisor is PID 1, as in a container (ADR 0068 found every worker
  exiting there);
- `bench/http/exit.sh` (ADR 0068, not in the gate): 200,000 mutated
  requests under the sanitizers, and 4,000 slowloris connections while
  another client is answered. That historical check measures progress
  on other connections. The current loop also checks a 30 s limit for
  receiving a whole request, independent of its 10 s progress timeout.
