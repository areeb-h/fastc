# Scanner experiment results — 2026-12-09

Compiler/runtime baseline: `16ce67a9af387a884e8231b3f2901032dc8534ac`.
The experiment adds no production compiler dispatch or optimization changes.
Tested experiment source hashes are in [results.json](evidence/results.json).

Host: AMD EPYC 7763 64-Core Processor, Linux x86-64 virtual environment; rustc 1.100.1 (20ddd0171 2026-11-25); cc (Debian 14.2.0-19) 14.2.0.
Rust `-O`, generated C/runtime `-O3`, no LTO or optional Fastc optimization flags.

## Median time per scan or keyword batch

Lower is better. Scanner inputs are approximately 64 KiB; keyword lookup processes
4,217 prepared words. Ten measured samples follow a warm-up, with rotating order.

| Workload | Rust current | Rust byte-span control | Fastc copying slices | Fastc byte-span | Rust current / Fastc span |
|---|---:|---:|---:|---:|---:|
| Keyword-heavy scan | 198.96 µs | 206.08 µs | 892.56 µs | 180.77 µs | 1.10× |
| Identifier-heavy scan | 116.86 µs | 114.71 µs | 306.63 µs | 83.88 µs | 1.39× |
| Mixed scan | 171.14 µs | 175.60 µs | 559.17 µs | 158.49 µs | 1.08× |
| Keyword lookup batch | 24.41 µs | 26.85 µs | 173.59 µs | 18.65 µs | 1.31× |

## Observed sample ranges

Minimum–maximum microseconds per scan/batch. These are descriptive samples on a
shared host, not confidence intervals. The mixed and keyword-heavy scan ranges
overlap; do not treat modest median differences as established significance.

| Workload | Rust current | Rust byte-span control | Fastc copying slices | Fastc byte-span |
|---|---:|---:|---:|---:|
| keywords | 183.63–219.34 | 188.63–239.41 | 816.77–1174.24 | 166.08–204.02 |
| identifiers | 111.15–130.28 | 109.85–135.02 | 291.95–325.86 | 76.94–103.46 |
| mixed | 159.70–235.81 | 161.54–417.15 | 531.08–695.27 | 141.06–195.47 |
| keyword_lookup | 19.69–50.73 | 26.23–34.61 | 168.13–201.01 | 16.88–21.72 |

## Allocations and resize requests per scan

Inputs are prepared before counting. Bytes are cumulative requested allocation
sizes, including resizes; this is not a peak-memory measurement. Counters are
absent/disabled in timing runs. Both Rust modes have identical counts.

| Corpus | Rust calls / bytes | Fastc copying calls / bytes | Fastc byte-span calls / bytes |
|---|---:|---:|---:|
| keywords | 13 / 786,336 | 13,234 / 1,274,855 | 14 / 786,376 |
| identifiers | 12 / 393,120 | 4,220 / 593,293 | 13 / 393,160 |
| mixed | 13 / 786,336 | 6,910 / 1,048,424 | 14 / 786,376 |

## What the measurements support

The idiomatic port is slower than the current Rust restricted scanner. Inspecting
generated C shows sequential calls to `fc_str_eq` for string `match`, plus a copying
`fc_str_slice` for each identifier. These are observable costs in the actual path.

The explicit Fastc byte-span version avoids identifier substrings and dispatches
keyword checks by length. It is about 3.5–4.9× faster than the copying scanner on
these corpora, with allocation counts close to Rust. Keyword-only lookup is about
9.3× faster than Fastc string `match` in this run. These improvements combine
eliminating temporary strings and changing keyword classification; their individual
timing contributions are not isolated by this experiment.

Against current Rust, observed Fastc span medians are about 1.08–1.39× faster
across the four workloads. A Rust control using the same explicit length/byte
classification is included; it does not erase the measured Fastc advantage on this
host, but compiler/runtime/code-generation differences remain. This is evidence
about these concrete implementations, not proof that the language is generally faster.

Both Rust scanners emit token triples rather than the production lexer's richer
token values. The full Rust lexer is used as a correctness oracle on overlapping
inputs, not as the timing baseline. Newline normalization, numeric parsing and
diagnostics differ in scope; full compiler performance has not been measured.

## Validation and next decision

All variants agree on 4,217 keyword inputs, 2,135 restricted scanner cases, and
300 generated overlapping production-lexer inputs. These compare exact token
kinds and byte spans. Generated C and runtime also pass the same cases under
ASan/UBSan with Fastc's own leak tracker. LeakSanitizer is disabled for this host's
process-tracing limitation. Rust harness code is not sanitizer-instrumented.

No default compiler component is replaced. A test-only C adapter provides the
bridge; production interop and source-buffer conversion costs remain unresolved.
Clang, full compiler diagnostics parity, end-to-end speed, and build-time comparison
are not validated. The C/runtime compile duration in metadata is descriptive only;
there is no matched Rust compile-time measurement.

Next: make safe read-only substring matching avoid temporary allocation and make
string-match dispatch length-aware, so ordinary Fastc syntax can approach the
explicit span version. Then expand the scanner subset and validate production
integration before replacing the existing lexer.

Raw evidence: [samples](evidence/samples.csv), [allocations](evidence/allocations.csv),
[environment and summaries](evidence/results.json).
