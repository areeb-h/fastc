# std.json benchmark: fastc, serde_json and encoding/json

The same work three times, on the same data:

- `orders.fc` uses std.json's compiler-written `encode` and `decode`.
- `rust/` uses serde with serde_json (release, LTO, one codegen unit).
- `go/` uses Go's encoding/json, with HTML escaping turned off so all
  three write the same bytes.

Each program builds N orders (default 20,000) from the k5 xorshift
stream. An order has ints, a bool, strings (some with a quote, a newline
and non-ASCII text), an optional string, a list of strings, a list of
1-4 item records and a float. `BENCH_MODE` picks what to do:

| Mode | Work |
|---|---|
| `gen` | build the orders only |
| `encode` | encode them `BENCH_REPEAT` times (default 10) |
| `decode` | encode once, then decode that text `BENCH_REPEAT` times into typed values |
| `dump` | print one encoding |

Run from the repository root:

```bash
python3 bench/json/run.py            # --runs 5 --n 20000 --repeat 10
```

It builds all three and refuses to time anything unless their `dump`
outputs are byte-identical and each mode prints the same answer. Then it
writes `results.md`, the only place numbers live.

Times per operation are medians of whole-process wall time with the
`gen` run subtracted, and for decoding also one encoding. Peak RSS is
measured by `bench/resources.py`'s fork-and-`wait4` helper. Needs cargo
(serde downloads on first build) and Go. Numbers from a shared cloud
machine move by 10-30% between runs: compare the three programs within
one run, not with other machines.

`long_text.fc` is a fastc-only check of string scanning: 2,000 documents
with 2.4 KB bodies, encoded and decoded 20 times. Build it once normally
and once with `CC` set to a wrapper adding `-DFC_JSON_SCALAR`, which
leaves the runtime's vector loops out, and time both (ADR 0078).

`select.fc` is a fastc-only check of selective decoding (ADR 0079). It
makes the same text as `orders.fc` (compare their `BENCH_MODE=dump`
output), decodes it as `[Order]` 10 times and reads only `items[].qty`.
Compare it with `orders.fc` in `BENCH_MODE=decode`: both print the same
sum, and each run includes generating and encoding the orders once
(`BENCH_REPEAT=0` times that part alone).
