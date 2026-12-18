# Permanent capability inventory

Initial inventory from README, principles, recent measurements and observed tests. D = documented, O = directly observed in supplied logs, R = research or audit required. These are evidence labels, not levels: each feature's level (Experimental, Preview, Stable) is in `docs/capabilities-v1.json` and [stability.md](stability.md), per ADR 0065. Never remove a row silently; record retirement and migration in an ADR.

| Capability | Evidence | Required regression coverage |
|---|---|---|
| Bindings, functions, control flow | D | positive and negative syntax/type tests |
| Checked integers, conversions, shifts | D | boundaries, overflow and failure order |
| Float arithmetic and rounding | D/O | NaN, infinities, signed zero, ties, conversion bounds |
| Records, named construction, spreading | D/O | equality, mutation isolation, field rejection |
| Positional record construction (Preview, ADR 0055, 0070) | O | Positive: tests/golden/record_constructor_contract.fc, crates/cli/tests/positional_records.rs. Negative: tests/golden/err_positional.fc. Boundary: tests/golden/positional_bounds.fc (defaults, sum variants) |
| Sum types and exhaustive matching | D | exhaustiveness, unreachable arms, guards |
| Optionals and typed errors | D | propagation, catch, source trace |
| Arrays and tuples | D | bounds, destructuring, alias isolation |
| Maps | D | collisions, ordering, mutation, iteration snapshots |
| UTF-8 and byte APIs | D | malformed bytes, slicing boundaries, search misses |
| Lambdas and collection pipelines | D | specialization, captures, differential tests |
| Generic functions and types (experimental, ADR 0058) | O | generics.fc, generic_types.fc, generic_module.fc; err_generics, err_generic_types, err_generic_recursion |
| Explicit type arguments (experimental, ADR 0058, ADR 0083 DB2) | O | sql_decoding.fc, err_type_args.fc; self-host parser type_args.frag |
| Interfaces (experimental) and shared function names (Preview, ADR 0058, 0070) | O | Positive: tests/golden/interfaces.fc, interface_module.fc. Negative: tests/golden/err_interfaces.fc, err_overloads.fc. Boundary: tests/golden/err_overload_export.fc (export rule) |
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
| `literal` types: std.sql's `Sql` from string literals without holes, `trusted(text, reason:)` (experimental, ADR 0062 slice 3) | O | literal.fc; err_literal; std_sqlite_cache |
| `without(…)`, `Encode` and `Decode` constraints given up outward, `Secret` declared with them and its compiler rules removed (experimental, ADR 0062 slice 2) | O | without.fc; err_without; err_auth |
| `writable:` refused with 403, `decode` with `viewer:`, `no-store` and `Vary` on guarded answers, `serve` refusing cookie-guarded unsafe routes outside `same_origin()` (experimental, ADR 0061 slice 4) | O | writable.fc; err_writable; std_http.rs |
| RC/COW and ownership transfer | D/R | aliasing, nested mutation, leaks, failure cleanup |
| `mut` parameters: `name: mut T`, the caller's `mut` variable changed in place, exclusive per call, refused for non-variables, captures, function values, older region variables and blocks (experimental, ADR 0073) | O | mut_params.fc; err_mut_params; err_mut_param_region; err_mut_param_syntax; err_mut_param_block |
| Regions: `region name { … }` freeing every value made in it when it ends, escapes refused when compiling, `.copy()` (Preview, ADR 0067 O5, 0070) | O | Positive: tests/golden/region.fc, crates/cli/tests/regions.rs, runtime/tests/test_main.c `test_regions`. Negative: tests/golden/err_region.fc. Boundary: tests/golden/region_growth.fc (chunk growth) |
| Owned blocks: `std.memory`'s `Block[T]`, `alloc`, `free`, `to_array`, each block used up exactly once on every path (experimental, ADR 0067 O6) | O | blocks.fc; blocks; block_bounds; err_block_linear; err_block_types; err_block_field; blocks.rs; runtime test_blocks |
| Record layouts: `layout(c)` and `layout(packed)` on records, `read_le`, `read_be`, `write_le`, `write_be`, `push_le`, `push_be` on `[byte]` and `Block[byte]`, `memory.size`, `fastc explain layout` (experimental, ADR 0069) | O | wav_header.fc; layouts; layout_bounds; err_layout; record_layouts.rs; resources.rs |
| Scalar print specialization | O | integer extremes, evaluation once, output/failure ordering |
| Semantic optimization and SIMD | R | independent oracle, portable fallback, failure equivalence |
| Managed frames and concurrency | R | races, cancellation, join, cleanup, bounded resources |
| Modules, interop, packaging | R | audit implementation and public contracts |
| Local modules for `run`, `check` and `build` (experimental, ADR 0041; module contract audit pending) | O | modules_qualified.fc, modlib/; golden_modules.rs, module_run.rs |
| Array slices and `append` (Preview, ADR 0049, 0070) | O | Positive: tests/golden/array_slices.fc, crates/cli/tests/resources.rs `slices_share_their_array`. Negative: tests/golden/err_array_slices.fc. Boundary: tests/golden/panic_slice.fc, crates/cli/tests/slice_panics.rs (every element kind, both profiles) |
| `xs.truncate(n)` (experimental, ADR 0075) | O | array_truncate.fc, err_array_truncate.fc |
| `xs.contains(x)`, `x in xs` on arrays (experimental, ADR 0090) | O | array_contains.fc, err_array_contains.fc |
| `xs.first()`, `xs.last()`, `xs.flatten()` (experimental, ADR 0108) | O | array_ends.fc, err_array_ends.fc |
| `xs.sort()`, `xs.sort(a..b)` in place (experimental, ADR 0110) | O | array_sort.fc, array_sort_random.fc, err_array_sort.fc, panic_sort_range.fc, panic_sort_nan.fc |
| `a.min(b)`, `a.max(b)` on numbers (experimental, ADR 0092) | O | min_max.fc, err_min_max.fc, panic_min_nan.fc |
| `wrapping_add`, `wrapping_sub`, `wrapping_mul`, `wrapping_neg` on `int` and the sized integers (experimental, ADR 0114) | O | Positive and boundary: tests/golden/int_wrapping.fc (both ends of every integer type, FNV-1a, SplitMix64, evaluation order). Negative: tests/golden/err_int_wrapping.fc |
| Values from `match` block arms (experimental, ADR 0075) | O | match_block_values.fc, err_match_block_values.fc, err_match_block_leak.fc; `match-values` in embedded_examples.rs |
| Byte literals and byte patterns (experimental, ADR 0082) | O | byte_literals.fc, err_byte_literals.fc, err_byte_types.fc; self-host lexer byte_*.fc, parser bytes.frag; `byte_scanner` recipe |
| `catch e { … }` block handlers (experimental, ADR 0082) | O | catch_blocks.fc, err_catch_blocks.fc, err_catch_map_block.fc, err_catch_arrow_block.fc, err_catch_block.fc; parser adr0082.frag |
| Jumps directly in `match` arms (experimental, ADR 0082) | O | arm_jumps.fc, match_arm_fail.fc, err_arm_jumps.fc; parser adr0082.frag |
| `sql { … }` blocks and typed rows (experimental, ADR 0083 DB1 and DB2) | O | sql_blocks.fc, sql_values.fc, sql_decoding.fc, sql_rows.fc, err_sql_blocks.fc, err_type_args.fc; sql_blocks.rs (allocations per query, and none per row in a `rows` loop); lexer `sql_block_head_rule`; self-host lexer sql_*.fc, parser sql.frag; fastc_data scan tests; `library_api` recipe |
| String views (Preview, ADR 0050, 0070) | O | Positive: tests/golden/string_views.fc, runtime/tests/test_main.c `test_string_views`. Negative: tests/golden/panic_slice_char.fc (not a character boundary). Boundary: tests/golden/panic_slice_range.fc |
| Function values (experimental, ADR 0008; exit benchmark has no script) | O | fn_values.fc, err_fn_values.fc, err_fn_self.fc |
| Failing function values (experimental, ADR 0054) | O | failing_fn_values.fc, err_failing_fn_values.fc, err_failing_fn_type.fc |
| Defaults, named arguments, `with` (Preview, ADR 0055, 0070); positional patterns and methods from a type's module (experimental) | O | Positive: tests/golden/ceremony.fc, methods_from_module.fc, examples/applications/todo_server.fc. Negative: tests/golden/err_ceremony.fc, err_ceremony_bounds.fc, err_sealed.fc (`with` on an opaque type). Boundary: tests/golden/ceremony_bounds.fc (a default evaluated per call), evaluation_order.fc |
| Tests and `assert`, `fastc test` (Preview, ADR 0052, 0070) | O | Positive: tests/golden/assert.fc, crates/cli/tests/testing.rs. Negative: tests/golden/err_assert.fc, err_test_names.fc. Boundary: crates/cli/tests/testing.rs `a_leak_fails_its_test_in_debug_mode`, timeouts and crashes |
| Packages: `new`, `add`, `sync`, `verify` (experimental, ADR 0051) | O | packages.rs |
| Databases, migrations and schema-checked statements (experimental, ADR 0083 DB3) | O | crates/cli/tests/databases.rs (the four DB3 acceptance cases, `fastc db`, `explain sql`); crates/data/tests/schema.rs (the closed-off schema database); shape and feature unit tests in fastc_data; err_sql_blocks.fc |
| `predicate` declarations and `@{…}` splices (experimental, ADR 0083 DB4) | O | sql_predicates.fc, err_sql_predicates.fc, err_sql_predicate_syntax.fc; crates/cli/tests/databases.rs (columns resolved where spliced); self-host lexer sql_predicates.fc, parser files.frag |
| `transaction` blocks (experimental, ADR 0083 DB5; PostgreSQL and the Revision 2 forms, ADR 0084 PG3a) | O | sql_transactions.fc, err_sql_transactions.fc; self-host parser transactions.frag; crates/cli/tests/postgres.rs (isolation levels, write skew, CommitUnknown, row locks, limits); crates/cli/tests/databases.rs (SQLite `lock_timeout`) |
| `table` records and key operations (experimental, ADR 0083 DB6) | O | crates/cli/tests/table_records.rs (key operations, two concurrent field updates surviving, the key evaluated first, transactions, `explain sql`, refused declarations and calls); self-host parser tables.frag; VS Code tables.test.js |
| std.sqlite (experimental, ADR 0045) | O | std_sqlite.fc, std_sqlite_cache.fc |
| std.uuid (experimental, ADR 0100 U1 to U4): `Uuid`, `nil`, `max`, `v1`, `v3`, `v4`, `v5`, `v6`, `v7`, `v8`, namespaces, `time_ms`, `time_v1`/`time_v6`/`time_v7`, `parse`, `parse_urn`, `parse_hex`, `from_bytes`, accessors, order, JSON, literals read when compiling (U3), SQLite and PostgreSQL columns and `table` keys (U4) | O | crates/cli/tests/uuid_data.rs and postgres.rs (round trips, v7 order, refusals); crates/cli/tests/uuid.rs (literals and their refusals, RFC 9562 Appendix A and B examples of every version, MD5 and SHA-1 vectors, 10 million `v7` in order, the v7 state with a clock set back and after `fork` in tests/uuid/v7_state.c, each refused form, JSON both ways) |
| std.math (experimental, ADR 0114): `pi`, `tau`, `e`, `inf`, `nan`, `is_nan`, `is_inf`, `is_finite`, `sqrt`, `cbrt`, `exp`, `exp2`, `ln`, `log2`, `log10`, `pow`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`, `tanh`, `hypot`, `fma`, `copysign`, `abs`, `floor`, `ceil`, `round`, `trunc` | O | tests/golden/std_math.fc (special values of C's Annex F printed exactly, the exact functions, identities within a tolerance, debug and release alike); tests/golden/err_std_math.fc (an `int` argument, arity, a constant without `()`, `math.log`, a function without its import) |
| std.time (experimental, ADR 0106): `now`, `monotonic`, `elapsed`, `since`, `remaining`, `sleep`, `Duration` constructors, conversions and `text`, `rfc3339`, `parse`, `utc`, `from_utc`, `weekday` | O | tests/golden/std_time.fc (RFC 3339 section 5.8 examples, both ends of the range, every refusal, durations' text, a measured sleep); tests/golden/err_std_time.fc (an `Instant` read, made, encoded or logged is refused); crates/cli/tests/time.rs (5,012 seeded times against GNU `date`, 2,000 offsets, `now()` against the system clock) |
| std.postgres (experimental, ADR 0084 PG1): `connect` with verify-full TLS and SCRAM only, `exec`, `one`, `maybe`, `all`, `run` | O | crates/cli/tests/postgres.rs (a private PostgreSQL server) |
| std.net (Preview, ADR 0044, 0070; Linux) | O | Positive: tests/golden/std_net.fc. Negative: tests/golden/std_net.fc (`Refused`, `BadAddress`, `AddressInUse`), panic_net_read.fc, panic_net_wait.fc. Boundary: crates/cli/tests/std_net.rs (descriptors closed, `TooManyFiles`) |
| std.fs and std.process (experimental, ADR 0074; paths ADR 0094) | O | std_files.rs; `line-count` in embedded_examples.rs |
| std.http's server and workers (experimental, ADRs 0046, 0048) | O | std_http.rs, std_http_workers.rs |
| CLI, formatter, JSON diagnostics | D | token preservation, diagnostics, invocation |
| Native runtime and sanitizer modes | D | GCC/Clang, ASan/UBSan, tracker |
| Production/research isolation | D | production_policy integration tests |

For each feature audit, add exact fixture paths, accepted ADR, API signatures, first supported revision and last verified revision. Unknown historical coverage stays unknown. Maintain an API inventory for builtin receiver types, arguments, return types, effects and failures; compare against compiler documentation output and add semantic tests. A complete historical audit remains open.
| `borrow` parameters (Preview, ADR 0067 O2b, 0070) | O | Positive: tests/golden/borrow.fc (`stepped` through a function value, `borrow` as a name), borrow_loops.fc, crates/cli/tests/borrow_parameters.rs. Negative: tests/golden/err_borrow.fc, err_borrow_positions.fc, err_borrow_mut.fc. Boundary: tests/golden/err_borrow_copied.fc |
| `without(…)` constraints (Preview, ADR 0062, 0063, 0070) | O | Positive: tests/golden/without.fc. Negative: tests/golden/err_without.fc, err_log.fc. Boundary: tests/golden/err_auth.fc (`Secret`'s constraints) |
| Commands `version`, `capabilities`, `check-buffer` (Preview, ADR 0070 section 4) | O | Positive: crates/cli/tests/version.rs, crates/cli/tests/editor_buffer.rs, crates/cli/src/info_cli.rs tests. Negative: extra arguments (exit 2) in each. Boundary: crates/cli/src/editor_cli.rs `buffer_input_is_bounded_and_utf8` (8 MiB, UTF-8) |
| Evaluation order (Preview, language spec) | O | tests/golden/evaluation_order.fc |
