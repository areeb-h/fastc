# Self-Hosted Compiler (`compiler/`)

This package contains the Fastc-in-Fastc port of the compiler components, organized to mirror `crates/` and enforced by the repository's 1,000-line hygiene rule (`scripts/gate.sh`).

## Layout

- [`fastc.toml`](fastc.toml) — Package manifest (`fastc_compiler`) anchoring `syntax.*`, `check.*`, `emit.*`, and `drivers.*` imports from `compiler/`.
- `syntax/` — Lexer, parser, formatter, diagnostics, module paths, symbols, and loader (mirrors `crates/syntax`):
  - Lexing: `token.fc`, `lex_scan.fc`, `lex_sql.fc`, `lexer.fc`
  - Parsing: `ast.fc`, `parse_budget.fc`, `parse_type.fc`, `parse_pat.fc`, `parser.fc` (expression/statement core), `parse_extern.fc`, `parse_test.fc`, `parse_view.fc`, `parse_type_decl.fc`, `parse_decl.fc`
  - Frontend passes: `diag.fc`, `fmt.fc`, `modules.fc`, `symbols.fc`, `loader.fc`
- `check/` — Type system, declaration collection, body checking, generics, and frame graph (mirrors `crates/check` + frame analysis):
  - Core types & registry: `types.fc`, `number.fc`, `known.fc`, `slice.fc`
  - Declaration checking (acyclic layers): `slot_forms.fc` → `state.fc` → `sealed.fc` / `interfaces.fc` / `externs.fc` / `clauses.fc` → `resolve.fc` → `slot_count.fc` → `slots.fc` → `decls.fc`
  - Body checking (acyclic layers): `hir.fc` → `construct.fc` / `decimals.fc` / `viewers.fc` / `log_checks.fc` → `patterns.fc` → `flow.fc` / `unpack.fc` / `usefulness.fc` → `lambdas.fc` / `tuple_assign.fc` → `calls.fc` → `methods_info.fc` → `route_guards.fc` / `routes.fc` → `bodies.fc` (mutually recursive expression/statement core)
  - Conversions the compiler writes: `derive_nodes.fc` → `derive_encode.fc` / `derive_decode.fc` → `derive_direct.fc` → `derive.fc`
  - Whole-program passes: `constant.fc`, `graph.fc`, `unread.fc`, `generic.fc`, `route_clash.fc`, `openapi.fc` (the documents `openapi` asks for), `frame_graph.fc`
  - Passes over the built program, in order: `generic.fc` → `specialize.fc` → `par_lift.fc` → `defunc.fc`, with `captures.fc` (what a function value holds) and `hir_text.fc` (the text that equal functions share, and that the dumps print)
  - Checks of the finished program: `effects.fc` (what each function may do and wait for), `suspension.fc` (which can sleep, and `sync`), `linear.fc` (each `std.memory` block used up once), `ownership.fc` (who holds each value, and `borrow`) with `own_tree.fc`, `own_flow.fc` and `own_moves.fc`, `chains.fc` and `pipeline.fc` (pipelines that run as one loop), `region.fc` (what would outlive a region)
  - The whole of it, in order, for a caller that compiles: `program.fc`
- `emit/` — The C generator (mirrors `crates/emit_c`): `state.fc` (what it holds, and the C names of types) → `ctype.fc` (C types, names, signatures, literals, descriptors) → `dispatch.fc` (function values holding their entry) / `byte_order.fc` (layout records' bytes) → `types.fc` (definitions, descriptors and helpers) → `gen.fc` (functions, statements and expressions; one file, as its parts call each other) → `program.fc` (the program's text)
  - What `gen.fc` uses: `lines.fc` (the lines, frames and scopes being written), `ctext.fc` (pieces of C text), `reads.fc`, `convert.fc`, `keyed.fc` (a `match` on many keys), `writers.fc`, `par.fc`, `extern.fc`, `frame.fc` / `frame_c.fc` (functions that sleep) and `heap_free.fc`
  - The optimizations' proofs: `interval.fc` (what values lie in), `views.fc`, `loops.fc` / `affine.fc` / `noalias.fc` / `nest.fc` (range loops), `pipeline.fc` / `vector.fc` (reductions) and `symbolic.fc` (sums known without their loop)
- `drivers/` — Differential-testing CLI drivers (`*_dump.fc`, `parse_sexp.fc`, `io.fc`, and `skips.fc`, which says what they leave out) invoked by `scripts/self-host-*.sh`.
- `bench/` — Standalone lexer and parser timing harnesses (`lex_bench.fc`, `parse_bench.fc`).

## Conventions

- Keep every `.fc` module acyclic and at or under **1,000 lines**.
- The two mutually recursive cores (`syntax/parser.fc` and `check/bodies.fc`) carry explicit ceilings in `scripts/gate.sh` because Fastc forbids cyclic module imports and `mut`-parameter function values; keep all non-recursive helpers factored out of them.
- Keep all files formatted with `fastc fmt` (checked by `scripts/gate.sh --stage format` and `.github/workflows/security.yml`).
- Keep `check/known.fc` synchronized with `crates/check/src/builtins.rs` (verified by `cargo test -p fastc_check`).
