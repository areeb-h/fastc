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

## Later the same day: direct decoding and float formatting

Two changes, each measured on its own with `bench/json/run.py --runs 3`
(medians, same machine, so the spread above applies):

| | encode ms | decode ms | peak RSS, decode (MiB) | decode allocations |
|---|---:|---:|---:|---:|
| fastc, after the changes above (3 runs, with counters) | 44.1 | 178.4 | 83.5 | 969,662 |
| fastc, direct decoding (3531649) | 45.6 | 33.3 | 35.6 | 322,995 |
| fastc, plus float formatting | 25.7 | 28.2 | 35.8 | 322,995 |
| Go encoding/json (same run) | 20.4 | 69.8 | 42.7 | |
| Rust serde_json (same run) | 4.6 | 15.6 | 28.2 | |

- **Direct decoding** ([ADR 0077](../adr/0077-direct-json-decoding.md)):
  the compiler writes a reader per type that goes from text straight to
  the value, and hands anything it can't confirm to the tree path. It
  allocates a third as often, and moves a third as many bytes.
  `tests/fuzz/json_decode.py` compared 590,000 random and mutated
  documents against the previous compiler with no difference.
- **Float formatting:** `fmt_float` tried 1 to 17 digits with `snprintf`
  and `strtod` on each try. Up to 15 digits it now computes the digits
  with one multiplication and checks the result exactly, by Clinger's
  fast path. The reasoning that this gives the same digits as the loop
  is in the comment above `shortest_fast` in `runtime/src/fmt.c`. Other
  values still use the loop. The runtime's unit test compares both on
  1.2 million values: random bits, decimals of 1 to 17 digits, powers of
  ten and two and their neighbours. A one-off run of 12 million values
  also matched. This is the runtime's formatter, so every `{x}` and
  `print` of a float gains, not only std.json.

fastc now decodes this workload about 2.5× faster than Go and is about
1.8× behind serde_json. It encodes about 25% slower than Go and about
5.5× slower than serde. Encoding is still one string per object and
array, copied into its parent. That is next.

### HTTP, `POST /orders`

`bench/http/run.sh` with `ENDPOINTS="orders typed"` on the same layouts:
[results-cloud-4cpu-orders.md](../../bench/http/results-cloud-4cpu-orders.md).
That run was made after direct decoding and before the float change.
Requests/s on one server CPU:

| | fastc | axum | Fiber |
|---|---:|---:|---:|
| 2026-12-13, tree decoding | 94,549 | 120,956 | 60,579 |
| 2026-12-14, direct decoding, run 1 (interrupted) | 133,386 | 124,812 | 62,427 |
| 2026-12-14, direct decoding, run 2 | 120,064 | 130,513 | 64,501 |

On one CPU, fastc went from 22% behind axum to level with it, within this
machine's noise (the two runs disagree on the order). On two CPUs,
fastc answers more requests than axum (224k vs 204k), but its p99 is
worse (4.6 ms vs 1.5 ms). See below.

## Open issues, as of this note

- **`float_contract` failed** in this container because clang's
  AddressSanitizer runtime (`libclang_rt.asan`) wasn't installed. The
  numerics were fine: every gcc and clang release case printed the
  unfused results. With `libclang-rt-18-dev` installed, the test passes.
  The container is rebuilt for each session, so a session's setup has to
  install that package for the test to run.
- **HTTP p99 at saturation.**
  - On two CPUs at full load, fastc's p99 is 4.3-4.6 ms, against axum's
    1.4-1.9 ms, though fastc's median is lower and its throughput higher.
  - At a fixed 100k requests/s, the two have the same p99: 1.56 ms and
    1.57 ms.
  - At 180k requests/s (5 interleaved runs), the median p99 is 2.71 ms
    against 1.73 ms.
  - So the difference appears only near saturation. About 3% of
    requests sit in a cluster around 5.5 ms.
  - Ruled out: logging (the raw handler logs nothing), the two worker
    processes sharing a CPU (pinning each made no difference), and an
    uneven split of connections (72/56 runs show no link with p99).
    Spinning before sleeping in the event loop gave no clear result.
  - `oha` on two CPUs is itself close to its limit here.
  - Finding the cause needs `perf` (not available in this VM) or a
    machine where the load generator doesn't share CPUs with the server.
    It is not fixed.
- **Linear owned blocks (ADR 0067, O6)** are a proposal only. No branch
  has an implementation (origin/main 312e950 is merged into this
  branch), so std.json doesn't depend on them.

## Later still: single-buffer encoding and vector scans

[ADR 0078](../adr/0078-strings-written-in-place.md) has the details. A
function that returns an interpolation, or one string it only appends
to, gets an `__into` version that writes into its caller's buffer, so
`encode` of an order writes one buffer and no string per part.
`bench/json/run.py --runs 5 --instructions`, same machine:

| | encode ms | decode ms | encode instructions | decode instructions | encode allocations |
|---|---:|---:|---:|---:|---:|
| fastc, start of the day (1b90af0) | 44.1 | 178.4 | 59.5M | 96.8M | 428,575 |
| fastc, now | 12.0 | 27.3 | 15.3M | 35.7M | 61,909 |
| Go encoding/json | 18.7 | 67.4 | 19.2M | unavailable | |
| Rust serde_json | 5.0 | 14.3 | 7.5M | 20.7M | |

Instructions are counted with callgrind on 2,000 orders. On this
workload fastc now encodes about 1.6× faster than Go and decodes about
2.5× faster. It is still 2.4× behind serde_json to encode and 1.9× to
decode. The milestones set for this work were encode under 3 ms, decode
under 10 ms and RSS under 20 MiB. None is met yet: 12.0 ms, 27.3 ms and
35.8 MiB.

## Last: fields nothing reads

[ADR 0079](../adr/0079-selective-materialization.md) has the details.
When the compiler can see that a program never reads a decoded field, it
checks that field's value as decoding would and stores an empty value
instead of building it. `bench/json` gains nothing from this, because
`orders.fc` also encodes `Order`, which reads every field.
`bench/json/select.fc` decodes the same text and reads only `qty`. Five
runs in the same container, total time minus generation divided by 10
repeats, medians:

| | ms per decode |
|---|---:|
| `orders.fc`, every field built | about 25 |
| `select.fc`, only `items` and their `qty` built | about 18 |

These were timed with the shell clock around whole processes, not with
`run.py`, so they compare only with each other. The `decode ms` column
above comes from `run.py`.

## What "owned buffer integration" means here

The roadmap's O6, linear owned blocks that a callee fills and hands
back, is not implemented. The owned buffer this work uses is the
`FcBuf` passed to `__into` writers (ADR 0078). The caller owns it, a
callee only appends to it, and the cleanup that ADR 0077 registers
drops it on failure. There is no new ownership form in the language.

## Next round: where decode's time and memory go

Profiled with callgrind on 2,000 orders, one decode measured as two
decodes minus one. After the work above, a decode took 34.0M
instructions:

| Share | Where |
|---:|---|
| about 22% | malloc and free (glibc) |
| 13% | `key_is`: 31,000 keys tested against 102,000 candidate fields, byte by byte |
| 9% | the `Order` reader itself |
| 6% | `read_key` |
| 3% | `strtod`, once per order for `total` |

**Kept: keys compared by the runtime.** The decoders derive.rs writes
now test a key with `fc_str_json_key_is` (`runtime/include/fastc/rt.h`):
a length check and `memcmp`, inline, instead of a std.json loop over
bytes. One decode went from 34.0M to 31.2M instructions. Wall time for
`orders.fc` in decode mode (generation, one encode and 10 decodes), 9
interleaved runs, medians: 405 ms against 420 ms, and 405 ms against
443 ms in an earlier set of 5. These were measured in a fresh container
that is slower than the one used above, so they compare only with each
other.

**Tried and dropped: a small-block free list.** Per-thread lists of
freed blocks of up to 512 bytes, in front of malloc. It cut one decode
to 30.0M instructions with 64 KiB kept per size class, and to 24.6M with
1 MiB per class. Neither was faster in wall time at 20,000 orders (422 ms
and 432 ms against 405 ms in the same runs), and peak memory rose from
35.7 MiB to 39.7 and 40.1 MiB. At this size decode looks bound by memory
traffic, not instructions, and last-in-first-out reuse scatters
addresses. The code is not in the tree.

**Tried and dropped: room for 4 elements in every `[]`.** Arrays the
decoder builds start empty, so each takes a header and, on the first
push, a second block. Giving `[]` inline room for 4 elements saved
0.7 MiB of peak memory, and the time change (435 ms to 420 ms) was within
noise. It isn't worth a new builtin.

**Memory.** Peak RSS by stage at 20,000 orders, measured with a C
wrapper around `wait4` (the Python harness's own `ru_maxrss` floor is
about 13 MiB):

| Stage | fastc | Rust serde_json |
|---|---:|---:|
| empty process | 1.2 MiB | |
| orders generated (`gen`) | 16.0 MiB | 11.1 MiB |
| plus the 5.26 MB encoded text | 22.2 MiB | 16.4 MiB |
| plus one decoded copy | 35.5 MiB | 27.4 MiB |

All three programs keep the generated orders alive while decoding, so
the 20 MiB milestone can't be met on this benchmark by the decoder alone:
the input data and its text already take 22 MiB. fastc uses about 50%
more than Rust for the generated orders and about 20% more for a decoded
copy. A string carries a header of about 40 bytes, and an array a
header of about 64 bytes plus a separate block of elements. Closing that
gap means changing how values are laid out in memory (inline short
strings, smaller headers), which is a language and runtime decision,
not a decoder change.

## Encode: one buffer for the whole document

A callgrind profile of one encode (15.3M instructions) put 40% in
appending (`fc_buf_add` and `memcpy`) and about 25% in malloc. The
amendment to [ADR 0078](../adr/0078-strings-written-in-place.md) has the
changes: appending is inline, an accumulator's plain version writes
through its `__into` version, and a finished buffer becomes the string
without a copy. Each step, measured in the same container (encode mode:
generation plus 10 encodes, median of 5 runs):

| | instructions, one encode (2,000 orders) | encode mode | peak RSS, encode run |
|---|---:|---:|---:|
| before | 15.3M | 184-266 ms | 22.9 MiB |
| inline appends | 11.3M | 190-210 ms | 23.0 MiB |
| accumulators through `__into` | 7.3M | 139-145 ms | 28.9 MiB |
| buffer becomes the string | 7.2M | 126 ms | 22.8 MiB |

`bench/json/run.py --runs 5 --instructions` afterwards (`results.md`),
in this slower container:

| | encode ms | decode ms | peak RSS, decode run | encode instructions | decode instructions |
|---|---:|---:|---:|---:|---:|
| fastc | 8.79 | 40.04 | 35.8 MiB | 7.19M | 32.1M |
| Rust serde_json | 7.55 | 21.66 | 28.2 MiB | 7.51M | 20.7M |
| Go encoding/json | 33.82 | 132.86 | 43.2 MiB | 19.5M | unavailable |

In this run fastc's encode is 1.16× behind serde_json's, with slightly
fewer instructions, and decode is 1.85× behind. Rust's own encode took
5.0 ms in the morning's container and 7.55 ms here, so compare these
numbers only with each other. None of the milestones (encode under 3 ms,
decode under 10 ms, RSS under 20 MiB) is met.

During the full test run, one generated program in the oracle suite
timed out at 60 s under parallel load. Alone, it builds in 15.4 s with
this compiler and 15.6 s with the previous commit's. With
`--no-fail-fast` all 52 suites passed.

## HTTP p99 at saturation: the load generator's threads

The open issue above (fastc's p99 of 4.3-4.6 ms on two CPUs, against
axum's 1.4-1.9 ms) was the measurement, not the server.

- In a fresh container, the two-CPU `/typed` run gave both servers the
  same tail. Over 3 interleaved runs, fastc's p99 was 4.54-4.62 ms and
  axum's 4.81-4.93 ms. p99.9 was about 8.4 ms for both, close to one and
  two 4 ms timer ticks (`CONFIG_HZ=250`, `PREEMPT_NONE`).
- `/proc/<pid>/schedstat` during a run: oha's threads used 15.9 s of CPU
  in an 8 s window, the whole of their two CPUs, and spent another 15.9 s
  waiting on a run queue. The server workers waited 6-141 ms, and
  `ksoftirqd` ran under 1 ms per CPU.
- oha starts one tokio worker per physical core of the machine (4),
  whatever its affinity, plus helper threads. On two CPUs they queue, and
  a response whose connection's worker is waiting lands about one
  timeslice later. Why axum's p99 escaped this in the earlier container
  wasn't established. In this one, it doesn't.
- With `oha --worker-threads 2`, oha's run-queue wait fell to 9-21 ms,
  and over 3 interleaved runs, fastc's p99 was 1.30-1.41 ms and axum's
  1.26-1.70 ms, at 198-213k and 181-211k requests/s.

`bench/http/run.sh` now gives oha one worker per CPU it is pinned to. The
full run afterwards (`bench/http/results-cloud-4cpu.md`, one run per
cell) puts fastc's two-CPU p99 at 1.25-1.97 ms and axum's at 1.19-2.54 ms
across the five endpoints. Fiber stays at 4.8-5.5 ms, which wasn't
investigated. In that layout oha uses both of its CPUs fully, so the
two-CPU throughput figures are partly oha's limit. No server change was
needed or made.

## Optionals as one pointer (ADR 0080, L4)

`str?`, `[T]?` and `{K: V}?` are now the pointer alone, NULL for none,
instead of a 4-byte tag padded to 8 next to the pointer. `Order`'s
`note: str?` shrinks from 16 bytes to 8, so `Order` goes from 72 to 64
bytes. Before (091327d) and after, same machine and session:

| | before | after |
|---|---:|---:|
| decode: bytes allocated | 17,327,458 | 17,065,314 |
| decode run: peak live bytes | 30,944,332 | 30,420,044 |
| decode: instructions | 32,155,201 | 31,766,769 |
| peak RSS, gen / encode / decode (MiB) | 15.4 / 22.8 / 35.6 | 15.3 / 22.6 / 35.2 |

The saving is all in the top-level arrays: 8 bytes in each of the
32,768 slots the decoded array grows to, and twice that at the peak,
where the generated and decoded arrays are both alive. It is the
figure ADR 0080's model gave for this step. Wall time did not move
beyond this session's noise; the host ran slower than for the earlier
sections (Rust's encode 10.5-10.8 ms against 7.55 ms), so the
`results.md` wall times are from a slower machine state, not a
regression. The JSON output is byte-identical (md5 `4cbb07c7…`).

The larger steps, the string and array headers (L1, L2) and decoded
arrays allocated once (L3), are next in ADR 0080.

## Strings with a 24-byte header (ADR 0080, L1)

Every string's header went from 40 to 24 bytes: `cap` and `owner` now
live only in views, literals and strings with room after a `push`.
Before (3313d0d) and after, same machine and session:

| | before | after |
|---|---:|---:|
| decode: bytes allocated | 17,065,314 | 14,528,130 |
| decode run: peak live bytes | 30,420,044 | 26,793,356 |
| encode: bytes allocated | 7,384,348 | 7,033,804 |
| peak RSS, gen / encode / decode (MiB) | 15.3 / 22.8 / 35.4 | 13.6 / 21.1 / 31.9 |

Decode makes about 7.9 strings per order and each is 16 bytes smaller.
The decode run's peak RSS is now 3.7 MiB above Rust's 28.2 MiB, from
7.2 MiB before. Instruction counts, wall times and the HTTP app's
`/orders` and `/db` throughput didn't change beyond noise; the runs are
in ADR 0080's "L1 as built". The JSON output is byte-identical (md5
`4cbb07c7…`).

## Arrays with a 40-byte header (ADR 0080, L2)

Every array's header went from 56 to 40 bytes: `room` and `owner` now
live only in slices and in arrays whose inline elements outgrew their
room. Two low bits of the type pointer record which kind an array is.
Against 0ed2c88, same machine:

- decode allocates 13.54 MB instead of 14.53 MB (16 bytes less per
  array), with the same 272,867 allocations;
- peak live bytes: decode run 26.79 to 25.51 MB, encode run 16.90 to
  16.26 MB;
- peak RSS: gen 13.6 to 13.0 MiB, encode 20.3 to 19.6, decode 31.8-31.9
  to 30.5-30.6 (Rust: 28.2);
- decode instructions 34.75M to 34.07M; encode unchanged.

Wall time and HTTP throughput showed no difference beyond noise, which
was larger on this run's machine than for L1. Details are in ADR 0080's
"L2 as built". The JSON output is byte-identical (md5 `4cbb07c7…`).

## Decoded arrays allocated once (ADR 0080, L3)

The direct decoder keeps an array's elements on a per-thread scratch
stack and, at `]`, moves them into an array of exactly their count. An
array past 64 KiB spills into an ordinary doubling array instead: kept
on the stack, the benchmark's top-level array grew the stack to 2 MiB
and was copied out with both alive, which cost more memory than it
saved. Against 322c45f, same machine:

- decode makes 239,534 allocations instead of 272,867, and allocates
  12.62 MB instead of 13.54 MB;
- peak live bytes of the decode run 25.51 to 24.71 MB;
- peak RSS of the decode stage 30.6-30.7 to 29.4 MiB (Rust: 28.2);
  gen and encode unchanged;
- decode instructions 34.09M to 33.08M.

Wall time and HTTP throughput showed no difference beyond noise.
Details are in ADR 0080's "L3 as built". The JSON output is
byte-identical (md5 `4cbb07c7…`).

With L1-L4, the decode stage's peak RSS went from 35.6 MiB to 29.4 MiB,
against the 28.7 MiB the ADR's model estimated and Rust's 28.2 MiB.
