# HTTP benchmark: fastc, Fiber v3 and axum

The same app three times, with the same endpoints and the same SQLite file:

| Endpoint | Answer |
|---|---|
| `/plaintext` | `Hello, World!` as text |
| `/json` | `{"message":"Hello, World!"}` |
| `/db?id=N` | `{"id":N,"randomNumber":M}`, one row of `world` (10,000 rows) |
| `/typed` | `/json`'s message, written from a record by each server's JSON library |
| `POST /orders` | a JSON order read and its total written as JSON |
| `/sleep` | `Hello, World!` after waiting 100 ms; the other requests are served meanwhile (fastc: ADR 0107 slice C2) |

- `fastc/app.fc` uses `std.http` and `std.sqlite`, one worker process per
  core (`serve_workers`, ADR 0048), each with its own connection. It uses hand-written JSON for `/json` and `/db`,
  and `std.json` for `/typed` and `/orders`.
- `fiber/main.go` uses Fiber v3, `database/sql` with `mattn/go-sqlite3`
  (SQLite compiled in), one connection per core, and Go's JSON encoder.
- `axum/src/main.rs` uses axum on tokio, `rusqlite` with the system
  SQLite, one connection per worker thread, and serde.

Run from the repository root:

```bash
bash bench/http/run.sh
```

It builds all three, creates `bench.db` with `make_db.py`, checks every
server gives the same answers, then runs `oha` for 10 seconds per server
and endpoint (an argument changes the seconds), in two layouts for a
machine whose hyperthread pairs are 0-1, 2-3 and 4-5: one server thread
(CPU 0) with `oha` on its own core (4-5), and one whole server core (0-1)
with `oha` on the other two (2-5). With four server threads `oha` had one
core left and was the limit for all three servers, so that layout says
nothing about them. It writes `results.md` by default.

`oha` gets one worker thread per CPU it is pinned to (`--worker-threads`).
By default it starts one per physical core of the machine, whatever its
affinity. On two CPUs of a four-core machine, its four workers then
queued for them, and each wait of a 4 ms timeslice showed up as every
server's p99 (about 4.5 ms) and p99.9 (about 8.4 ms).

Needs Go, cargo, `oha` and `taskset`. The Go and Rust apps download their
packages on the first build; the compiler itself stays without
dependencies. Numbers from WSL2 compare the three servers with each other,
not with other machines.

## Paired Fastc revisions

For the direct-only production compiler comparison, see the
[HTTP qualification procedure](../../docs/nightly-qualification.md#direct-http-comparison).
It reuses the pinned five-route app and checks the same SQLite row on
each request. The mixed app and historical VM measurements above cannot
qualify a different revision.

## Phase 6's exit measurements

```bash
bash bench/http/exit.sh
```

[ADR 0068](../../docs/adr/0068-phase-6-exit.md) decides what it measures.
It writes `exit-results.md`, the only place these numbers live, and exits
non-zero when a check with a bound fails:

- **Size:** `fastc/plain.fc` (`/plaintext` and `/json`, no SQLite), built
  as is and with `CC` running `musl-gcc -static`. The static stripped
  binary must be under 300 KB, and a `FROM scratch` image of it (podman,
  or docker) under 2 MB and answering both routes.
- **Memory:** RSS and PSS summed over the supervisor and its workers when
  idle; the static build with one worker per core must be under 5 MB.
  Peak RSS under load is reported.
- **Throughput:** fastc, Go `net/http` (`nethttp/`, standard library
  only) and nginx (`nginx/nginx.conf.in`, answering from its config) in
  `run.sh`'s two layouts, with each server's CPU and requests per
  CPU-second. No target.
- **Robustness:** 200,000 mutated requests through the parser under the
  sanitizers (`ROUNDS=200000` for `tests/golden/std_http_fuzz.fc`), and
  4,000 slowloris connections (`slowloris.py`) while a normal client must
  be answered within 1 s.

Needs musl-gcc, podman or docker, Go, `oha`, `taskset` and nginx. nginx
is found on `PATH`, in `NGINX`, or unpacked without root and without
starting a service:

```bash
mkdir -p target/tools/nginx-deb && cd target/tools/nginx-deb && apt-get download nginx nginx-common
```

```bash
cd target/tools && for d in nginx-deb/*.deb; do dpkg -x "$d" nginx; done
```
