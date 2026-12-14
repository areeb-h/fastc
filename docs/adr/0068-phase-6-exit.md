# ADR 0068: Phase 6's exit measurements

- **Status:** Accepted 2026-12-14 as proposed, with installing nginx
  authorized (decision 6). Implemented 2026-12-14; phase 6's exit met.
- **Date:** 2026-12-14
- **Builds on:** the roadmap's phase 6 exit checks, ADR 0004 (the
  never-crash oracle), ADR 0046 (`std.http`), ADR 0048 (`serve_workers`),
  ADR 0059 (RI0's measurement rules) and `bench/http/` (the comparison
  with Fiber v3 and axum).

## Context

The roadmap ends phase 6, the web service, with four checks, "all
measured by one script, with the single source of numbers in `bench/`":

- **Size:** the binary without SQLite is under 300 KB, and the
  `FROM scratch` image is under 2 MB.
- **Memory:** idle RSS is under 5 MB, and RSS under load is reported.
- **Throughput:** `wrk` on a plaintext and a JSON route against Go
  `net/http` and a C server, with %CPU for each and the same core count.
  No target is set before the first measurement.
- **Robustness:** the HTTP parser is fuzzed with a never-crash oracle,
  and a slowloris client can't stop other connections.

ADR 0067's ownership slices were done first. With O6 implemented, these
checks are next.

### What exists

- **`bench/http/run.sh`** compares fastc with Fiber v3 and axum using
  `oha`, in two CPU layouts, and writes `results.md`. It doesn't
  measure size, memory or %CPU, or compare with Go `net/http` or a C
  server.
- **`tests/golden/std_http_fuzz.fc`** feeds 3,000 mutated requests to
  the parser under the sanitizers. 200,000 were run once by hand.
- **`crates/cli/tests/std_http.rs`** checks that one stalled client is
  closed after 10 seconds while another is served. One client is not a
  slowloris attack.

### What measuring on 2026-12-14 found

All informal, on WSL2 with 6 cores, at `2d2bbc3`. The app is
`/plaintext` and `/json` from the benchmark, without `/db` and SQLite.

- **Size.**

  | Build | Bytes | Stripped |
  |---|---:|---:|
  | `fastc build`, GCC, glibc, dynamic | 106,984 | 94,552 |
  | `CC` set to `musl-gcc -static` | 157,632 | 134,880 |

  A `FROM scratch` image holding the static stripped binary is 138,529
  bytes (podman). fastc has no option for a static build; a `CC`
  wrapper works.
- **The image doesn't serve.** Each worker exits at once with status 0,
  and after three restarts the supervisor stops with `WorkersFailing`.
  The cause is in `std/http.c`: a new worker sets its parent-death
  signal, then runs `if (getppid() == 1) _exit(0)`, in case the parent
  died before the signal was set. In a container the supervisor *is*
  PID 1. The same binary serves from an empty chroot, and the bug
  reproduces outside containers with `unshare -rpf --mount-proc`.
- **Idle memory.** After 1 second idle, summed over the supervisor and
  its workers:

  | Build | Workers | Sum of RSS | Sum of PSS |
  |---|---|---:|---:|
  | glibc, dynamic | 1 | 3.3 MB | |
  | glibc, dynamic | 6 (one per core) | 7.9 MB | 0.7 MB |
  | musl, static | 1 | 0.4 MB | |
  | musl, static | 6 (one per core) | 1.3 MB | 0.4 MB |

  RSS counts shared library pages again in every process, which is why
  the glibc build's sum exceeds 5 MB while its proportional share (PSS)
  is under 1 MB.
- **Throughput, preliminary.** One server thread on CPU 0, `oha` on
  CPUs 4–5, 128 connections, 5 s after a 2 s warm-up:

  | Server | Route | Requests/s | Server CPU | Peak RSS |
  |---|---|---:|---:|---:|
  | fastc | /plaintext | 110,507 | 100% | 1.8 MB |
  | fastc | /json | 110,824 | 99% | 1.8 MB |
  | Go `net/http` (stdlib, go1.26.8) | /plaintext | 40,016 | 102% | 13.9 MB |
  | Go `net/http` | /json | 38,101 | 102% | 14.0 MB |

  `wrk` and every C HTTP server (nginx, lighttpd, h2o) are not installed,
  and fetching them needs the owner's authorization.
- **Slowloris, preliminary.** Many connections each send a partial
  request head, then one more byte every 0.5 s. Meanwhile a normal
  client asks `/plaintext` every 0.5 s, for 15 s, with one worker:

  | Slow connections | Normal requests answered | Slowest | Worker RSS | Slow connections closed by the server |
  |---:|---:|---:|---:|---:|
  | 512 | 29 of 29 | 0.3 ms | | 0 |
  | 4,000 | 29 of 29 | 0.3 ms | 3.8 MB | 3,052 |

  A trickled byte counts as progress, so the 10-second stall timeout
  never fires for a connection that keeps trickling. There is no
  deadline for a whole request head. Other connections are still served,
  which is what the exit check asks. Why 3,052 of 4,000 were closed is
  not yet explained. The likely cause is the listen backlog of 1,024
  (`std/net.c`) overflowing while 4,000 connections open at once.

## Decision

1. **One script.** `bench/http/exit.sh` takes every measurement below
   and writes `bench/http/exit-results.md`, the only place these numbers
   live. The file's header gives the machine, kernel, compilers, tool
   versions and revision, as `results.md` does. The script exits
   non-zero when a check with a bound fails. Throughput has no bound.
   The script isn't part of the gate: it needs podman, Go and `oha`, and
   takes minutes. `run.sh` and its Fiber and axum comparison are
   unchanged.
2. **The apps.**
   - `bench/http/fastc/plain.fc`: `/plaintext` and `/json`, as in
     `app.fc`, without SQLite. It is used for size, memory, throughput
     and robustness.
   - `bench/http/nethttp/main.go`: the same two routes with Go's
     standard library only, so it builds offline.
   - `app.fc`, with SQLite, has its size reported with no bound.
3. **Size.** The script builds `plain.fc` twice:
   - with `fastc build`, as is;
   - with `CC` set to a wrapper running `musl-gcc -static`.

   It reports both, unstripped and stripped. **The bound applies to the
   static stripped binary,** the one the image ships: under 300 KB
   (307,200 bytes). A `FROM scratch` image (podman, or docker if podman
   is missing) holding that binary must be under 2 MB (2,097,152
   bytes), as `podman image inspect` reports it. **It must also answer
   both routes when run,** or the size check fails. fastc gains no
   static-build option: the check is about what fastc's C can become,
   and the wrapper is the documented way.
4. **The PID 1 fix, in the same batch as the script.**
   - A worker compares `getppid()` with the supervisor's pid, recorded
     before `fork`, instead of with 1.
   - A test in `crates/cli/tests/std_http_workers.rs` starts a server
     under `unshare -rpf --mount-proc`, so its supervisor is PID 1, and
     requires an answer. Where user namespaces are unavailable, the test
     fails with a message saying so, rather than passing.
5. **Memory.**
   - *Idle:* RSS and PSS summed over the supervisor and all its
     workers, 1 second after the first answer, with one worker and with
     one per core.
   - **Bound:** the static build's summed RSS with one worker per core
     is under 5 MB. Summed RSS is the stricter measure. The glibc build
     is reported beside it with no bound, because its summed RSS counts
     shared library pages once per process (7.9 MB today, 0.7 MB PSS).
   - *Under load:* the peak RSS (`VmHWM`) of each server process during
     each throughput and slowloris run is reported.
6. **Throughput.**
   - **Load generator:** `oha`, with 128 keep-alive connections, a 2 s
     warm-up, then 10 s measured. It replaces `wrk` because `oha` is
     what `run.sh` already uses and what is installed; both are
     closed-loop keep-alive generators.
   - **Layouts:** `run.sh`'s two: one server thread (CPU 0, `oha` on
     4–5), and one whole core (CPUs 0–1, two workers, `oha` on 2–5).
   - **Servers:** fastc (`serve_workers`, one worker per server CPU),
     Go `net/http` (`GOMAXPROCS` equal to the server CPUs), and a C
     server.
   - **Per server, layout and route:** requests per second, p50 and
     p99, failures, the server's %CPU (from `/proc/<pid>/stat` ticks of
     all its processes over the measured window), and requests per
     CPU-second.
   - **The C server is nginx** from the distribution, with `return 200`
     bodies and `worker_processes` equal to the server CPUs. It is the
     common C reference and needs no code written for the benchmark.
     Installing it needs the owner's authorization, asked for when this
     ADR is accepted. Without it, the C rows say "not measured" and the
     phase's exit stays open on that point. A C server written for the
     benchmark is rejected: it would measure only what its author chose
     to leave out.
7. **Robustness.**
   - **Fuzzing:** `std_http_fuzz.fc` takes its number of rounds from
     the `ROUNDS` environment variable, default 3,000, so the gate runs
     it as now. The script runs it with 200,000 under the sanitizers
     (`fastc run --debug`), and any oracle failure, panic or sanitizer
     report fails the check.
   - **Slowloris:** `bench/http/slowloris.py` opens 4,000 connections,
     each sending a partial request head, then one more byte every
     0.5 s, for 30 s. A normal client asks `/plaintext` every 0.5 s.
     **Bound:** every normal request is answered with 200, none slower
     than 1 s. The script also reports how many slow connections the
     server closed and the worker's peak RSS.
   - **Before acceptance as implemented,** the 3,052 closures above are
     explained: the backlog, confirmed by watching `ListenOverflows` in
     `/proc/net/netstat`, or something else, named.
8. **Exit.** Phase 6's exit is met when `exit.sh` passes on the
   benchmark machine, `exit-results.md` is committed, and the C server
   has been measured or the owner has decided to leave it out.

## As implemented

Implemented 2026-12-14, on top of `d6bcf3d`. Decisions 1 to 7 are as
accepted. `bench/http/exit-results.md` holds the numbers.

- **The PID 1 fix.** In `std/http.c`, the supervisor's pid is recorded
  before `fork`. A worker whose parent isn't that pid exits.
  `workers_serve_when_the_parent_is_pid_1` in
  `crates/cli/tests/std_http_workers.rs` runs the server under
  `unshare -rpf --mount-proc`. With the old line put back, it fails with
  the container's symptom ("worker 2 exited with status 0"); with the
  fix it passes. `unshare` doesn't pass signals on, so the test sends
  SIGTERM to the server itself.
- **nginx.** It isn't installed system-wide: sudo needs a password. It
  was fetched with `apt-get download nginx nginx-common` (1.24.0,
  Ubuntu) and unpacked with `dpkg -x` into `target/tools/nginx`. No
  service runs. `exit.sh` finds it on `PATH`, in `NGINX`, or there.
  `bench/http/nginx/nginx.conf.in` answers both routes with `return 200`,
  without access logs, with `keepalive_requests 1000000`, and with every
  path in a temporary directory.
- **The slowloris client** reports two counts:
  - connections the server had closed when the trickling stopped;
  - connections closed 12 s later, past the 10 s stall timeout.

  Both runs: 0, then 4,000 of 4,000.
- **The 3,052 closures are explained**, and they came from the
  measurement.
  - The old client checked each connection in turn, blocking for up to
    10 ms on each, and sent nothing meanwhile.
  - After about 946 connections (9.5 s), the rest had been silent for
    the stall timeout and the server closed them. 946 + 3,054 = 4,000.
  - `ListenOverflows` stayed at 0, so the listen backlog wasn't the
    cause.
  - Trickling a header name without a colon instead of a header value
    changes nothing.
- **Results of the two runs** (WSL2, 6 cores, 10 s per measurement). Every
  bounded check passed both times:

  | Check | Bound | Run 1 | Run 2 |
  |---|---|---:|---:|
  | Static stripped binary | under 307,200 bytes | 134,880 | 134,880 |
  | `FROM scratch` image, answering both routes | under 2,097,152 bytes | 138,374 | 138,374 |
  | Idle RSS, static, one worker per core | under 5,120 kB | 1,296 | 1,292 |
  | Fuzzed requests without a problem | all of 200,000 | 200,000 | 200,000 |
  | Normal requests during slowloris | all answered, under 1 s | 57 of 57, 0.4 ms | 57 of 57, 0.4 ms |

  Throughput, mean requests/s of both runs:

  | Server CPUs | Route | fastc | nginx | Go `net/http` |
  |---|---|---:|---:|---:|
  | 1 thread | /plaintext | 112,254 | 93,706 | 40,126 |
  | 1 thread | /json | 107,785 | 92,236 | 37,454 |
  | 1 core, 2 threads | /plaintext | 249,392 | 238,177 | 101,217 |
  | 1 core, 2 threads | /json | 237,988 | 236,562 | 97,569 |

  - Each server used nearly all of its CPUs: 96–100% in the
    one-thread layout and 180–194% in the one-core layout.
  - The two runs differ by up to 6.2% (fastc, `/json`, one core). Within
    one run, the two measurements differ by up to 6.7%. On one core,
    fastc and nginx are therefore within the noise of each other.
  - Peak RSS per process under load: fastc 1.8 MB, nginx 7.0 MB, Go
    14–15 MB.
  - These are informal WSL2 numbers, and the benchmark machine is the
    same one.
- **The exit.** By decision 8, phase 6's exit is met: `exit.sh` passes,
  `exit-results.md` is committed, and the C server (nginx) is measured.
  Trickling connections are still held for as long as they trickle
  (above, "Not in this ADR").

## Not in this ADR

- **A deadline for a whole request head.** Trickling connections are
  held for as long as they trickle, and each one costs a socket and its
  buffers. The exit check doesn't ask for this, and std.http's limits
  are decided in their own revision of ADR 0046.
- A static-build option for `fastc build`.
- `wrk` itself, TLS, HTTP/2, and machines other than the benchmark
  machine.
- Phase 7, mobile.

## Exit checks of this ADR

- The PID 1 test fails before the fix and passes after it.
- `ROUNDS` leaves the golden's output unchanged at 3,000.
- `exit.sh` is run twice, and its bounded checks agree. Throughput is
  reported with the spread of the two runs.
- The documentation audit: the roadmap's phase 6 row and section,
  `bench/http/README.md`, ADR 0046's tests section and the resource
  exhaustion contract, if trickling connections are mentioned there.
