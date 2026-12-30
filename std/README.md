# Standard library sources

Modules shipped inside the compiler ([ADR 0043](../docs/adr/0043-std-modules.md)).
`import std.net` loads `net.fc` from here, embedded in the compiler at build
time and listed in `STD_SOURCES` (`crates/syntax/src/std_library.rs`). Each
module is added with its own ADR, and its C shim, if any, sits beside it
(`sqlite.c`) and is listed in `STD_SHIMS`. Shim functions are
`static inline __attribute__((unused))`: a program may use only part of a
module, and strict clang builds reject a function the header checks name
but nothing calls. Shims come before the runtime header in the generated
C; one that needs the runtime includes `"fastc/rt.h"` itself (`http.c`,
for the UTF-8 check `to_str` uses).

A declaration the compiler knows is marked `builtin fn` or `builtin type`
(written here, recognised there), or has the body `= builtin` (written
by the compiler for each type), and is listed once in
`crates/check/src/builtins.rs` with its parameter count ([ADR
0062](../docs/adr/0062-foundations.md) section 4). Renaming, adding or
removing a parameter of one changes the registry too; the unit test
`the_registry_and_std_agree` fails until both agree.

| Module | ADR | Status |
|---|---|---|
| `std.sql` | [0083](../docs/adr/0083-native-data.md) Revision 4 | experimental; what every engine shares: `Sql` (a `literal` type, ADR 0062, or `trusted(text, reason:)`), `Value`, `SqlError`, `contains`, `retryable` |
| `std.postgres` | [0084](../docs/adr/0084-postgresql.md) | experimental (PG1); runs std.sql's `Sql` on PostgreSQL through libpq, linked only when imported: verify-full TLS, SCRAM only, `insecure_local` for this machine |
| `std.sqlite` | [0045](../docs/adr/0045-std-sqlite.md) | experimental; runs std.sql's `Sql` on SQLite |
| `std.uuid` | [0100](../docs/adr/0100-std-uuid.md) | experimental (U1 to U4); `Uuid` held by value as 16 bytes, every RFC 9562 version (monotonic `v7`, `v1` and `v6` with a random multicast node, `v3` and `v5` by name, `v8`), canonical text in `print`, logs and JSON, strict `parse`, literals read when compiling, SQLite (16-byte BLOB) and PostgreSQL (`uuid`) columns |
| `std.math` | [0115](../docs/adr/0115-std-math-and-wrapping-arithmetic.md) | experimental; C's libm float functions (`sin`, `exp`, `ln`, `pow`, `atan2`, `hypot`, `fma`, …) under their C names, constants as functions (`pi()`, `e()`, `tau()`, `inf()`, `nan()`), `is_nan`, `is_inf`, `is_finite`; IEEE results (NaN, infinities) outside a domain, never a panic; accuracy is the C library's; `dot`, an exact dot product of `[i8]` and `[i16]` ([0134](../docs/adr/0134-math-dot.md)) |
| `std.time` | [0106](../docs/adr/0106-std-time.md) | experimental; `now()` (wall clock, `Time`), `monotonic()` and `elapsed` (`Instant`, sealed and opaque), `Duration` and its text, RFC 3339 `rfc3339()` and strict `parse`, UTC calendar fields (`utc`, `from_utc`, `weekday`), `sleep`; UTC only, no time zones yet |
| `std.net` | [0044](../docs/adr/0044-std-net.md) | Preview (ADR 0070); qualified on Linux only |
| `std.http` | [0046](../docs/adr/0046-std-http.md) | experimental; routes (0057), guards, `Bearer`, `AuthError`, `allow`, `writable:` bodies, `no-store` guarded answers and `serve`'s cookie check (0061) |
| `std.json` | [0056](../docs/adr/0056-typed-conversions.md) | experimental |
| `std.log` | [0063](../docs/adr/0063-logging.md) | experimental; slice 1: levels, checked templates, `event:` schemas, the `Log` constraint, JSON (`fastc.log/1`) and text lines on stderr, `FASTC_LOG`; under std.http's `serve(routes, …)`, request and trace IDs and the route on every line, an access log, request IDs in problems and panic events; slice 5: no allocation per enabled event, a bounded buffer per worker (`FASTC_LOG_BUFFER`, `FASTC_LOG_MAX_EVENT`, `FASTC_LOG_MAX_FIELD`), pipes that don't keep up lose whole lines, counted as `dropped`; slice 4: `fastc build --log`, the `[log]` table, `fastc docs --logs` and `--check-index` |
| `std.crypto` | [0061](../docs/adr/0061-authorization.md) | experimental; random bytes, constant-time comparison, SHA-256, HMAC-SHA256, BLAKE2b, Argon2id; written from the specifications, tested against published vectors, against Python's hashlib and against outputs recorded from the reference libargon2; independently reviewed by an agent, signed off by the owner (2026-12-18) |
| `std.auth` | [0061](../docs/adr/0061-authorization.md) | experimental; tokens, values signed for a purpose with saturating expiry and rotating keys (derived `Secret[[byte]]` subkeys), Argon2id passwords with bounded PHC parsing and verification, keys as `Secret` |
| `std.memory` | [0067](../docs/adr/0067-ownership-foundation.md) O6, [0069](../docs/adr/0069-record-layouts.md) | experimental; owned blocks, `Block[T]` with `alloc`, `free` and `to_array`, each block used up exactly once on every path, checked by the compiler; `size(T)`, a layout record's size in bytes |
| `std.fs` | [0074](../docs/adr/0074-std-fs-process.md), [0094](../docs/adr/0094-fs-paths.md) | Preview (ADR 0070), qualified on Linux; whole files read and written (`read`, `read_text`, `write`, `write_text`), what is at a path (`entry`, `link_entry`, `exists`) and its canonical form, errors carrying the path, one errno each; POSIX only |
| `std.process` | [0074](../docs/adr/0074-std-fs-process.md) | experimental; `args()`, the program's arguments, UTF-8 or a typed error; empty under `fastc test`; `env(name)` and `env_secret(name)` (wraps raw env bytes in `Secret` before UTF-8 decoding), environment variables, typed errors for a bad name or a value that isn't UTF-8; `options()` and `options_from(argv)` read them into a record, `--help` giving the text `usage[T](program)` makes from it ([0099](../docs/adr/0099-process-options.md)) |
| `std.par` | [0117](../docs/adr/0117-std-par.md) | experimental (P0, P1); `map`, `map_indexed`, `tabulate`, `sum`, `reduce`, `map_reduce` (each with `threads:`, all but `sum` with `chunk:`) over plain values on a pool of OS threads (`par.c`, `runtime/src/par.c`, linked only when imported), the same results, float bits and first failure at every thread count; work functions are checked worker-safe (no effects, no counted values); `FASTC_THREADS`; Linux only so far |
| `std.secret` | [0063](../docs/adr/0063-logging.md) | experimental; `Secret[T]` (`opaque without(Data, Eq, Hash, Log)`, ADR 0062 and 0063) and `reveal`, with compiler-enforced stack/frame/heap zeroization on drop, resize, COW, region exit and task cancellation, `assert` failure redaction, and no C shim so std.http holds `Bearer` and `Cookie` values in it without std.auth's cryptography |
