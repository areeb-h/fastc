# Permanent capability inventory

Initial inventory from README, principles, recent measurements and observed tests. D = documented, O = directly observed in supplied logs, R = research or audit required. These are evidence labels, not levels: each feature's level (Experimental, Preview, Stable) is in `docs/capabilities-v1.json` and [stability.md](stability.md), per ADR 0065. Never remove a row silently; record retirement and migration in an ADR.

| Capability | Evidence | Required regression coverage |
|---|---|---|
| Bindings, functions, control flow | D | positive and negative syntax/type tests |
| Checked integers, conversions, shifts | D | boundaries, overflow and failure order |
| Float arithmetic and rounding | D/O | NaN, infinities, signed zero, ties, conversion bounds |
| Records, named construction, spreading | D/O | equality, mutation isolation, field rejection |
| Positional record construction (experimental, ADR 0065: rejection audit pending) | O | record_constructor_contract.fc; positional_records.rs; arity/type rejection pending |
| Sum types and exhaustive matching | D | exhaustiveness, unreachable arms, guards |
| Optionals and typed errors | D | propagation, catch, source trace |
| Arrays and tuples | D | bounds, destructuring, alias isolation |
| Maps | D | collisions, ordering, mutation, iteration snapshots |
| UTF-8 and byte APIs | D | malformed bytes, slicing boundaries, search misses |
| Lambdas and collection pipelines | D | specialization, captures, differential tests |
| Generic functions and types (experimental, ADR 0058) | O | generics.fc, generic_types.fc, generic_module.fc; err_generics, err_generic_types, err_generic_recursion |
| Explicit type arguments (experimental, ADR 0058, ADR 0083 DB2) | O | sql_decoding.fc, err_type_args.fc; self-host parser type_args.frag |
| Interfaces and shared function names (experimental, ADR 0058) | O | interfaces.fc, interface_module.fc; err_interfaces, err_overloads, err_overload_export |
| Error sets as type parameters (experimental, ADR 0058) | O | error_sets.fc; err_error_sets |
| Views: spreading across record types and `json(…)` options (experimental, ADR 0060 steps 1–2) | O | views.fc; err_views |
| JSON for data types: `std.json` encode and decode (experimental, ADR 0056 slice 1) | O | json.fc, std_json_fuzz.fc, failing_field.fc; err_json |
| Routes checked against handlers, responses and browser protections (experimental, ADR 0057, slices 1 to 3) | O | routes.fc, http_responses.fc; err_routes, err_route_clash, err_http_responses |
| Typed JSON body parameters and data-returning handlers (experimental, ADR 0057 R2, ADR 0060 step 4) | O | bodies.fc; err_routes |
| Sparse fieldsets, `json(status, value, only: fields)` (experimental, ADR 0060 step 3) | O | sparse_fields.fc |
| OpenAPI 3.1 from served routes, `openapi(routes)` and `fastc docs --openapi`, written when compiled from the compiler's API model without running the program; formats and versions in `capabilities-v1.json` (experimental, ADR 0060 step 5, ADR 0062 slice 5) | O | openapi.fc; err_openapi; std_http docs_openapi test; openapi.rs capabilities test |
| std.crypto: SHA-256, HMAC-SHA256, BLAKE2b, Argon2id, random bytes, constant-time comparison (experimental, ADR 0061 slice 1) | O | crypto.fc |
| std.auth: tokens, signed values, Argon2id passwords, `Secret[T]` (experimental, ADR 0061 slice 1); purposes, key rotation, bounded verification, hashlib differential tests (hardening) | O | auth.fc, std_auth_fuzz.fc; err_auth; scripts/test-crypto-diff.py |
| Guards checked like handlers, `Bearer`, `AuthError` answered 401/403, `allow`, OpenAPI security (experimental, ADR 0061 slice 2) | O | guards.fc; err_guards |
| Field rules: `visible:` with `viewer:`, `only:` hiding refused fields, data handlers sending with their state, OpenAPI `x-visible` (experimental, ADR 0061 slice 3) | O | visible.fc; err_visible |
| `sealed` and `opaque` types, `json(check:)` for decoding a sealed one, std.auth's `Secret` made `opaque` (experimental, ADR 0062 slice 1) | O | sealed.fc; err_sealed; err_auth |
| Credentials as `Secret` from the moment they're read: `Bearer(token: Secret[str])` and `Cookie(value: Secret[str])`, `sealed`; `Secret` moved to `std.secret` (experimental, ADR 0063 slice 2) | O | guards.fc, routes.fc, writable.fc; err_guards; std_http |
| Request context under `serve(routes, …)`: `request_id`, W3C `traceparent` trace and span IDs and the route pattern on every line, the `http.request` access log, request IDs in problem responses, panic events (experimental, ADR 0063 slice 3) | O | std_log |
| std.log: levels, constant templates whose holes are `Log` fields, `event:` and per-event schemas, `without(Log)` and `without(Show)`, `panic` holes needing `Log`, JSON and text lines on stderr, `FASTC_LOG` (experimental, ADR 0063 slice 1) | O | err_log, err_without; std_log |
| std.log tooling: `fastc build --log level` and `[log] remove_below` leave calls below the level out after checking them; `fastc.toml`'s `[log]` sets `level`, `format` and limits, overridden by the environment; `fastc docs --logs` (`fastc.log-catalog/1`) and `--check-index`, from checking alone; workers write whole lines (at most `PIPE_BUF` per write to a pipe) and write their queue and dropped count when stopped by SIGTERM (experimental, ADR 0063 slice 4) | O | log_tooling, std_log_workers |
| std.log resources: no allocation per enabled event (allocator calls counted), limits from `FASTC_LOG_BUFFER`, `FASTC_LOG_MAX_EVENT` and `FASTC_LOG_MAX_FIELD`, a queue per worker written when it idles, pipes polled and lines dropped whole with a `dropped` count; the access log's throughput cost measured by `bench/http/log_overhead.sh` (experimental, ADR 0063 slice 5) | O | std_log; gate `log_cost` |
| std's compiler-known declarations marked `builtin fn`, `builtin type` and `= builtin`, resolved through one typed registry; qualified `http.get(…)` routes checked (experimental, ADR 0062 slice 4) | O | std_qualified.fc; err_builtin; builtins.rs unit test |
| `literal` types: std.sqlite's `Sql` from string literals without holes, `trusted(text, reason:)` (experimental, ADR 0062 slice 3) | O | literal.fc; err_literal; std_sqlite_cache |
| `without(…)`, `Encode` and `Decode` constraints given up outward, `Secret` declared with them and its compiler rules removed (experimental, ADR 0062 slice 2) | O | without.fc; err_without; err_auth |
| `writable:` refused with 403, `decode` with `viewer:`, `no-store` and `Vary` on guarded answers, `serve` refusing cookie-guarded unsafe routes outside `same_origin()` (experimental, ADR 0061 slice 4) | O | writable.fc; err_writable; std_http.rs |
| RC/COW and ownership transfer | D/R | aliasing, nested mutation, leaks, failure cleanup |
| `mut` parameters: `name: mut T`, the caller's `mut` variable changed in place, exclusive per call, refused for non-variables, captures, function values, older region variables and blocks (experimental, ADR 0073) | O | mut_params.fc; err_mut_params; err_mut_param_region; err_mut_param_syntax; err_mut_param_block |
| Regions: `region name { … }` freeing every value made in it when it ends, escapes refused when compiling, `.copy()` (experimental, ADR 0067 O5) | O | region.fc; err_region; regions.rs; runtime test_regions |
| Owned blocks: `std.memory`'s `Block[T]`, `alloc`, `free`, `to_array`, each block used up exactly once on every path (experimental, ADR 0067 O6) | O | blocks.fc; blocks; block_bounds; err_block_linear; err_block_types; err_block_field; blocks.rs; runtime test_blocks |
| Record layouts: `layout(c)` and `layout(packed)` on records, `read_le`, `read_be`, `write_le`, `write_be`, `push_le`, `push_be` on `[byte]` and `Block[byte]`, `memory.size`, `fastc explain layout` (experimental, ADR 0069) | O | wav_header.fc; layouts; layout_bounds; err_layout; record_layouts.rs; resources.rs |
| Scalar print specialization | O | integer extremes, evaluation once, output/failure ordering |
| Semantic optimization and SIMD | R | independent oracle, portable fallback, failure equivalence |
| Managed frames and concurrency | R | races, cancellation, join, cleanup, bounded resources |
| Modules, interop, packaging | R | audit implementation and public contracts |
| Local modules for `run`, `check` and `build` (experimental, ADR 0041; module contract audit pending) | O | modules_qualified.fc, modlib/; golden_modules.rs, module_run.rs |
| Array slices and `append` (experimental, ADR 0049) | O | array_slices.fc, err_array_slices.fc, panic_slice.fc |
| `xs.truncate(n)` (experimental, ADR 0075) | O | array_truncate.fc, err_array_truncate.fc |
| `xs.contains(x)`, `x in xs` on arrays (experimental, ADR 0090) | O | array_contains.fc, err_array_contains.fc |
| `a.min(b)`, `a.max(b)` on numbers (experimental, ADR 0092) | O | min_max.fc, err_min_max.fc, panic_min_nan.fc |
| Values from `match` block arms (experimental, ADR 0075) | O | match_block_values.fc, err_match_block_values.fc, err_match_block_leak.fc; `match-values` in embedded_examples.rs |
| Byte literals and byte patterns (experimental, ADR 0082) | O | byte_literals.fc, err_byte_literals.fc, err_byte_types.fc; self-host lexer byte_*.fc, parser bytes.frag; `byte_scanner` recipe |
| `catch e { … }` block handlers (experimental, ADR 0082) | O | catch_blocks.fc, err_catch_blocks.fc, err_catch_map_block.fc, err_catch_arrow_block.fc, err_catch_block.fc; parser adr0082.frag |
| Jumps directly in `match` arms (experimental, ADR 0082) | O | arm_jumps.fc, match_arm_fail.fc, err_arm_jumps.fc; parser adr0082.frag |
| `sql { … }` blocks and typed rows (experimental, ADR 0083 DB1 and DB2) | O | sql_blocks.fc, sql_values.fc, sql_decoding.fc, sql_rows.fc, err_sql_blocks.fc, err_type_args.fc; sql_blocks.rs (allocations per query, and none per row in a `rows` loop); lexer `sql_block_head_rule`; self-host lexer sql_*.fc, parser sql.frag; fastc_data scan tests; `library_api` recipe |
| String views (experimental, ADR 0050) | O | string_views.fc; runtime test_string_views |
| Function values (experimental, ADR 0008; exit benchmark has no script) | O | fn_values.fc, err_fn_values.fc, err_fn_self.fc |
| Failing function values (experimental, ADR 0054) | O | failing_fn_values.fc, err_failing_fn_values.fc, err_failing_fn_type.fc |
| Defaults, named arguments, `with`, positional patterns, methods from a type's module (experimental, ADR 0055; exit check unmet) | O | ceremony.fc, err_ceremony.fc, methods_from_module.fc |
| Tests and `assert`, `fastc test` (experimental, ADR 0052) | O | assert.fc, err_assert.fc, err_test_names.fc; testing.rs |
| Packages: `new`, `add`, `sync`, `verify` (experimental, ADR 0051) | O | packages.rs |
| Databases, migrations and schema-checked statements (experimental, ADR 0083 DB3) | O | crates/cli/tests/databases.rs (the four DB3 acceptance cases, `fastc db`, `explain sql`); crates/data/tests/schema.rs (the closed-off schema database); shape and feature unit tests in fastc_data; err_sql_blocks.fc |
| `predicate` declarations and `@{…}` splices (experimental, ADR 0083 DB4) | O | sql_predicates.fc, err_sql_predicates.fc, err_sql_predicate_syntax.fc; crates/cli/tests/databases.rs (columns resolved where spliced); self-host lexer sql_predicates.fc, parser files.frag |
| `transaction` blocks (experimental, ADR 0083 DB5) | O | sql_transactions.fc, err_sql_transactions.fc; self-host parser transactions.frag |
| std.sqlite (experimental, ADR 0045) | O | std_sqlite.fc, std_sqlite_cache.fc |
| std.net (experimental, ADR 0044) | O | std_net.rs |
| std.fs and std.process (experimental, ADR 0074) | O | std_files.rs; `line-count` in embedded_examples.rs |
| std.http's server and workers (experimental, ADRs 0046, 0048) | O | std_http.rs, std_http_workers.rs |
| CLI, formatter, JSON diagnostics | D | token preservation, diagnostics, invocation |
| Native runtime and sanitizer modes | D | GCC/Clang, ASan/UBSan, tracker |
| Production/research isolation | D | production_policy integration tests |

For each feature audit, add exact fixture paths, accepted ADR, API signatures, first supported revision and last verified revision. Unknown historical coverage stays unknown. Maintain an API inventory for builtin receiver types, arguments, return types, effects and failures; compare against compiler documentation output and add semantic tests. A complete historical audit remains open.
