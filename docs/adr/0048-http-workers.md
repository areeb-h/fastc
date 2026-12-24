# ADR 0048 — `std.http` workers: one process per core

- **Status:** Accepted 2026-12-12. Implemented; see Implementation status.
- **Date:** 2026-12-12

The original signatures below predate the per-worker request limits.
Both `serve_workers` and `serve_workers_on` accept the trailing arguments
in the [C2 integration record](0107-structured-concurrency.md#c2-engineering-integration-2026-12-17).

## Context

`std.http` (ADR 0046) serves on one readiness loop in one thread. The
HTTP benchmark in `bench/http/` shows it at Fiber v3's speed on one core
and about a third of Fiber's and axum's on four, because it uses one.
Phase 6 plans "one `epoll` loop per core with `SO_REUSEPORT`, sharing
nothing between cores".

What the language and runtime allow:

- **Reference counts aren't atomic,** and fastc has no threads a program
  can start. Sharing a value between threads would need both, which is
  the concurrency phase's work.
- **A handle owns a C resource** (ADR 0042). SQLite's documentation says
  a connection must not be carried across `fork`: each process opens its
  own.
- **Function values exist** (ADR 0008), so a function can return the
  handler it builds, with the state it reads.
- `std.net.listen` already sets `SO_REUSEPORT`, so several sockets can
  listen on one port and the kernel spreads connections among them.
  (It no longer does; `serve_workers` binds its sockets itself, amended
  2026-12-14 in the implementation status.)

## Decision

### Export

```
export fn serve_workers(address: str, port: int, workers: int,
                        setup: fn() -> fn(Request) -> Response) fails NetError
```

```fastc
import std.http.{Request, Response, serve_workers}
import std.sqlite.{Db, open}

fn worker() -> fn(Request) -> Response {
    db = open("todos.db") catch e => panic("open: {e}")
    r => app(db, r)
}

fn main() {
    serve_workers("0.0.0.0", 8080, 0, worker) catch e => panic("{e}")
}
```

### Behavior

- **Workers are processes.** `serve_workers` starts `workers` copies of
  the program with `fork`, or one per core it may run on when `workers` is
  0 (`sched_getaffinity` on Linux, so `taskset` is respected). Each runs
  `setup`, listens on `address:port` with its own socket, and serves with
  the handler `setup` returned, exactly as `serve` does.
- **Nothing is shared.** Each worker has its own memory, handles and
  database connections, opened in `setup` after the fork. A value a
  handler changes, such as a counter in a map, is per worker; state all
  workers see belongs in the database.
- **The parent supervises.** It serves nothing. A worker that exits or
  panics is started again after a short delay, with the reason on stderr.
  (Amended 2026-12-24: one that keeps ending within 10 s of starting
  waits longer each time, up to 1 s, and each slot logs its exits at
  most once a second; ADR 0121, Denial of service.)
  SIGTERM or SIGINT to the parent stops every worker and returns.
- **Starting fails early.** The parent checks the address can be bound
  before forking, and fails with `NetError` if not. A worker that exits
  within its first second, every time, three times in a row, stops the
  parent with an error, so a broken `setup` doesn't restart forever.
  Only a worker that exits before reading a request counts (amended
  2026-12-12, below).
- Output buffered before the fork is flushed first, so it isn't printed
  once per worker.
- `serve` and `serve_count` stay as they are: one loop, in this process.

### Implementation shape

`std/http.fc` gains `serve_workers`; `std/http.c` gains `fork`,
`waitpid`, signal forwarding and the core count. Linux and macOS share the
code except the core count, which is `sysconf(_SC_NPROCESSORS_ONLN)` on
macOS.

## Rejected alternatives

- **Threads in one process.** Faster to share caches, but every reference
  count would have to become atomic, or the compiler would have to prove
  nothing crosses threads. That belongs to the concurrency phase, and
  share-nothing processes give the same scaling without it.
- **One listener accepting for all workers.** The workers would contend
  for one queue; `SO_REUSEPORT` gives each its own.
- **`setup` returning state instead of a handler.** That needs generic
  types (`Route[S]`). A function returning a handler expresses the same
  thing with what exists.

## Consequences

- Memory grows with the worker count: each has its own heap and
  connections.
- SQLite in several processes: reads run in parallel, writes wait on a
  lock (5 seconds, as `open` sets). WAL mode, `PRAGMA journal_mode=WAL`,
  lets reads continue during a write; the todo example will set it.
- Windows has no `fork`; `serve_workers` isn't available there until an
  ADR settles process creation.
- Exit checks:
  - an integration test: several workers answer on one port, a worker
    killed with SIGKILL is replaced, and SIGTERM stops them all;
  - a worker's `setup` panicking at start fails `serve_workers` instead of
    restarting forever;
  - `bench/http/` runs fastc with one worker per core, next to Fiber and
    axum on the same cores.

## Implementation status

As of 2026-12-12, `serve_workers` in `std/http.fc` and its supervisor in
`std/http.c` implement the decision above. Details settled in
implementation:

- **`NetError` gained `WorkersFailing`** (ADR 0044's implementation
  status), for workers that exit within a second of starting three times
  in a row. A fork that fails gives `Other(code)` with its errno.
- A worker that exits is logged to stderr with its pid and exit status or
  signal, and restarted after 200 ms.
- **A request can't stop the server** (fixed 2026-12-12). Every exit
  within a second used to count, so three requests reaching a panic, each
  right after a restart, stopped the parent with `WorkersFailing`: a
  remote off switch. Now a worker marks itself in memory shared with the
  parent when it starts reading requests (`fastc_http_scan`); one that
  exits after that is restarted at once (after a growing wait when it keeps ending, since 2026-12-24: ADR 0121) and never counts. The panic still
  ends that worker's other connections; answering it with 500 and going
  on is a separate decision. (ADR 0121, 2026-12-19: the panicking
  request is now answered 500 before the worker ends; recovering in the
  process is planned there.)
- **Workers serve under PID 1** (fixed 2026-12-14, ADR 0068). A new
  worker sets its parent-death signal, then exits if its parent already
  changed, in case the parent died before the signal was set. It used to
  test `getppid() == 1`, which stopped every worker in a container,
  where the supervisor is PID 1. It now compares with the supervisor's
  pid, recorded before `fork`.
- **Workers aren't pinned to cores.** Pinning each to one core of the
  affinity mask was measured and changed nothing, so it was removed.
- **No other process takes the port** (fixed 2026-12-14, for 0.2.3).
  Each worker used to call `listen`, which set `SO_REUSEPORT`, so a
  second copy of the server, or any process of the same user setting
  `SO_REUSEPORT`, could bind the same port and be handed a share of the
  connections without an error anywhere. Now the parent binds the sockets
  before any worker starts and holds them until all have stopped, so the
  port also stays taken while workers restart, and connections wait in
  its queue instead of being refused. On Linux it first binds the port
  without `SO_REUSEPORT`, which fails with `AddressInUse` if anything
  holds it, then binds one `SO_REUSEPORT` socket per worker and attaches
  a classic BPF program (`SO_ATTACH_REUSEPORT_CBPF`) that picks one of
  these sockets by a hash of the client's port: a socket another process
  adds to the group is never picked. Each worker keeps its own queue.
  Where the group can't be made (not Linux, or a kernel that refuses the
  program), the workers share one ordinary socket and each accepts one
  connection per wakeup, so a burst isn't taken by whichever woke first.
  A process of the same user that sets out to interfere can still attach
  its own program to the group, as it could trace the server; the
  boundary is the user, as for files. Measured on loopback with 3
  workers: 300 keep-alive connections opened at once went 101, 101 and
  98 to the workers; one shared socket with one accept per wakeup gave
  216, 46 and 38, and with no limit 60, 2 and 2 of 64. Test:
  `no_other_process_takes_the_workers_connections` in
  `crates/cli/tests/std_http_workers.rs` (a second copy fails with
  `AddressInUse`; a `SO_REUSEPORT` socket on the port is handed none of
  100 connections), which fails on 0.2.2.
- **A worker spins only when work came quickly** (fixed for the next
  release). After each pass the loop polled without blocking for 100 µs
  before sleeping (ADR 0046). A worker whose next request came later
  spent those 100 µs every time, and where workers outnumber the free
  cores (8 workers on 4 CPUs, or the load generator on the same cores)
  the spinning took CPU the generator and the busy workers needed. A
  user saw 8 workers answer 19% fewer new connections a second than 4
  (WSL2, `ab`). Now the loop spins only when its last wait for work
  ended within 100 µs, and calls `sched_yield` between polls so a
  process waiting for the core runs first. One worker answering requests
  2 ms apart used 190 µs of CPU per request before and 90 after; the
  rest is the wakeup, which a VM makes dear. Test:
  `a_worker_with_requests_far_apart_sleeps_instead_of_spinning` in
  `crates/cli/tests/std_http_workers.rs`, which fails with the old loop.
  In the same change a new connection takes four system calls fewer
  (ADR 0044) and SQLite connections drop their mutex (ADR 0045).

  Measured on 2026-12-14 on a shared 4-CPU cloud VM (Xeon 2.1 GHz),
  server and generator on the same 4 CPUs, 50 connections, a list of 10
  rows from SQLite in the default journal mode, the median of three runs;
  run-to-run spread was 10-30% and another job was loading the machine.
  Server CPU is all workers' user and system time over the requests
  answered:

  | Generator | Connections | Workers | 0.2.3 req/s | now req/s | 0.2.3 server CPU per request | now |
  |---|---|---:|---:|---:|---:|---:|
  | `ab` | new each request | 1 | 20,770 | 26,940 | 40 µs | 34 µs |
  | `ab` | new each request | 4 | 31,702 | 29,365 | 76 µs | 73 µs |
  | `ab` | new each request | 8 | 25,379 | 24,329 | 98 µs | 74 µs |
  | `ab -k` | kept | 1 | 24,896 | 25,805 | 40 µs | 38 µs |
  | `ab -k` | kept | 4 | 83,015 | 114,838 | 33 µs | 26 µs |
  | `ab -k` | kept | 8 | 78,608 | 115,814 | 40 µs | 26 µs |
  | `oha` | new each request | 4 | 36,836 | 38,171 | 53 µs | 43 µs |
  | `oha` | new each request | 8 | 29,736 | 41,294 | 80 µs | 42 µs |
  | `oha` | kept | 4 | 67,987 | 80,576 | 30 µs | 29 µs |
  | `oha` | kept | 8 | 64,438 | 70,370 | 41 µs | 32 µs |

  With a new connection per request and more than one worker, `ab` is
  the limit, before and after: it is one thread, and here it spends about
  30 µs of CPU per connection (about 33,000 a second on one core), so
  the list and the dearer `LIKE` search come out at the same rate with 4
  workers (31,702 and 35,275 on 0.2.3) though one worker answers the search 20%
  slower. Workers that sleep are woken for each connection, which also
  costs `ab` (its CPU per connection rose from 31 to 37 µs at 8
  workers), so those rows didn't improve. The kernel spreads `ab`'s
  connections evenly: 20,000 went 5,017, 5,105, 4,909 and 4,969 to 4
  workers.
- `examples/applications/todo_server.fc` serves from one worker per core,
  creating its table and setting WAL mode once before the workers start.

Measured with `bench/http/run.sh` on 2026-12-11 (WSL2, 3 cores with 2
threads each; `results.md` holds the full table), after the `std.http`
changes in ADR 0046's implementation status. Requests a second:

| Server CPU | Endpoint | fastc | Fiber v3 | axum |
|---|---|---:|---:|---:|
| 1 thread | /plaintext | 101,075 | 66,147 | 80,192 |
| 1 thread | /db | 44,203 | 24,452 | 34,987 |
| 1 core, 2 threads | /plaintext | 231,052 | 181,924 | 203,122 |
| 1 core, 2 threads | /db | 97,598 | 54,858 | 69,597 |

With 4 server threads the load generator had one core left and capped
all three servers near 220,000 for plaintext, so that layout isn't in
the script.

Tests: `crates/cli/tests/std_http_workers.rs` (several workers on one
port, a SIGKILLed worker replaced, SIGTERM stopping all and returning, a
failing `setup` ending in `WorkersFailing`, a taken port failing before
any worker starts, twelve panicking requests leaving the server
answering, and workers serving with the parent as PID 1 under
`unshare -rpf --mount-proc`).

## Amendment: binding before serving (next release)

`serve_workers` bound its sockets and started the workers in one call, so
a program couldn't learn the port the system chose for port 0, or report
a taken port before opening its database, except by binding a probe
socket, closing it and binding again, which races any other process.
`serve` already took a bound `Listener`; the workers now have the same
two steps:

```
export type WorkerListener(listener: Listener, workers: int, group: int) sealed opaque without(Data, Eq, Hash)
export fn listen_workers(address: str, port: int, workers: int = 0) -> WorkerListener fails NetError
export fn port(w: WorkerListener) -> int
export fn serve_workers_on(w: WorkerListener, setup: fn() -> fn(Request) -> Response) fails NetError
```

and `serve(routes:, …)` takes `listener: WorkerListener? = none`.
`serve_workers(address, port, workers, setup)` is now
`serve_workers_on(listen_workers(address, port, workers)?, setup)`.

- **Why not a plain `Listener`.** On Linux the workers' sockets are a
  group made when binding (one socket per worker, connections steered
  among them only), and an ordinary listener can't join one afterwards:
  it would need `SO_REUSEPORT`, which this ADR's 0.2.3 amendment refuses
  for port hijacking. Accepting from only the first socket, as
  `serve(w.listener, …)` would, would leave the other sockets'
  connections unanswered, so the type is `sealed opaque`: only the
  workers serve it.
- **One group per process.** The group is held by std.net until the
  workers stop. A second `listen_workers` before the first is served
  panics, and a listener whose group was replaced panics when served,
  checked by the group's number.
- **`serve` with a listener and a port,** workers or address other than
  the defaults panics: those belong to `listen_workers`.

Tests: `a_listener_bound_first_is_served_by_every_worker` (port 0, the
port printed before serving, all three workers answering, SIGTERM) and
`binding_twice_or_naming_a_port_with_a_listener_is_refused`.
