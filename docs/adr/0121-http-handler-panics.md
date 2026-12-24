# ADR 0121: A panicking request handler in std.http

- **Status:** Accepted 2026-12-19; slice P1 implemented; P2 and P3 planned
- **Date:** 2026-12-19
- **Builds on:** ADR 0048 (worker processes and their supervisor), ADR
  0107 slice C2 (request tasks), ADR 0063 (panic events in std.log)
- **Batch item:** B6.12 (`docs/next-batches.md`)

## Context

A panic in Fastc ends the process (`fc_panic`, exit status 101): there
is no unwinding, and generated code has no cleanup path for it. What a
panicking handler does to a std.http server depends on how it serves:

- `serve(routes: …)` and `serve_workers` run worker processes under a
  supervisor (ADR 0048). The worker that read the request dies, the
  supervisor logs its exit status and starts another at once (a worker
  that had started serving never counts toward `WorkersFailing`, fixed
  2026-12-12). The server keeps serving, but the client whose request
  panicked gets its connection closed without an answer, and so does
  every other connection that worker held, parked request tasks
  included.
- `serve(l, handler)` and `serve_count` serve from the calling process
  (ADR 0048: "`serve` and `serve_count` stay as they are"). A panic ends
  the server.

The batch item asks for the request to be answered 500, the panic
logged, and serving to go on.

## Options

1. **Recover in the process: `setjmp` before each handler, `longjmp`
   from `fc_panic`, answer 500, continue.** Rejected for now. A panic can
   come from anywhere: inside a runtime function half way through
   changing a map, an array or the region allocator's state; inside a
   resumable frame chain (ADR 0107) whose scheduler bookkeeping is mid
   update; after a handler took a std.memory block or entered a region.
   Jumping out skips every release the compiler placed after that point,
   so each panic leaks what the request held (reference counts never
   reach zero; `Secret` values are never wiped, only freed when the
   process ends), leaves SQLite statements and transactions open on a
   connection the next request uses, and can leave shared runtime state
   inconsistent, which is memory unsafety, not only a leak. Making it
   sound needs a request to own everything it allocates (a region per
   request that nothing escapes, ADR 0067 O5), handles that roll back
   on abandonment, and runtime operations that are atomic with respect
   to a panic. That is option P3 below, not something to bolt on.
2. **Make the process the unit of recovery, and answer before dying.**
   The process ends exactly as today, so nothing it held can be reused
   in a broken state: memory, regions, blocks, secrets and frames go with
   the process; SQLite rolls back an unfinished transaction when its
   journal is next opened; PostgreSQL rolls back when the connection
   drops. Before it ends, the request that panicked gets a 500.
3. **Supervise `serve(l, handler)` too**, running it as one worker under
   the ADR 0048 supervisor. It would keep a one-process server alive,
   but changes what `serve` is: a value a handler kept in memory (an
   in-memory SQLite database opened before `serve`) would silently reset
   to its state at the fork after each panic, signals reach a supervisor
   instead of the server, and `serve_count`'s count would span restarts.

## Decision

Option 2 now (slice P1), with option 3 and option 1 recorded as planned
slices.

**P1 (implemented 2026-12-19).** While a request is handled, std.http
arms its connection for a panic answer:

- before calling a handler, and before resuming a parked one, std.http
  passes the connection's socket to its C shim
  (`fastc_http_panic_arm`), only when nothing else waits to be sent on
  that connection: behind an answer not yet sent, a 500 would land in
  the middle of the stream, so then nothing is armed and the connection
  is only closed, as before;
- it disarms once the answer is queued (`wire_bytes` included, so a
  handler returning a status outside 100–999 is answered 500 too) or the
  handler is parked again;
- `fc_panic` and the stack overflow handler (runtime/src/stack.c) first
  call `fc_panic_notify`, a hook in the runtime that std.http sets. It
  sends `HTTP/1.1 500 Internal Server Error` with `content-type:
  text/plain; charset=utf-8`, `content-length: 26`, `connection: close`
  and the body `500 Internal Server Error` (no body for HEAD), without
  waiting (`MSG_DONTWAIT`), shuts the sending side, and reads off up to
  64 KiB of unread input so closing doesn't reset the answer. It uses
  only `send`, `shutdown` and `recv`, so it is safe in a signal handler;
- then the panic is reported as before: `panic at FILE:LINE: …` on
  stderr, or std.log's `panic` event under `serve(routes: …)` (ADR
  0063); the process exits 101, and a supervisor logs the exit and
  starts the worker again (ADR 0048). No request data is written: the
  answer is a constant, and the panic message is the program's.

The socket number comes from std.net: `fastc_net_accept` records the
socket it last gave, and std.http reads it right after `accept` into its
`Client` record, which owns that connection for as long as the number is
used, so it is never another connection's.

What a panicking request costs, after P1:

| How it serves | The panicking request | Other connections of that process | Serving |
| --- | --- | --- | --- |
| `serve(routes: …)`, `serve_workers` | 500 | closed | the worker restarts at once, or after a growing wait when it keeps ending (amended 2026-12-24) |
| `serve(l, handler)`, `serve_count` | 500 | closed | ends (exit 101) |

**P2 (planned): supervise `serve(l, handler)`** as one worker, opt-in
(`serve(l, handler, restart: true)` or similar), after a decision on
in-memory state; until then the guide steers servers to
`serve(routes: …)` or `serve_workers`.

**P3 (planned): recover in the process** when a request's allocations
are confined to a region that is freed on panic, its handles can be
abandoned safely, and the runtime operations it calls can't be left
half done. Until then, a panic always ends its process.

## Denial of service

A client that can make a handler panic can end a worker with each
request. Each costs a fork and the worker's `setup` (opening its
database), drops that worker's other connections, and writes two lines
to stderr (the panic and the restart). The attack never stops the
server (ADR 0048's fix of 2026-12-12), and P1 adds no work for it: one
non-blocking send. A panic reachable from input is a bug to fix;
operators should alert on the restart lines.

**Restart backoff (amended 2026-12-24).** Immediate restarts let one
client end a worker thousands of times a second, flooding the logs and
taking the CPU. Now a worker that had served and ends within 10 s of
starting, as the one before it in its slot did, waits before it is
started again: 100 ms for the second such exit in a row, twice as long
for each one after, up to 1 s (`FASTC_HTTP_BACKOFF_MS`,
`FASTC_HTTP_BACKOFF_MAX_MS` and `FASTC_HTTP_STEADY_MS` in
`std/http.c`). The first exit is still restarted at once, a worker that
lived 10 s starts the count again, and the other workers go on serving
meanwhile; on Linux, connections steered to a waiting worker's socket
wait in its queue. The supervisor logs each slot's exits at most once a
second, with the number it left out (`starting another in 400 ms (3
earlier exits in its slot not logged)`), and since a worker logs at
most one panic before it ends, the panic lines are bounded the same
way. The cost is that a worker crashed repeatedly serves less, up to a
second at a time; the alternative was letting one client spend the
machine's CPU on forks.

## Consequences

- A client sees `500` instead of a reset for the request that hit a
  panic or, in release builds, a stack overflow, in every std.http
  server and debug builds too (a debug build's stack overflow is
  AddressSanitizer's and gets no answer).
- `fc_panic_notify` is runtime state: set by the one thread running
  Fastc code, read only by that thread and its signal handler, and
  cleared before it is called, so a panic inside it can't loop.
- The runtime change is a hook pointer and two calls; std.http's C
  shim gains the answer and its arming, std.net records the accepted
  socket. Per request, the server makes two more calls into C.
- Not changed: the handler's code, request tasks, the 503 and 504
  answers, the supervisor and its exit statuses. (Amended 2026-12-24:
  the supervisor now waits before restarting a worker that keeps
  ending, and rate-limits its restart lines; see Denial of service.)

## Validation (2026-12-19)

- `crates/cli/tests/std_http.rs`
  `a_panicking_request_is_answered_500_before_the_process_ends`: a
  `serve(l, handler)` server, release and debug: `GET` and `HEAD` of a
  path that indexes past an array's end, and (release) a path that
  overflows the stack, are answered 500 with `connection: close`, the
  body only for `GET`; the process exits 101 with the panic on stderr; a
  panic behind a pipelined answer not yet sent gets no 500.
- `crates/cli/tests/std_http_tasks.rs`
  `a_handler_panicking_after_a_sleep_is_answered_500`: a handler parked
  in `sleep` that panics when resumed, debug and release.
- `crates/cli/tests/std_http_workers.rs`
  `requests_that_panic_restart_workers_and_never_stop_the_server`: each
  of twelve panicking requests is answered 500 and the server keeps
  answering.
- (2026-12-24) `crates/cli/tests/std_http_workers.rs`
  `a_worker_that_keeps_panicking_is_started_again_after_growing_waits`:
  one worker, panicking requests for 3 s: fewer than 30 are answered
  (thousands before), the waits reach 1 s, at most six restart lines are
  logged, and the server answers afterwards.
