# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Self-hosting research (ADR 0070, 2026-12-14): `compiler/syntax/lexer.fc`, the lexer written in Fastc, gives the Rust lexer's exact tokens and diagnostics on 343 files, checked by the gate's new "Self-hosted lexer" stage (`scripts/self-host-lexer.sh`). That first version was slower than Rust; the shipped compiler doesn't use it.
- `mut` parameters (ADR 0072, experimental, 2026-12-14): `fn add(p: mut Parser, node: int)` changes the caller's `mut` variable in place, passed by address in C. Refused: an argument that isn't a `mut` variable, the same variable given twice, captures, function values, older region variables, defaults, fields, interfaces, `async fn` and `Block[T]`. `fastc examples mut-parameters`; `fastc symbols --json` and `fastc explain resources` report `"mut"`. State threaded through calls no longer copies: 40,000 tokens through a parser state, 27 s before, 6 ms after.
- `std.fs` and `std.process` (ADR 0073, experimental, 2026-12-14): `process.args()` gives a program its arguments; `fs.read`, `read_text`, `write` and `write_text` read and write whole files, failing with `FsError` carrying the path. `fastc examples line-count`.
- Fixed diagnostics: an assignment as a `match` arm is reported as such, with the block to write, and no longer makes the next arm read as a lambda; types on names unpacked from a tuple are refused with the fix; changing a parameter suggests a copy or a `mut` parameter.
- Self-hosting (ADR 0070, 0071): the Fastc lexer rewritten on `mut` parameters with scalar tokens, at parity on 350 files and faster than the Rust lexer at lexing alone (88 against 128 ms for 20 passes, informal); ADR 0071 proposes SH2, the parser.
- Fixed: `print("\é")`, an unknown escape before a non-ASCII character, made `fastc check` panic. It is now an "unknown escape sequence" diagnostic.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
