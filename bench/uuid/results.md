# std.uuid benchmark results

Generated 2026-12-15 16:41 UTC by `python3 bench/uuid/run.py --runs 30 --workers 4`.
Machine: Intel(R) Xeon(R) Processor @ 2.10GHz, 4 CPUs, Linux 6.18.44-fc-v1782.

Nanoseconds per operation: the median of the runs' (t(2N) − t(N)) / N, with the
interquartile range. Lower is better. A dash is a mode the library doesn't have.

| Operation | Fastc std.uuid | Rust uuid | Go google/uuid | C libuuid |
|---|---|---|---|---|
| v4 | 66.2 (64.7–71.4) | 297.0 (282.4–316.2) | 166.4 (140.3–184.3) | 2442.7 (2075.2–2965.9) |
| v7 | 72.2 (71.2–75.3) | 403.9 (363.3–464.2) | 244.7 (229.5–280.3) | – |
| v1 | 49.3 (46.6–51.7) | 73.3 (66.7–79.1) | 123.5 (107.8–134.4) | 3616.2 (2875.9–4418.9) |
| v6 | 48.8 (47.2–52.3) | 72.2 (64.1–79.7) | 125.7 (115.3–140.8) | – |
| v5 (36-byte name) | 411.5 (387.4–456.6) | 179.2 (142.6–216.9) | 432.1 (356.3–511.9) | 329.3 (260.8–472.0) |
| format to a new string | 73.5 (56.0–85.9) | 41.8 (32.5–63.8) | 75.0 (66.1–84.8) | – |
| format into a buffer | – | 11.4 (9.8–15.5) | – | 33.8 (23.0–42.3) |
| parse canonical text | 187.2 (174.2–202.1) | 29.6 (26.8–32.5) | 52.2 (39.9–60.7) | 398.8 (367.6–436.0) |

v7 with 4 processes at once, each making 2,000,000 (median UUIDs per second, all processes together):

| | Fastc | Rust | Go |
|---|---|---|---|
| one process | 13.8 M/s | 2.5 M/s | 4.1 M/s |
| 4 processes | 30.9 M/s | 7.2 M/s | 7.5 M/s |

Versions:

- fastc: fastc 0.2.5 (C by cc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0, -O3)
- rust: uuid 1.26.1, rustc 1.97.0 (2d8144b78 2026-07-07) (opt-level 3, LTO, one codegen unit)
- go: google/uuid v1.6.0, go version go1.24.7 linux/amd64
- libuuid: libuuid 2.39.3-9ubuntu6.6, cc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0 -O2
## After the SHA-1 schedule fix (a second run, Fastc's rows only)

The table above was measured before the last change to std/uuid.c, which
computes SHA-1's message schedule inside the unrolled rounds instead of
all 80 words first (GCC ran the old form at half speed). A second full run
was stopped for time after Fastc's rows and Rust's v4; its Fastc rows, 30
pairs each, with the machine's load average at 5 to 8 from other work:

| Operation | Fastc std.uuid |
|---|---|
| v4 | 70.1 |
| v7 | 82.0 |
| v1 | 53.2 |
| v6 | 52.9 |
| v5 (36-byte name) | 210.7 |
| format to a new string | 45.9 |
| parse canonical text | 194.7 |

Rust's v4 in that run: 298.9. Interquartile ranges weren't kept for the
stopped run.

## Before this slice's changes (std.uuid at d8c2e8c)

`python3 bench/uuid/run.py --runs 30 --only fastc --fastc <d8c2e8c's fastc>`,
run right after the table above:

| Operation | Fastc std.uuid at d8c2e8c |
|---|---|
| v4 | 70.2 |
| v7 | 81.9 |
| v1 | 52.0 |
| v6 | 56.5 |
| v5 (36-byte name) | 750.8 |
| format to a new string | 92.0 |
| parse canonical text | 237.8 |
