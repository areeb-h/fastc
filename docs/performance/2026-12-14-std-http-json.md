# std.http and std.json, measured (2026-12-14)

The numbers live in the generated files:
- [bench/json/results.md](../../bench/json/results.md)
- [bench/http/results-cloud-4cpu.md](../../bench/http/results-cloud-4cpu.md)

This note says what was measured, what changed, and what the numbers do
and don't show. The machine is a shared 4-CPU cloud VM. Run-to-run spread
is 10-30%, so compare programs within one run.

## std.json, alone

`bench/json` (new) encodes and decodes 20,000 orders, 5.3 MB of JSON, in
fastc, Rust with serde_json, and Go with encoding/json. The three
encodings are checked byte-identical before anything is timed.

Two runs on the same machine: the first was measured before the changes
below with 3 runs per mode, the second after them with 5.

| | encode ms | decode ms | peak RSS, decode (MiB) |
|---|---:|---:|---:|
| fastc, before | 77.2 | 225.9 | 90.3 |
| fastc, after | 47.4 | 159.5 | 83.5 |
| Go encoding/json | 19.5 | 72.7 | 43.3 |
| Rust serde_json | 4.8 | 14.5 | 28.2 |

std.json is still about 2.4× slower than Go to encode, 2.2× slower to
decode, and roughly 10× slower than serde_json. Profiles (callgrind) put
the cost in allocation:

- Decoding builds a tree of every value, then converts it. Building and
  freeing that tree is most of the time; the conversion is about 10%.
- Encoding builds a string for each object and array, and copies it into
  its parent. Formatting the one float per order through `snprintf`
  costs about 15%.

What changed, with the output unchanged (checked by the benchmark and by
`tests/golden/json_fast_paths.fc`):

- A record whose fields are always written is encoded as one
  interpolation into one buffer. Its keys are quoted at compile time
  (`crates/check/src/derive.rs`) instead of building a list of key/value
  pairs and quoting each key on every call.
- `quote` copies text without escapes once.
- The parser returns a string without escapes as one slice. Before, it
  built a byte buffer, a slice, an append and a UTF-8 copy.
- An integer of up to 18 digits is read in place, as a `Whole` node,
  without copying its text. `-0`, fractions, exponents and longer numbers
  take the general path, so floats keep their sign and rounding.
- Objects with fewer than 16 keys find duplicate keys by searching the
  keys read so far. Only larger objects keep a map.

Next, by expected effect: decoding straight from text into the target
type without the tree, which the compiler can write as it writes
`from_node` today, keeping the tree only for variants tagged by a
`"type"` key that may come last; encoding into one buffer for the whole
value; and shortest float formatting without `snprintf`. Each will be
measured on this benchmark first.

## std.http with std.json

`bench/http` gained two endpoints in all three servers:
- `/typed`: `/json`'s message written by std.json from a record.
- `POST /orders`: a 200-byte JSON order decoded into typed records, with
  its total written back as JSON.

The servers each run on one CPU, then on two, with `oha` on the other
two CPUs. 128 keep-alive connections, 10 s per run. Requests/s:

| Endpoint | fastc, 1 CPU | Fiber, 1 CPU | axum, 1 CPU | fastc, 2 CPUs | Fiber, 2 CPUs | axum, 2 CPUs |
|---|---:|---:|---:|---:|---:|---:|
| /plaintext | 133,394 | 134,830 | 136,066 | 272,665 | 188,404 | 257,713 |
| /json (hand-written) | 173,344 | 111,273 | 121,718 | 297,724 | 191,612 | 222,812 |
| /typed (std.json) | 138,492 | 126,265 | 132,862 | 297,080 | 202,178 | 235,548 |
| POST /orders (std.json both ways) | 94,549 | 60,579 | 120,956 | 206,064 | 143,103 | 191,366 |
| /db (SQLite) | 95,222 | 54,139 | 72,979 | 205,934 | 92,138 | 121,127 |

What this does and doesn't show:

- At these message sizes, request handling dominates and std.json's cost
  is small next to it. `/typed` is in the same range as `/plaintext` on
  one CPU.
- `POST /orders` is where std.json shows. On one CPU, fastc answers about
  1.6× Fiber's requests but about 22% fewer than axum: serde decodes the
  order much faster. On two CPUs, fastc is ahead of axum, but `oha` on
  two CPUs may itself be a limit there.
- On one CPU, `/plaintext` and `/json` should be about equal for fastc,
  and they differ by 30%. That gap is noise on this machine, which is
  why these numbers support no ranking finer than that.
- fastc's p99 latency on two CPUs (about 4.3 ms) is worse than axum's
  (about 1.5-1.9 ms), though its median is lower. That is worth a closer
  look at how std.http spreads connections between worker processes.
- The 2026-12-11 results on a 6-core WSL2 machine (`bench/http/results.md`)
  are kept. These come from a different machine and are not comparable
  with them.
