# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Self-hosting research (ADR 0070, 2026-12-14): `compiler/syntax/lexer.fc`, the lexer written in Fastc, gives the Rust lexer's exact tokens and diagnostics on 343 files, checked by the gate's new "Self-hosted lexer" stage (`scripts/self-host-lexer.sh`). Slower than Rust; the shipped compiler doesn't use it.
- Fixed: `print("\é")`, an unknown escape before a non-ASCII character, made `fastc check` panic. It is now an "unknown escape sequence" diagnostic.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
