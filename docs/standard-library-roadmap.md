# Standard library and agent-native expansion roadmap

Status: proposed; accepted ADRs govern semantics. Added 2026-12-10.
This is a parallel workstream, not a replacement for concurrency, optimization,
modules, packaging or the HTTP/JSON/SQLite application exit gate.

## Baseline and design

At 72169ac the owner reported 51 checker and 34 CLI tests passing, one ignored.
Core strings, bytes, arrays, maps, numeric conversions, abs, sqrt and sum exist.
Map signature discovery shares checker resolution; other signatures remain partial.
Experimental native I/O and continuation research are not stable library APIs.

Keep fundamental operations intrinsic only when justified; put everyday facilities
in std modules and specialized integrations in official packages. Prefer typed
failures, explicit mutation/effects, bounded resource use, deterministic semantics,
portable implementations and no mandatory runtime overhead for unused modules.
Names below are candidates, not accepted syntax or promises of implementation.

## Milestones and acceptance

| ID | Scope | Exit evidence |
|---|---|---|
| SL0 | API inventory, naming, effects, signature registry | Checker-backed discovery, coverage tests, ADRs for new semantics |
| SL1 | Math and numeric operations | Boundary/domain/overflow tests, independent numeric oracle, native parity |
| SL2 | Text and Unicode | UTF-8, normalization and grapheme conformance, malformed input and allocation tests |
| SL3 | Collections and sets | Ordering, alias/COW, failure-order and differential tests; fusion benchmarks |
| SL4 | JSON and serialization | Typed and dynamic round trips, malformed-input oracle, depth/size limits |
| SL5 | Bytes and encodings | RFC vectors, invalid inputs, bounded streaming and round trips |
| SL6 | Files, paths, I/O, environment and process | Typed OS errors, partial I/O, cleanup, path and descriptor security |
| SL7 | Time, dates and randomness | Monotonic/wall clock distinction, timezone/DST tests, deterministic seeded RNG |
| SL8 | Networking, HTTP, TLS and crypto | Protocol conformance, timeouts, cancellation, backpressure, audited dependencies |
| SL9 | Testing, logging, CLI and observability | Test discovery, structured output, deterministic fixtures, secret redaction; `std.log` slices 1 to 5 implemented (experimental) per [ADR 0063](adr/0063-logging.md) |
| SL10 | Decimal, statistics, compression | Exact decimal rounding/overflow, numerical oracles, decompression limits |
| SL11 | Official integrations and application | SQLite/PostgreSQL, package provenance, real HTTP JSON SQLite service |
| SL12 | Agent and ecosystem acceptance | Verified examples, semantic queries, repair safety and matched agent benchmarks |

SL6–SL8 (files, process, clocks, entropy, sockets, DNS, TLS, the HTTP client)
and SL11 (PostgreSQL and the other official integrations) are the one
milestone for those capabilities. The proposed distributed infrastructure
stages DI2 and DI10 in [the roadmap](roadmap.md) build on them and are
accepted against their exits, without repeating the work.

## Detailed backlog

### SL1 — Math
Experimental since 2026-12-18 ([ADR 0115](adr/0115-std-math-and-wrapping-arithmetic.md)):
`std.math` (pi, tau, e, inf, nan, is_nan, is_finite, is_inf, sqrt, cbrt,
exp, exp2, ln for log, log2, log10, pow, hypot, fma, copysign, the
trigonometric and hyperbolic functions, and the rounding functions) and
wrapping `int` arithmetic; `min` and `max` are methods (ADR 0092).
Still candidates: clamp, log1p, expm1; gcd, lcm, isqrt, an integer pow;
checked and saturating arithmetic; popcount, leading/trailing zeros,
rotations. Specify integer overflow, float domains, rounding,
NaN and signed-zero behavior before optimization. Constant folding and SIMD
must preserve the accepted numeric contract.

### SL2 — Text
is_empty, is_blank, is_numeric, is_alpha, pad_start, pad_end, center,
capitalize, count_occurrences, find_all, replace_first, replace_last,
reverse, split_n, split_last, normalize, casefold, graphemes,
equals_ignore_case, compare, HTML/URL/JSON escaping, regex search/capture/replace
([ADR 0047](adr/0047-std-regex.md), proposed: linear-time `std.regex`).
Distinguish byte offsets, Unicode scalar values and grapheme clusters; test
Arabic and Dhivehi. Define Unicode version and locale behavior.

### SL3 — Collections
first, last, get, skip, slice, flat_map, flatten, zip, scan, sort, reverse,
sorted_by, min, max, mean, product, count_if, group_by, count_by, partition,
unique, unique_by, chunks, windows, insert, remove_at, clear, extend,
contains, position, binary_search; map get_or_insert, merge, update, clear,
map_values; sets with union, intersection, difference.
Specify stable ordering, empty inputs, bounds, mutation and alias semantics.
Avoid intermediate allocations only when proven equivalent.

### SL4 — Structured data
std.json: typed encode/decode, dynamic values, nested records/arrays/maps/
optionals, compact and pretty output, streaming, precise error offsets and
field paths, explicit unknown/missing/duplicate field policy, depth and
allocation limits. Prefer compiler-generated serializers over runtime reflection.
Extend shared infrastructure to CSV, TOML, YAML, MessagePack and CBOR only
after JSON validation; define each format's independent security limits.

### SL5–SL7 — Data and system foundations
std.bytes, std.encoding (hex, Base64, UTF-8), std.unicode, std.regex;
std.fs (read/write/copy/delete/list), std.path (join/normalize/extension/name),
std.io (stdin/stdout/buffered streams), std.env (variables/arguments),
std.process (subprocess lifecycle); std.time (implemented, experimental,
[ADR 0106](adr/0106-std-time.md): the wall clock, a monotonic clock,
durations, RFC 3339 and UTC calendar fields), std.timezone (zones and
daylight saving time, open) and calendar arithmetic beyond UTC fields;
std.random (seeded and secure sources), std.uuid. Preserve existing native
ABI trust boundaries; atomic replacement is not durability.

### SL8–SL11 — Application and specialized infrastructure
std.net, std.http (client/server), std.url, std.dns, std.tls,
std.crypto, std.hash, std.secure (SHA-256, HMAC, authenticated encryption);
use audited crypto/TLS, never bespoke primitives. Integrate std.task,
std.channel, std.sync, std.atomic with existing concurrency milestones;
no stable suspension claims before production validation.
std.test, std.log, std.trace, std.cli, std.bench;
std.decimal (exact financial arithmetic; proposed as a built-in `decimal[P, S]` in [ADR 0086](adr/0086-decimal.md)), statistics (mean, median,
variance, stddev, percentile), std.compress (gzip, zstd, deflate).
SQLite ships as `std.sqlite` ([ADR 0043](adr/0043-std-modules.md)),
linked only when imported. PostgreSQL, image processing and AI integrations
belong in packages, not mandatory core runtime dependencies.

### Web libraries: audit and order (2026-12-14)

Goal: an application gets Fastc's optimizations by importing composable,
independently tested std modules, not a framework or new syntax. Before
anything was added, the proposed modules were checked against what std
already has:

| Proposed | Already in std | Decision |
|---|---|---|
| std.http | typed routes checked by the compiler, guards, `allow`, `same_origin`, CORS, RFC 9457 `problem`, cookies with safe defaults, ranges, OpenAPI, pre-forked workers | extend: HTML forms (`form`, `form_for`, `FormError`) done |
| std.json | compiler-written `encode`/`decode` per type, `encode_only`, viewer rules, a 512-deep nesting limit | extend: `decode_form` reuses the typed decoders for forms (done); measure the encoder and parser before tuning them |
| std.validate | `sealed json(check: valid)` runs on every decode; `writable:` rules | none needed: forms use the same checks |
| std.auth / std.session | `token`, `sign`/`unsign` with purposes and key rotation, Argon2id passwords, `Secret` | extend: std.action tokens are built on `sign` (done); a session store waits for state tier 3 (ADR 0076 section 7) |
| std.db | std.sqlite: `Sql` literals (no injection by construction), prepared-statement cache | extend: `transaction`, `claim` (done); PostgreSQL stays a package. Proposed 2026-12-14: [ADR 0083](adr/0083-native-data.md) `sql { … }` blocks, typed rows and schema checking, with PostgreSQL as the production target in [ADR 0084](adr/0084-postgresql.md) (the official `postgres` package) |
| std.html | escaped builder, view runtime, `LocalUrl` | extend: `hidden_field` (done); region-backed rendering next, measured |
| std.router | std.http's route table | none: routing is std.http's |
| std.cache, std.stream, std.ws, std.assets, std.compress, std.image | none (`fastc ui assets` hashes and lists assets) | later, each with its own ADR and measurements; image processing stays a package. [ADR 0109](adr/0109-resource-aware-computing.md) (proposed) gives streams one contract, std functions taken by `for`, before any std.stream module |

Order from here: measure std.http and std.json against the current
benchmarks (performance claims only with measurements); region-backed
std.html rendering; a session store; then cache, streaming and
compression.

## Agent-native contract (cross-cutting, SL0–SL12)

Every API should expose its receiver, parameter/return types, typed failures,
mutation, allocation, suspension and I/O effects; complexity only where
supported by a documented guarantee. Derive metadata from shared compiler
definitions wherever possible. Verify examples by checking and executing them.
Extend offline agent reference, capabilities, docs, symbols and revision-aware
context; add source scope mapping, safe verified repair, project scaffolding
and language server integration. Never apply edits based solely on a
non-cryptographic fingerprint. Benchmark first-attempt compilation, repair
iterations, token use, latency and task success against matched languages.

## Execution order and release gates

Start SL0 and SL1, then SL2/SL3 and SL4 in coherent batches. Native I/O,
module/package identity and concurrency continue on their existing dependency
tracks; SL6/SL8 production integration depends on those contracts.
Use ADRs before new semantics, checker/emitter/runtime parity, canonical/auto
differential tests, GCC/Clang, sanitizer and resource-limit checks. Record
allocation, RSS, latency, CPU and binary size where relevant. Preserve existing
tests and distinguish pushed, locally validated, and release-certified states.
A target of roughly 200–300 useful operations is a planning hypothesis, not
a quota or a claim of current functionality.

## Mandatory language change completion rule

Every language or public API change must update affected tooling, examples and agent-facing interfaces in the same change batch. Follow the [language change completion contract](language-change-contract.md). Record validation and justify unaffected surfaces before marking a milestone complete.

### Documentation integrity gate

Every change requires a repository-wide search for affected documentation claims,
including README, references, ADRs, research, benchmarks, examples, editor and
agent documentation. Correct stale claims in the same batch, label historical
evidence and distinguish planned from validated features. Follow the mandatory
repository-wide documentation integrity section of the language change contract.

### SL0 implementation checkpoint

Owner validation at 8119ec7: 51 checker and 36 CLI tests passed, one ignored. Shared numeric, map and non-mutating text signature discovery is implemented. Semantic parameter labels are being added; mutation, higher-order methods and typed UTF-8 decoding coverage remain pending. Repository-wide documentation audit and automated drift checks remain open.

SL0.3a owner validation at e21611a: 37 CLI tests passed, one ignored. SL0.3b begins shared push/pop signature discovery; validation pending. No source syntax changes; editor grammar, formatter and existing runnable examples are unaffected. New checker fixtures cover mutable calls. Full documentation audit remains open.

SL0.3b owner validation at 91bc680: 51 checker and 38 CLI tests passed, one ignored. SL0.3c adds symbolic higher-order signatures with shared operation dispatch and 28 checker example cases. Validation pending; no source grammar or runtime change. Full documentation audit remains open.

SL0.3c owner validation at 015058c: 51 checker and 39 CLI tests passed, one ignored. SL0.3d adds take and typed UTF-8 signature projections and registry coverage assertions for all five supported array receiver queries. Validation pending; full documentation audit remains open. No source syntax or runtime changes, so editor and formatter are unaffected.

SL1.1 (implementation pending validation): float methods `round`, `floor`, `ceil`, `trunc` return float; round ties away from zero, floor toward negative infinity, ceil toward positive infinity, trunc toward zero. Native C math lowering; no new heap allocation. Discover with `fastc docs float --json --signatures`; runnable example `fastc examples rounding`. No syntax change, editor grammar and formatter unaffected. Repository-wide claim audit and performance validation pending.
