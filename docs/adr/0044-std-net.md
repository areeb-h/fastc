# ADR 0044 — `std.net`: TCP sockets and readiness polling

- **Status:** Accepted 2026-12-11. Implemented 2026-12-12 on Linux,
  experimental: see Implementation status.
- **Date:** 2026-12-11

## Context

Phase 6 builds `std.http` in fastc on top of `std.net` (ADR 0004): an
HTTP/1.1 parser and a server with one readiness loop per core. ADR 0042
sets the C boundary and ADR 0043 the rules for std modules. Phase 4's exit
check needs `std.net` goldens that run under ASan and the leak tracker.

The concurrency contract plans a scheduler whose gate 4 is "native
readiness I/O". None of its suspension machinery exists yet. `std.net`
must work without it now, and must not become a second I/O model once
the scheduler arrives.

fastc targets Linux and macOS: `epoll` on one, `kqueue` on the other.
fastc source has no conditional compilation.

## Decision

### Exports

```
export type Listener          # a listening socket, closed when dropped
export type Conn              # a connected socket, closed when dropped
export type Poller            # an epoll or kqueue instance, closed when dropped

export type NetError =
    AddressInUse | AddressUnavailable | Refused | Reset | BrokenPipe
    | TimedOut | Denied | TooManyFiles | BadAddress(text: str)
    | Other(code: int)

export type Event(token: int, readable: bool, writable: bool, hangup: bool)

export fn listen(address: str, port: int) -> Listener fails NetError
export fn port(l: Listener) -> int
export fn accept(l: Listener) -> Conn? fails NetError
export fn connect(address: str, port: int) -> Conn fails NetError
export fn read(c: Conn, max: int) -> [byte]? fails NetError
export fn write(c: Conn, data: [byte]) -> int fails NetError

export fn poller() -> Poller fails NetError
export fn watch_listener(p: Poller, l: Listener, token: int) fails NetError
export fn watch(p: Poller, c: Conn, token: int, write: bool, read: bool = true) fails NetError
export fn wait(p: Poller, timeout_ms: int) -> [Event] fails NetError
```

(Amended 2026-12-16: `watch` takes `read: bool = true`; `read: false`
stops reporting a socket its owner isn't reading, which level-triggered
polling would otherwise report on every wait, and drops the peer's
half-close with it; a full hangup or an error is still reported. Existing
calls are unchanged. `accept` keeps one descriptor in reserve: when none is
left it accepts and closes the waiting connection, then fails with the
error, so the listener doesn't stay readable with nothing able to accept.)

### Behavior

- **Sockets are non-blocking from the start.**
  - `accept` gives none when no connection is waiting.
  - `read` gives none when nothing is available yet, and an empty array
    when the peer has closed. Otherwise it returns up to `max` bytes.
  - `write` returns how many bytes went out, which may be fewer than
    asked, and 0 when the socket's buffer is full. The caller keeps the
    rest.

  This is the shape a readiness loop needs, and the one the scheduler's
  I/O will be built on. Blocking helpers would need a second contract
  later.
- **`connect` blocks until it connects or fails,** then switches the
  socket to non-blocking. Clients are for tests and tools in v1, and the
  server never connects.
- **Addresses are numeric:** `"127.0.0.1"`, `"0.0.0.0"`, `"::1"`, `"::"`.
  Anything else fails with `BadAddress`. Resolving names blocks and
  belongs in `std.dns` (standard library roadmap SL8). `port` must be in
  `0..=65535`; port 0 asks the system for one, and `port(l)` says which
  it chose.
- **`listen`** sets `SO_REUSEADDR`, not `SO_REUSEPORT` (amended
  2026-12-14, below), and uses a backlog of 1024.
- **Polling is level-triggered.** `watch` registers a connection for
  reading, and also for writing when `write` is true; calling it again
  changes the registration. `wait` returns at most 1024 events per call,
  and a timeout of `-1` waits indefinitely. Dropping a `Conn` closes it,
  and the system removes it from every poller.
- **Writing to a closed connection fails with `BrokenPipe`** and never
  kills the process. The shim uses `MSG_NOSIGNAL` on Linux and
  `SO_NOSIGPIPE` on macOS. `EINTR` is retried inside the shim and never
  reaches fastc. On the engineering branch a positive wait keeps its
  original monotonic time budget across interruptions and the Linux
  fallback from `epoll_pwait2` to `epoll_wait`. Only the latter call
  rounds its remaining time up to milliseconds. A zero timeout still
  polls immediately. Neither a poll nor an indefinite wait reads the clock.
- **Errors map by `errno`:** `EADDRINUSE` gives `AddressInUse`,
  `ECONNREFUSED` gives `Refused`, `ECONNRESET` gives `Reset`, `EPIPE`
  gives `BrokenPipe`, `ETIMEDOUT` gives `TimedOut`, `EACCES` gives
  `Denied`, and `EMFILE`/`ENFILE` give `TooManyFiles`. Anything else is
  `Other(code)`.

### Implementation shape

`std/net.c` is a std shim (ADR 0042, section 8). It wraps `epoll` and
`kqueue` behind one small C API, plus the address parsing and per-platform
socket flags. `std/net.fc` declares that API in one `extern` block and
holds the typed wrappers. Handles are `type Socket = c_int drop close`
and `type PollFd = c_int drop close`, private to the module.

## Rejected alternatives

- **Blocking sockets with timeouts.** These are simpler for clients, but
  they can't serve many connections on one thread, and phase 6 needs that
  before any scheduler exists.
- **Edge-triggered polling.** It's faster in some benchmarks, but a
  missed drain stalls a connection forever. Level-triggered can't lose a
  wakeup, and phase 6 measures before changing anything.
- **Exposing `epoll` itself.** That leaves macOS out, and freezes a Linux
  API as a std name.
- **Name resolution inside `connect` and `listen`.** `getaddrinfo` blocks
  for seconds on a bad network, and would quietly stall a readiness loop.
- **An explicit `close`.** A closed-but-alive handle would make every
  later call fail at run time. Dropping the last reference closes it, as
  ADR 0042 says.

## Consequences

- When the scheduler reaches readiness I/O (concurrency gate 4), it builds
  on this `Poller` rather than adding another. The suspension model's
  ADR has to say how `read` returning none becomes a suspension point.
- `read` allocates a new array each call. Phase 6 measures it before any
  buffer reuse API is added.
- Goldens need loopback sockets: a test listens on `127.0.0.1` port 0
  and connects to itself. That works without network access.
- Like every std module, it was labeled experimental until the first
  release (ADR 0043). ADR 0070 amended that: a module is promoted on its
  evidence.

## Implementation status

As of 2026-12-12, `std/net.fc` and `std/net.c` implement every export
and behavior above. Details settled in implementation:

- **Tested on Linux only.** The kqueue and `SO_NOSIGPIPE` branches of
  the shim are written but have not been compiled or run on macOS.
- `Listener`, `Conn` and `Poller` are records around private handles
  (`Socket`, `PollFd`), as in `std.sqlite`: fastc has no opaque exported
  types.
- `accept` used `accept` and three `fcntl` calls, not Linux's `accept4`,
  which glibc and musl declare only for `_GNU_SOURCE`. Since the next
  release (ADR 0048's implementation status), the shim declares
  `accept4` itself on Linux and makes each connection non-blocking and
  close-on-exec in that one call; elsewhere it still takes the `fcntl`
  calls. `watch` asks epoll to add a socket before asking to change it,
  since the first watch of a connection is the common call. Each new
  connection takes four system calls fewer.
- `wait`'s events are kept in a per-thread array in the shim and read
  back one at a time, since only scalars and byte buffers cross the
  boundary. On macOS, a socket's read and write events are merged into
  one `Event`.
- A port outside `0..=65535` fails with `BadAddress`, its text naming
  the address and port. `read` with `max` below 1 and `wait` with a
  timeout below -1 panic: both are bugs in the caller.
- After a peer closes, a write may fail with `BrokenPipe` or `Reset`,
  depending on when the peer's reset arrives.

- **`read` of up to 64 KiB reads into one buffer the shim reuses** and
  allocates only what arrived. It used to allocate and zero `max` bytes
  each call, which a profile of `std.http` showed as its largest cost.
- Added 2026-12-12 for ADR 0048: `NetError` has a `WorkersFailing` case,
  which `std.http.serve_workers` fails with when its workers keep exiting
  at start.
- `listen` no longer sets `SO_REUSEPORT` (fixed 2026-12-14, for 0.2.3).
  It did, for `serve_workers`, and so a second server run by the same
  user, such as an old copy still running, could bind the same port and
  silently take a share of its connections instead of failing with
  `AddressInUse`. Now a second `listen` on a port in use fails.
  `serve_workers` binds its own sockets (ADR 0048, implementation status).
  `watch_listener` registers the listener exclusively on Linux
  (`EPOLLEXCLUSIVE`), so a connection on a listener several processes
  share wakes one of them.

Tests: `tests/golden/std_net.fc` (a readiness loop over loopback, debug
with the sanitizers and release), `crates/cli/tests/std_net.rs` (1000
rounds of three sockets under a 256-descriptor limit, and the same limit
failing with `TooManyFiles` when sockets are held), and
`examples/applications/echo.fc`.

## Exit checks (ADR 0070, 2026-12-15)

This ADR had no exit checks. Written from its behaviour section, all are
met at `3313d0d`:

- **The readiness loop over loopback, in debug with the sanitizers and
  in release** (`tests/golden/std_net.fc`):
  - `accept` gives none when nobody waits;
  - `read` gives none before data and an empty array after the peer
    closes;
  - `write` to a gone peer fails, never killing the process;
  - level-triggered `wait`, and writability on request;
  - `Refused`, and `BadAddress` for a name and for a port out of range;
  - `AddressInUse` for a second listener on a port in use.
- **Interrupted waits** on Linux (`scripts/test-scheduler-components.sh`):
  [scripted retries](../../runtime/tests/net_wait.c) check remaining time,
  fallback, clock errors and readiness. [Live epoll](../../runtime/tests/net_wait_live.c)
  checks timer expiry during repeated signals, delivery of a socket event,
  and 129 ready sockets split across HTTP-sized turns. The internal batch
  limit lasts for one wait, including retries. The public API is unchanged.
- **Resources** (`crates/cli/tests/std_net.rs`):
  - a thousand connections closed when dropped;
  - `TooManyFiles` past the descriptor limit;
  - a static musl build.
- **The caller's bugs panic** (`tests/golden/panic_net_read.fc`,
  `panic_net_wait.fc`): `read` with `max` below 1, and `wait` with a
  timeout below -1.
- **Not covered:** the kqueue and `SO_NOSIGPIPE` branches, written for
  macOS and never compiled. The module is qualified on Linux only; a
  second target (ADR 0070 section 6) decides its Stable level.

