# Performance-gated self-hosting

Owner direction: replace Rust only when Fastc demonstrates equivalent correctness
and competitive performance; retain Rust when it outperforms Fastc. No migration
by source-line quota. Existing compiler remains authoritative during research.

## Candidate order

1. Restricted scanner (existing evidence; expand to full lexer parity).
   Full lexer parity reached 2026-12-14: [ADR 0071](../adr/0071-self-hosting.md)'s
   SH1, `compiler/syntax/lexer.fc`, gives the Rust lexer's exact tokens and
   diagnostics (350 files), and its second version, on ADR 0073's `mut`
   parameters, lexes faster than the Rust lexer (informal). Rust stays
   authoritative: nothing is replaced before a controlled measurement.
   Parser, first third (2026-12-14): ADR 0072's SH2a parses types, patterns
   and expressions with the Rust parser's exact trees and diagnostics on
   11,635 fragments, faster and with fewer allocations but a higher peak heap
   (informal, ADR 0072 section 7). Statements and blocks (SH2b) followed at
   the same parity, 13,108 fragments (ADR 0072 section 8), then
   declarations and views (SH2c): whole files, 20,835 fragments with 502
   files, parsing about twice as fast as Rust (ADR 0072 section 9).
   Diagnostic projection (2026-12-15): ADR 0091's SH3a renders
   diagnostics, their JSON and suggestions with exact parity on every repository file,
   slower than Rust (931 against 582 ms, informal); the formatter (SH3b)
   at exact parity, faster than Rust (363 against 508 ms, informal).
2. Route pattern parsing and overlap (new candidate in research/selfhost-routes).
3. Pure graph traversal, symbol lookup and diagnostic projection. Graph
   traversal and module path rules: exact parity, gated (ADR 0091 SH3c,
   2026-12-15); symbol lookup too (369 against Rust's 487 ms, informal),
   and the module loader (288 against 494 ms, informal).
   Type checking (SH4, ADR 0097): declarations at exact parity, gated
   (49 against 80 ms, informal).
4. Full lexer/parser and type analysis only after prerequisite language features.
5. Native lowering and bootstrap only after independent equivalence validation.

Keep Rust production code unchanged until candidate passes exact success/error
parity, malformed and generated differential inputs, sanitizer and full gates,
matched performance and memory measurements, and reproducible bootstrap/build
checks. Include conversion, FFI, allocation, cleanup and build overhead.
Benchmark both idiomatic and equivalent-algorithm implementations; do not compare
a restricted candidate against a richer production component. Measure parse,
preparsed overlap, combined operation and realistic route tables separately.
If Rust is faster on a required workload, retain it and investigate Fastc
representation, borrowing, bounds checks or algorithm quality. No automatic
promotion, no autonomous optimization or runtime learning.

Route candidate stores offsets into original strings, avoiding per-segment
string copies at source level. Duplicate parameter checking is bounded linear
search per parameter (64 segments), unlike Rust's BTreeSet; this is a deliberate
experiment, not a claim of superior complexity. Source strings must outlive
their spans. No production ABI or route checker changes. Test exact error
precedence, segment contents, all existing Rust cases, 4096/64 limits, generated
valid/invalid pairs, and symmetric overlap. Benchmark Rust's actual
RoutePattern::parse and overlaps against Fastc, including result conversion.
Tests and measurements deferred by owner; no speed claim or migration yet.
