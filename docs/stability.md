# Stability

The level of every command, language feature and std module, as
[ADR 0065](adr/0065-stability-contract.md) defines them:

- **Experimental:** implemented and tested; may change or be removed
  in any commit.
- **Preview:** validated; changes only through an ADR revision, with
  migration notes.
- **Stable:** supported across releases. Nothing is Stable before the
  first release.

`docs/capabilities-v1.json` is the authority (`experimental`,
`supported` for Preview, `stable`, `in_progress`, `not_available`);
`scripts/check-status.py` fails the gate when this page or
`fastc --help` disagrees with it. A level changes in one batch with its
evidence (ADR 0065 section 5).

The last full gate from a clean checkout is recorded in
[the roadmap](roadmap.md) (`e36d129`, 2026-12-15, ADR 0070 batch 1). Preview entries were
covered by it; "Preview checklist" below means ADR 0065 section 1's
requirements, none of which the entry has been audited against yet.

## Commands

| Command | Level | Blocks the next level |
|---|---|---|
| `check` | Preview | Stable: a release, a second target |
| `fmt` | Preview | Stable: a release, a second target |
| `run` | Preview | Stable: a release, a second target; `--fast` is experimental (ADR 0103) |
| `build` | Preview | Stable: a release, a second target; `--log` is experimental (ADR 0063), `--fast` is experimental (ADR 0103) |
| `agent` | Preview | Stable: a release |
| `doctor` | Preview | Stable: a release, a second target |
| `examples` | Preview | Stable: a release |
| `test` | Preview | Stable: released at Preview, then a second target (ADR 0070) |
| `check-modules` | Experimental | none planned: `check` covers module programs; kept for an explicit root and the partitioned-build benchmark (ADR 0113 section 14) |
| `run-modules` | Experimental | none planned: `run` covers module programs (ADR 0113 section 14) |
| `explain-modules` | Experimental | none planned: it prints generated C, as `explain-c` does (ADR 0113 section 14) |
| `build-modules` | Experimental | none planned: `build` covers module programs; `--partitioned` is research (ADR 0104, ADR 0113 section 14) |
| `symbols` | Experimental | Preview checklist; reads standalone files, module files and whole projects (a folder or its `fastc.toml`, 2026-12-19, ADR 0113 section 15's update), call graphs standalone files only; generic functions are listed as declared, with their type parameters (ADR 0119) |
| `docs` | Experimental | Preview checklist; signatures cover part of the builtins |
| `new` | Experimental | packages (ADR 0051, 0053) |
| `add` | Experimental | packages (ADR 0051, 0053) |
| `sync` | Experimental | packages (ADR 0051, 0053) |
| `verify` | Experimental | packages (ADR 0051, 0053) |
| `explain-c` | Experimental | none planned: the generated C has no compatibility promise |
| `explain` | Experimental | One entry for every form: `explain resources` rests on ADR 0067 (O1–O6 implemented), `explain layout` on ADR 0069's record layouts, which wait on its read benchmark and a second target (ADR 0070 section 4); `explain sql` on databases (ADR 0083 DB3) |
| `db` | Experimental | Preview checklist (ADR 0083 DB3); `schema_policy = "compatible"` (ADR 0088) and migrations on PostgreSQL (ADR 0084 shipped PG1 in v0.2.6; its migrations are refused when compiling) not yet |
| `export-classifier` | Experimental | none planned: a research export (ADR 0070 section 4) |
| `check-buffer` | Preview | Stable: released at Preview (ADR 0070); contract in ADR 0070 section 4 |
| `lsp` | Experimental | none planned: a protocol foundation, not a full server (ADR 0070 section 4) |
| `ui` | Experimental | Preview checklist: the view grammar ([ui-grammar.md](ui-grammar.md)) and the client build (ADR 0076) are experimental |
| `capabilities` | Preview | Stable: released at Preview (ADR 0070) |
| `version` | Preview | Stable: released at Preview (ADR 0070) |

## Language features

| Feature | Level | Blocks the next level |
|---|---|---|
| `named_records` | Preview | Stable: a release |
| `collection_pipelines` | Preview | Stable: a release |
| `explicit_typed_fail` | Preview | Stable: a release |
| `named_record_argument_shorthand` | Preview | Stable: a release |
| `positional_records` | Preview | Stable: released at Preview (ADR 0070) |
| `array_slices` | Preview | Stable: released at Preview, then a second target (ADR 0070) |
| `string_views` | Preview | Stable: released at Preview, then a second target (ADR 0070) |
| `unicode_case` | Experimental | One release of use and a decision on case folding (ADR 0122): `upper()` and `lower()` with Unicode 15.1's full case conversion, Final_Sigma and no locale; `ascii_upper()` and `ascii_lower()` |
| `local_modules` | Preview | Stable: released at Preview (ADR 0070 batch 4) (ADR 0041, ADR 0113); a std module's import follows that module's level, a package's follows `packages` |
| `grouped_imports` | Preview | Stable: released at Preview (ADR 0070 batch 4) (ADR 0111, ADR 0113) |
| `function_values` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0008); a module's function as a value and self-containing function types stay refused (ADR 0008 revision of 2026-12-18) |
| `failing_function_values` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0054) |
| `generic_functions` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0058; 200 instantiations measured, `bench/generics`); `Data` follows std.json |
| `generic_types` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0058; constructors take no type arguments, ADR 0083 DB2) |
| `explicit_type_arguments` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0058, ADR 0083 DB2): `f[int](…)` and `x.f[int](…)` for generic functions; std.sqlite's `rows[T]` follows std.sqlite |
| `interfaces` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0058 section 4b); constraints only, an interface isn't a type |
| `shared_function_names` | Preview | Stable: released at Preview (ADR 0070); the export rule since batch 4 (ADR 0113) |
| `error_set_parameters` | Preview | Stable: released at Preview (ADR 0070 batch 5, ADR 0119) (ADR 0058 slice 4); the empty set stays unsupported (a deviation); std.http's `Route[S, E]` follows std.http |
| `routes` | Experimental | ADR 0057's remaining slices and its `bench/http` comparison |
| `views` | Experimental | Preview checklist (ADR 0060) |
| `guards` | Experimental | Preview checklist (ADR 0061) |
| `field_rules` | Experimental | Preview checklist (ADR 0061) |
| `sealed_and_opaque` | Preview | Stable: released at Preview (ADR 0070 batch 4) (ADR 0062, ADR 0113); decoding, encoding and `json(check:)` follow std.json |
| `without_constraints` | Preview | Stable: released at Preview (ADR 0070); `Encode`, `Decode` and `Data` act through std.json, at its level |
| `literal_types` | Preview | Stable: released at Preview (ADR 0070 batch 4) (ADR 0062, ADR 0113); `Sql` and `trusted` follow std.sql |
| `borrow_parameters` | Preview | Stable: released at Preview (ADR 0070) |
| `mut_parameters` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0073) |
| `match_block_values` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0075); the `std.memory` arm follows `owned_blocks` |
| `array_truncate` | Preview | Stable: released at Preview, then a second target (ADR 0070 batch 3) (ADR 0075) |
| `array_contains` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0090) |
| `array_ends` | Preview | Stable: released at Preview, then a second target (ADR 0070 batch 3) (ADR 0108): `xs.first()`, `xs.last()` (`T?`, refused on `[T?]`) and `xs.flatten()` on `[[T]]` |
| `array_sort` | Preview | Stable: released at Preview, then a second target (ADR 0070 batch 3) (ADR 0110 A1): `xs.sort()` and `xs.sort(a..b)` in place on a `mut` array `<` orders; not stable |
| `number_min_max` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0092) |
| `wrapping_arithmetic` | Experimental | ADR 0115's exit check (audited by ADR 0119): used by a benchmark or recipe and measured against the masked arithmetic it replaces; `wrapping_add`, `wrapping_sub`, `wrapping_mul` and `wrapping_neg` on `int` and the sized integers, modulo 2^bits; no checked or saturating forms yet |
| `exact_decimals` | Experimental | `decimal[P, S]` up to 38 digits, `d` literals (ADR 0086 DE1), exact JSON (DE2): one release of use without a syntax change, SQL conversions (DE2, DE3), decimals in the self-hosted checker slices |
| `module_constants` | Experimental | ADR 0116's exit checks (audited by ADR 0119): one release of use without a syntax change (first released in v0.2.10), constants in the self-hosted checker slices, a recipe or benchmark across three modules; `const NAME = value` and `export const` at a module's top level, an `int`, `float`, decimal, `bool` or `str` computed when compiling and used as a literal; `m.NAME` and `import m.{NAME}` from other modules |
| `import_aliases` | Experimental | ADR 0116's exit checks (audited by ADR 0119): one release of use without a syntax change (first released in v0.2.10), constants in the self-hosted checker slices, a recipe or benchmark across three modules; `import a.b as c` and `import a.b.{x as y}`; one module or export under one name per file |
| `typed_lambda_parameters` | Experimental | ADR 0116's exit checks (audited by ADR 0119): one release of use without a syntax change (first released in v0.2.10), constants in the self-hosted checker slices, a recipe or benchmark across three modules; `(i: int) => i + 1` and `(a: int, b: int) => a + b`; every parameter typed or none; no return type |
| `operators_for_user_types` | Experimental | ADR 0120's exit checks: a release of use and a `bench/` kernel against fields within 1.05× under GCC and Clang, decisions on mixed operand types and ordering, operator constraints in the self-hosted checker, indexed compound assignment; `+ - * / %` and unary `-` on records and sums through `add`, `sub`, `mul`, `div`, `rem` and `neg` in the type's module, `+=` and the others on variables and fields, the constraints `Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` |
| `tuple_assignment` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0102) |
| `stderr_print` | Preview | Stable: released at Preview, then a second target (ADR 0070 batch 3) (ADR 0081) |
| `raw_strings` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0114: `"""…"""`, no escapes or interpolation) |
| `byte_literals` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0082) |
| `catch_blocks` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0082) |
| `match_arm_jumps` | Preview | Stable: released at Preview (ADR 0070 batch 3) (ADR 0082) |
| `sql_blocks` | Experimental | Preview checklist (ADR 0083 DB1 and DB2); `sql { … }` with `$` values, typed rows through `one`, `maybe`, `all`, `run` and `for … in rows(…)?`, every column and value checked |
| `sql_schemas` | Experimental | Preview checklist (ADR 0083 DB3); `[database.NAME]` with migrations, blocks described against their schema when compiling, `database NAME`, `sql NAME { … }`, `open(path, database:)`, `EngineVersion`, `WrongDatabase`, `migrate`, `require_schema` and `SchemaDrift`, `fastc explain sql`, `fastc db` |
| `sql_predicates` | Experimental | Preview checklist (ADR 0083 DB4); module-local `predicate NAME(params) { condition }` declarations spliced into `sql` blocks with `@{NAME(args)}`: parenthesised, arguments evaluated once in order, columns resolved where spliced |
| `sql_transactions` | Experimental | Preview checklist (ADR 0083 DB5); `transaction [read \| serializable \| snapshot \| read serializable] db as tx { … }` on SQLite and (ADR 0084 PG3a) PostgreSQL: commit at the end, rollback on `fail`, `?` or a failed commit, nested blocks as savepoints; early exits, the outer handle, the handle escaping, a caught statement, a call that may suspend and a write in `read` refused when compiling; InTransaction, TransactionAborted and query_only when running |
| `sql_postgres` | Experimental | Preview checklist (ADR 0084 PG1); `[database.NAME] engine = "postgres"` in fastc.toml; `sql { … }` blocks run with std.postgres's `connect`, `one`, `maybe`, `all` and `run`; `connect` on a SQLite database, `open` on a PostgreSQL one, `table` records and migrations on PostgreSQL refused when compiling; `transaction` blocks with each isolation level (PG3a); row locks (`FOR UPDATE` and the others) only inside a write block, refused on SQLite (PG3b); `lock_timeout` and `statement_timeout` per block, `SET LOCAL` and put back after a nested block, `statement_timeout` refused on SQLite (PG3c) |
| `uuids` | Experimental | Preview checklist (ADR 0100 U1 to U4); std.uuid's `Uuid` held by value, ordered as its bytes, shown, logged and sent as JSON in canonical text; only canonical text read by `parse` and JSON; a string literal where a `Uuid` is expected read when compiling; bound and read by SQLite (16-byte BLOB, or canonical TEXT read) and PostgreSQL (`uuid`), and a `table` record key |
| `sql_table_records` | Experimental | Preview checklist (ADR 0083 DB6); `type T(…) table NAME` checked against the table its migrations make (every field a column, one key column that can't be NULL); `db.get[T](key)`, `require`, `insert[T](field: …)` giving the key, `update[T](key, field: …)` naming the fields it sets, and `delete`, each a statement the compiler writes, listed by `fastc explain sql`; generated, key and empty updates refused |
| `regions` | Preview | Stable: released at Preview, then a second target (ADR 0070) |
| `owned_blocks` | Experimental | `std.memory` also exports ADR 0069's `size`; promotes with record layouts or when `size` moves (ADR 0070) |
| `record_layouts` | Experimental | Preview checklist, and AArch64 measured (ADR 0069); its tests pass on AArch64 in CI since 2026-12-18 |
| `byte_order` | Experimental | Preview checklist, and AArch64 measured (ADR 0069); its tests pass on AArch64 in CI since 2026-12-18 |
| `std_builtin_declarations` | Experimental | std-only: promotes with the first std module using it (ADR 0070) |
| `static_api_model` | Experimental | its API is in `std.http` (ADR 0070) |
| `checked_logging` | Experimental | Preview checklist (ADR 0063); the access log's cost measured on a controlled machine |
| `packages` | Experimental | ADR 0053 (proposed) changes `fastc.lock` |
| `tests_and_assert` | Preview | Stable: released at Preview, then a second target (ADR 0070) |
| `assert_fails` | Preview | Stable: released at Preview (ADR 0070 batch 3): `assert value fails [pattern]` (ADR 0093 T2) |
| `test_cases` | Preview | Stable: released at Preview (ADR 0070 batch 3): `test "name" for pattern in [ … ]` (ADR 0093 T3); the `cases` key follows `symbols` |
| `property_tests` | Experimental | `test "name" (xs: [int])` (ADR 0101): shrinking (P2), then the Preview checklist |
| `defaults_and_named_arguments` | Preview | Stable: released at Preview (ADR 0070); through a module since batch 4 (ADR 0113) |
| `record_with` | Preview | Stable: released at Preview (ADR 0070) |
| `methods_from_type_module` | Preview | Stable: released at Preview (ADR 0070 batch 4) (ADR 0055, ADR 0113) |
| `positional_patterns` | Preview | Stable: released at Preview (ADR 0070 batch 4); `match`, `for` and `=` (ADR 0055, revised 2026-12-18) |
| `c_interop` | In progress | ADR 0042's remaining sections |
| `sc1_syntax_migration` | In progress | the migration's remaining steps |
| `package_registry` | Not available | ADR 0053 |
| `stable_concurrency_api` | Not available | the concurrency contract; design accepted in ADR 0107; slice C1 (functions that can reach std.time's `sleep` lowered to stackless frames, no syntax) implemented 2026-12-15. C2's request tasks (a sleeping handler parks and its worker serves others, with experimental std.http limits and no new syntax) implemented 2026-12-17. Public concurrency remains unavailable |

## Std modules

| Module | Level | Blocks the next level |
|---|---|---|
| `action` | Experimental | Preview checklist (ADR 0076 section 6) |
| `auth` | Experimental | Preview checklist (ADR 0061), with std.crypto and std.secret; Stable: a second target |
| `crypto` | Experimental | Preview checklist (ADR 0061), and its independent review (ADR 0070 section 5); Stable: a second target |
| `fs` | Preview | Stable: released at Preview, then a second target (ADR 0070 batch 3; ADRs 0074, 0094); qualified on Linux |
| `html` | Experimental | Preview checklist (ADR 0076); region-backed rendering, measured |
| `http` | Experimental | Preview checklist (ADR 0046, 0048, 0057), bounded request tasks (ADR 0107 C2); Stable: a second target |
| `io` | Experimental | Preview checklist; blocking, one reader |
| `json` | Experimental | Preview checklist (ADR 0056) |
| `log` | Experimental | Preview checklist (ADR 0063); Stable: a second target |
| `math` | Experimental | Preview checklist (ADR 0115): constants as functions (`pi()`, `e()`, `tau()`, `inf()`, `nan()`), libm's float functions with IEEE results outside their domains, `is_nan`, `is_inf`, `is_finite`; accuracy is the C library's; a second target |
| `memory` | Experimental | Preview checklist (ADR 0067 O6) |
| `net` | Preview | Stable: released at Preview, then a second target (ADR 0070); the macOS branches have never been compiled |
| `par` | Experimental | ADR 0117 slices P0 and P1 only (`map`, `map_indexed`, `tabulate`, `sum`, `reduce`, `map_reduce`, over plain values): P2–P4 (in-place forms, buckets, counted values), the benchmark targets met on a controlled machine and the TSan gate stage (P5); Linux only so far |
| `process` | Experimental | imports std.json and std.secret, both experimental; Preview checklist (ADR 0074, amended for `env` and `env_secret`; ADR 0099 for `options`); Stable: a second target |
| `property` | Experimental | Imported only by property tests, which add it themselves (ADR 0101); an `import std.property` is refused |
| `secret` | Experimental | Preview checklist (ADR 0063) |
| `sql` | Experimental | Preview checklist (ADR 0083 Revision 4): `Sql`, `Value`, `SqlError`, `trusted`, `contains` and `retryable`, shared by every engine |
| `postgres` | Experimental | Preview checklist (ADR 0084 PG1): `connect` over libpq with verify-full TLS and SCRAM only; `exec`, `one`, `maybe`, `all`, `run` in text format; no transactions, pools or `table` records yet |
| `sqlite` | Experimental | Preview checklist (ADR 0045); Stable: a second target |
| `time` | Experimental | Preview checklist (ADR 0106): `Time` (the wall clock), `Instant` (the monotonic clock, sealed and opaque), `Duration`, RFC 3339 text both ways, UTC calendar fields, `sleep`; time zones other than UTC not yet; `Instant` is `sealed opaque`, Preview since ADR 0070 batch 4; Stable: a second target |
| `uuid` | Experimental | Preview checklist (ADR 0100 U1 to U4): `Uuid`, `nil`, `max`, every version (`v1`, `v3`, `v4`, `v5`, `v6`, `v7`, `v8`), the namespaces, `time_ms`, `time_v1`, `time_v6`, `time_v7`, `parse`, `parse_urn`, `parse_hex`, `from_bytes` and accessors; string literals read as `Uuid` when compiling; SQLite and PostgreSQL columns |
