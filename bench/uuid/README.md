# UUID benchmark: std.uuid against Rust, Go and C

What making, formatting and parsing a UUID costs in std.uuid (ADR 0100),
against Rust's `uuid` crate 1.26.1, Go's `github.com/google/uuid` v1.6.0 and
util-linux's libuuid. The four programs do the same work:

| Mode | Work, N times |
|---|---|
| `v4`, `v7`, `v1`, `v6` | make a UUID of that version, counting how many sort after the one before |
| `v5` | a name-based UUID in the DNS namespace, from 1024 names made first (`name-0.example.com` …) |
| `format` | the canonical text of one of 1024 UUIDs made first, as a new string, adding one of its bytes to a sum |
| `format_buf` | Rust only: the same into a buffer on the stack (`hyphenated().encode_lower`), as libuuid's `uuid_unparse_lower` does |
| `parse` | read one of 1024 canonical texts made first, counting as `v4` does |

Each prints its count or sum, so no work is left out; `v5` is the same in
all four, and the runner refuses to measure if they disagree. libuuid has no
v6 or v7. v1 and v6 use a random node with the multicast bit set in Fastc
and Rust (the Rust program draws one); Go's `NewUUID` uses the machine's
interface address, libuuid's `uuid_generate_time` its own.

Run from the repository root (needs cargo, go, cc and libuuid's headers,
`uuid-dev` on Debian and Ubuntu):

```bash
python3 bench/uuid/run.py            # --runs 30 --workers 4
```

Each mode runs `--runs` pairs, N and 2N operations one after the other;
a pair gives (t(2N) − t(N)) / N, so start-up and the inputs made before
the loop cancel out. The table is the median of those, with the
interquartile range. Then each of Fastc, Rust and Go makes 2,000,000 v7 in
4 processes at once. Results go to `results.md`; the analysis is in
`docs/performance/2026-12-15-uuid.md`. `--fastc PATH` measures another
compiler's std.uuid and `--only NAME` one program, for before-and-after
comparisons.
