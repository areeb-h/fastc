# Fastc scanner self-hosting experiment

This ports keyword recognition and a restricted scanner to Fastc without changing
production compiler dispatch. `scanner.fc` contains the actual implementations;
`bridge.c` is a test-only adapter into generated static C functions. This is not
a supported Rust/Fastc FFI or a complete lexer replacement.

Superseded for lexer parity (2026-12-14): `compiler/syntax/lexer.fc` ports the
whole Rust lexer and the gate compares the two ([ADR 0070](../../docs/adr/0070-self-hosting.md)).
This experiment and its measurements remain as historical evidence.

## Run

From the repository root, with Rust, Python 3, a C compiler and `ar` installed:

```sh
python3 research/selfhost-scanner/run.py --check-only
python3 research/selfhost-scanner/run.py --sanitize
python3 research/selfhost-scanner/run.py
```

The script builds the release compiler, emits C, links it with the existing Rust
keyword recognizer and a separate Rust restricted scanner, and checks outputs
before measuring. Generated C, binaries and new measurements go under
`target/selfhost-scanner/`. GCC/libasan is required for this sanitizer command;
`CC` can select the compiler for unsanitized runs. The harness currently targets
the default Linux Cargo target layout.

All optional Fastc optimizations are off. The generated code receives GCC `-O3`,
Rust receives `-O`, and neither uses LTO. Compiler/system metadata, source hashes,
raw samples and a separate allocation-count run accompany the results.

## Defined subset

Both scanners return flat triples `(kind, start_byte, end_byte)`:

| Input | Kind |
|---|---|
| ASCII identifier starting with a letter or `_` | 0 |
| Existing 20 Fastc keywords | 1 through 20, in lexer declaration order |
| A run of decimal digits | 21 |
| One of `(){}[]=,+-*/` | 100 plus ASCII byte |
| Unsupported byte | -1, with its one-byte span |

Whitespace and `#` comments are skipped. Unsupported input produces a rejection
marker and scanning continues. These markers are the prototype's diagnostic
contract; they are not the production lexer's diagnostics. UTF-8 bytes outside
comments/whitespace are individually rejected. Strings, floats, interpolation,
multi-byte operators, delimiter validation, numeric conversion/overflow, and
newline/EOF normalization are outside this contract. In particular, classifying
a digit run does not prove that it is a valid production integer literal.

## Implementations and validation

- `fastc_copy`: idiomatic string `match`; identifiers create a normal copying
  slice before keyword recognition.
- `fastc_span`: checks length and source bytes directly; avoids that slice.
  Both variants retain the same scanner, token layout and runtime checks.
- `rust`: independent restricted scanner using byte slices, `Vec<Token>` and
  the production `fastc_syntax::lexer::keyword` function.
- `rust_span`: the same Rust scanner with the identical explicit length/byte
  keyword specialization as `fastc_span`. This controls for the algorithm change.

Every Fastc variant is checked against 4,217 keyword inputs, 2,135 scanner inputs
(including all ASCII bytes, long tokens, unsupported UTF-8 and fixed-seed random
inputs), and 300 generated overlapping cases against the production lexer.
Both Rust classifiers also agree on these inputs. Exact token kinds and byte
spans are compared, not just a checksum. A handwritten
fixture also anchors the restricted oracle's token/span contract.

Sanitizer mode instruments generated C and runtime with ASan/UBSan; the Rust
harness is not sanitizer-instrumented. Fastc's runtime allocation tracker checks
for leaked blocks. LeakSanitizer is disabled for process-tracing compatibility.

## Timing and allocation method

Three approximately 64 KiB corpora cover keyword-heavy, identifier-heavy and
mixed input. An additional keyword-only benchmark classifies 4,217 words per
iteration. These are synthetic workloads, not end-to-end compiler benchmarks.

The harness prepares input strings/handles outside timing. Scanner timing includes
creating tokens, folding their fields into an identical digest, and releasing the
token vector. The copy variant also creates/releases keyword slices. Keyword-only
timing excludes input-string allocation. Full token comparisons run before timing;
digests are checked on every timed iteration and consumed through `black_box`.

Each implementation has a warm-up sample, then ten samples with rotating run
order. Each sample repeats scanning 100 times or keyword lookup 1,000 times.
Native calls cross the test adapter once per scan/batch. No startup or text
conversion is timed. A real Rust-to-Fastc integration could additionally pay
for converting its source buffer into `FcStr`; this experiment excludes that
cost and does not establish an end-to-end compiler speedup. Samples run on a shared virtual host without CPU affinity;
medians/ranges are descriptive, not a statistical significance claim.

Allocation counting uses a separate instrumented Rust binary and a temporary
Fastc allocator wrapper, outside timing runs. Counts include allocations and
resizes while scanning/digesting, and exclude prepared input text. Requested
bytes are cumulative requests (including resize requests), not peak RSS or live
memory. The counting wrapper delegates to each implementation's normal allocator.

See [measured results](RESULTS.md) for the tested source baseline and limitations.

## Automatic lowering comparison

The follow-up experiment compiles the unchanged scanner source with canonical
and automatic string matching, then links both into one comparison process:

```sh
python3 research/selfhost-scanner/run.py --string-match --check-only
python3 research/selfhost-scanner/run.py --string-match --sanitize
python3 research/selfhost-scanner/run.py --string-match
```

`fastc_auto` runs the original `keyword(src[start..pos])` path compiled with
`FASTC_STRING_MATCH=1`. `fastc_copy` remains compiled with the flag off, and both
manual span and Rust controls remain present. Results go to
`target/selfhost-scanner/string-match/`, preserving the default run directory.
The harness requires generated-C evidence that the automatic pass engaged.
Only this new option enables an optimization flag; other optional passes remain
off. See [automatic lowering results and safety subset](AUTOMATIC.md).
