# Automatic string matching — 2026-12-09

This experiment builds the same `scanner.fc` source twice with
`FASTC_STRING_MATCH=0` and `1` and links both into the same timing process.
The scanner source and C adapter are unchanged from the first experiment.

Compiler patch base: `bbe367a7a2157dc95b0ae2f7b2dd02b4e57492c0`.
The exact measured compiler source is identified by
[source hashes](automatic-evidence/compiler-source-sha256.json); experiment source
hashes and toolchain/host metadata are in [results.json](automatic-evidence/results.json).

## Median microseconds per scan or lookup batch

| Workload | Canonical Fastc | Automatic Fastc | Manual Fastc span | Current Rust | Canonical / automatic |
|---|---:|---:|---:|---:|---:|
| Keyword-heavy scan | 808.64 | 185.75 | 175.27 | 193.39 | 4.35× |
| Identifier-heavy scan | 303.12 | 89.53 | 83.84 | 119.45 | 3.39× |
| Mixed scan | 542.85 | 161.92 | 159.70 | 171.44 | 3.35× |
| 4,217 keyword lookups | 170.19 | 24.39 | 17.61 | 22.53 | 6.98× |

Automatic scanning is about 3.35–4.35× faster than canonical Fastc on these
corpora; keyword lookup improves about 7×. Its scanner medians are within about
1–7% of the manual span version. It still trails manual span keyword lookup.

Against current Rust, automatic scanning has lower observed medians here, with
the largest difference on identifiers (about 1.33×). Automatic keyword lookup is
about 8% slower than current Rust. Several ranges overlap, and the shared virtual
host produces outliers. No general language superiority or end-to-end compiler
speedup follows from these results. The unchanged matched Rust span control is
also retained in the raw evidence.

## Allocation and resize calls per scan

| Corpus | Canonical Fastc | Automatic Fastc | Manual Fastc span | Current Rust |
|---|---:|---:|---:|---:|
| Keywords | 13,234 | 14 | 14 | 13 |
| Identifiers | 4,220 | 13 | 13 | 12 |
| Mixed | 6,910 | 14 | 14 | 13 |

Automatic and manual span modes request the same cumulative allocation sizes
in the separate counting run. These counts exclude source preparation and are
not peak RSS measurements. Runtime view headers live on the C stack.

## Implemented subset and safety boundary

`FASTC_STRING_MATCH=1` enables two bounded emitter transformations:

1. A string match with literal integer results, unguarded literal string arms,
   and a final unguarded wildcard integer result groups comparisons by byte length.
   Each arm is limited to 32 UTF-8 bytes; at most 64 literal arms and 512 total
   literal bytes are accepted. Bytes compare as unsigned, including embedded NUL.
2. A direct slice used by such a match, or passed to an exactly verified classifier,
   may use a stack view rather than allocating a string. The source must be an
   immutable local or literal; both bounds must be integer literals or local reads.
   Mutable bounds are read-only inputs and are evaluated once. The callee must
   have one immutable string parameter, no declared errors, and only a return of
   that parameter matched to literal integers. No guards, effects, bindings,
   recursion, string return or other escape is permitted.

The view helper runs the same ordered endpoint, UTF-8 boundary and reversed-range
checks as copying slices. Its bytes are not necessarily NUL-terminated at the view
end. Only verified length/byte comparisons consume it; it cannot reach arbitrary
string operations, mutate, escape, or outlive the source. Unproven calls, mutable
sources, computed bounds, guards and escaping strings retain canonical copying.

The existing public emitter entry points remain canonical. `emit_with_options`
adds explicit options without changing those entry points. The CLI validates the
new opt-in flag; emitted source already participates in native cache identity.

## Validation

- All modes agree on 4,217 keyword inputs, 2,135 restricted scanner inputs and
  300 generated overlapping cases against the production lexer, comparing exact
  token kinds and spans. Automatic generated C is checked for engagement: view
  construction present, copying slice calls and sequential string equality absent.
- The same scanner cases pass with generated C/runtime ASan/UBSan instrumentation
  and Fastc's allocation tracker. Rust harness code is not sanitizer-instrumented.
- CLI tests compare hand-written output and exact panic status/stdout/stderr with
  the flag off/on in strict debug/release builds. They cover empty strings, UTF-8,
  embedded NUL, guarded/effectful/escaping fallbacks, source and bound evaluation
  order, negative/out-of-range/reversed/inside-character endpoints, and invalid flags.
- Workspace library tests, CLI unit tests, ownership-transfer integration and
  warnings-as-errors build pass. All 76 golden programs pass in debug/release with
  the flag off and on. Runtime ASan/UBSan: 558 checks, zero failures.
- LeakSanitizer is disabled on this process-traced host; Fastc's tracker remains
  enabled. Clang and the full quality gate are not validated here.

## Limits and next step

Allocation elimination changes physical allocation-failure behaviour; this is
experimental and remains off by default. General slices still have documented
copying semantics. There is no public borrowed-string type or general interprocedural
borrow inference. The resource-exhaustion policy and broader graduation evidence
remain unresolved. Compilation-time and binary-size regressions are not assessed.

The new lowering is still implemented in the Rust compiler. The Fastc scanner is
a research component, not the production lexer. Next expand independent lifetime,
rejection and cross-compiler coverage before considering any default change.

Raw evidence: [samples](automatic-evidence/samples.csv),
[allocations](automatic-evidence/allocations.csv),
[metadata and sample ranges](automatic-evidence/results.json).
