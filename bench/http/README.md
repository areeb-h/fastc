# HTTP benchmark: fastc, Fiber v3 and axum

The same app three times, with the same endpoints and the same SQLite file:

| Endpoint | Answer |
|---|---|
| `/plaintext` | `Hello, World!` as text |
| `/json` | `{"message":"Hello, World!"}` |
| `/db?id=N` | `{"id":N,"randomNumber":M}`, one row of `world` (10,000 rows) |

- `fastc/app.fc` uses `std.http` and `std.sqlite`, one worker process per
  core (`serve_workers`, ADR 0048), each with its own connection. Its JSON
  is formatted by hand until `std.json` exists.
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
nothing about them. It writes `results.md`, the only place numbers live.

`oha` gets one worker thread per CPU it is pinned to (`--worker-threads`).
By default it starts one per physical core of the machine, whatever its
affinity. On two CPUs of a four-core machine, its four workers then
queued for them, and each wait of a 4 ms timeslice showed up as every
server's p99 (about 4.5 ms) and p99.9 (about 8.4 ms).

Needs Go, cargo, `oha` and `taskset`. The Go and Rust apps download their
packages on the first build; the compiler itself stays without
dependencies. Numbers from WSL2 compare the three servers with each other,
not with other machines.
