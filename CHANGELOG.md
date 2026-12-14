# Fastc changelog

## Unreleased — managed-frames development

Initial consolidated record; not an exhaustive historical changelog.

- Self-hosting research (ADR 0071, 2026-12-14): `compiler/syntax/lexer.fc`, the lexer written in Fastc, gives the Rust lexer's exact tokens and diagnostics on 343 files, checked by the gate's new "Self-hosted lexer" stage (`scripts/self-host-lexer.sh`). That first version was slower than Rust; the shipped compiler doesn't use it.
- `mut` parameters (ADR 0073, experimental, 2026-12-14): `fn add(p: mut Parser, node: int)` changes the caller's `mut` variable in place, passed by address in C. Refused: an argument that isn't a `mut` variable, the same variable given twice, captures, function values, older region variables, defaults, fields, interfaces, `async fn` and `Block[T]`. `fastc examples mut-parameters`; `fastc symbols --json` and `fastc explain resources` report `"mut"`. State threaded through calls no longer copies: 40,000 tokens through a parser state, 27 s before, 6 ms after.
- `std.fs` and `std.process` (ADR 0074, experimental, 2026-12-14): `process.args()` gives a program its arguments; `fs.read`, `read_text`, `write` and `write_text` read and write whole files, failing with `FsError` carrying the path. `fastc examples line-count`.
- Fixed diagnostics: an assignment as a `match` arm is reported as such, with the block to write, and no longer makes the next arm read as a lambda; types on names unpacked from a tuple are refused with the fix; changing a parameter suggests a copy or a `mut` parameter.
- Self-hosting (ADR 0071, 0072): the Fastc lexer rewritten on `mut` parameters with scalar tokens, at parity on 350 files and faster than the Rust lexer at lexing alone (88 against 128 ms for 20 passes, informal); ADR 0072 proposes SH2, the parser.
- Self-hosting SH2a (ADR 0072, 2026-12-14): `compiler/syntax/parser.fc` parses types, patterns and expressions exactly as the Rust parser does, trees, spans and diagnostics, on 11,635 fragments harvested from the repository plus hand-written edge cases; gate stage "Self-hosted parser" (`scripts/self-host-parser.sh`). Lexing and parsing them 20 times takes about 215 ms against Rust's 300 or more, with fewer allocations and a higher peak heap (informal). The shipped compiler doesn't use it.
- Self-hosting SH2b (ADR 0072, 2026-12-14): the Fastc parser also parses statements and blocks, with the Rust parser's trees, diagnostics and recovery, on 13,108 harvested and hand-written fragments (979 blocks); a `match` arm or `catch` handler written as a block is no longer skipped.
- Values from `match` block arms (ADR 0075, experimental, 2026-12-14): in a `match` used as a value, a `{ … }` arm gives its last line, or leaves with `return`, `fail`, `break` or `continue`; binding a `match` whose block arm gives nothing is refused with the fix. `fastc examples match-values`.
- `xs.truncate(n)` (ADR 0075, experimental, 2026-12-14) keeps the first `n` elements of a `mut` array in place; a negative `n` panics.
- Fixed: with `mut` parameters, a value assigned into an indexed place was read after the index in C but before it in the ownership facts; the facts now follow C's order.
- Faster: `==` on a sum type without fields compares tags in C instead of calling the runtime's generic equality.
- Fixed: with `mut` parameters, `pair(ys.count(), grow(ys))` and `ys.count() + grow(ys)` ran `grow` before reading `ys`. Arguments, operands, builtin receivers such as `p.text.byte_at(advance(p))` and `extern` arguments are now read left to right. An argument that reads a `mut` variable into a scalar, `push(p, parse(p)?)`, is no longer refused as sharing it.
- Fixed: the Fastc lexer stopped with an error on a closing bracket that opened nothing; it reports it as the Rust lexer does.
- Fixed: `print("\é")`, an unknown escape before a non-ASCII character, made `fastc check` panic. It is now an "unknown escape sequence" diagnostic.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- The installer now says when its folder is not on PATH and prints the exact lines to add it, for this shell and for new ones.
- Diagnostics from a zero-knowledge agent trial: `catch e => { … }` now says a handler is one expression (was a map-literal `:` error); a `catch` handler that is a `match` giving no value says so (was "expected int, found nothing"); `continue`/`break`/`return`/`fail` where a value is expected says it is a statement and points to `2 => { continue }` (ADR 0075). No language change. `fastc docs std.MODULE --json` exports gain an optional `doc` field from the std source comment, and `--signatures` is accepted for modules (was invocation_error). Golden: err_catch_block, err_block_arm_value.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
