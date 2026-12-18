# ADR 0078: Strings written into the buffer that holds them

- **Status:** Accepted and implemented 2026-12-14.
- **Date:** 2026-12-14
- **Builds on:** ADR 0010 (strings), ADR 0056 (std.json conversions the
  compiler writes), ADR 0077 (direct decoding).

## Context

Every interpolation builds its text in an `FcBuf` and then copies it
into a new string. When a hole is itself a call that returns an
interpolation, that inner string is built, copied into the outer buffer
and freed. std.json's `encode` is exactly this shape, nested as deep as
the value:
- a record's encoding is one interpolation whose holes encode its fields;
- an array's encoding pushes each item's encoding onto a string.

On `bench/json`, encoding 20,000 orders made 428,000 allocations, about
21 per order, nearly all of them strings that were copied once and freed.

## Decision

1. **A second C function for writers.** A function qualifies when its
   result is a string, nothing in it returns early, and it is one of:
   - one whose last statement returns an interpolation, or a call to
     another such function;
   - one that starts with `mut out = text`, only ever pushes onto `out`,
     and ends by returning `out` (an accumulator).

   It also gets `name__into(FcBuf *out, params…)`, which evaluates the
   same expressions in the same order and appends the text to `out`
   (`crates/emit_c/src/writer.rs`). Its value is NULL, and it fails
   exactly as the function does.

2. **Where it is used.** When a call to such a function is a hole of an
   interpolation, an argument of `print`, or a string pushed onto an
   accumulator's `out`, without a format spec, the caller passes its own
   buffer to the `__into` version. A writer forwarding to another writer
   passes the buffer on. Only these positions change, and only calls
   whose value would otherwise be copied straight in.

3. **Failure.** If an `__into` call fails, the part it wrote stays in the
   caller's buffer. The caller's `?` then fails too, and its buffer is
   dropped (the leak fix in ADR 0077 registers interpolation and `print`
   buffers for cleanup), so nothing is written and nothing leaks.
   `std.log`'s fixed buffer is never passed down, so a failure can't
   leave a partial event in it.

4. **No syntax, no new types.** Nothing changes in the language. The
   only change to std is that `quote` and `optional_json` were rewritten
   with one exit, so they qualify. Both give the same text as before.
   Programs compiled as several partitions (a research build option)
   don't use `__into`, since its prototypes aren't shared across units.

5. **Scans 16 bytes at a time.** std.json's `quote`, the parser's
   `string` and the direct decoder's key reader find the next byte a
   JSON string escapes (`"`, `\` or a control character) with
   `fc_str_json_plain_end`. It uses SSE2 on x86-64 and NEON on ARM, and a
   byte loop elsewhere, and with `-DFC_JSON_SCALAR`, which the runtime
   tests also run. std.json reaches it through a private `plain_end`
   function, which the checker lowers to an internal string operation
   that no method name reaches.

## Verification

- Golden tests: `tests/golden/writers.fc` checks nested writers,
  accumulators, forwarding, failure partway through, `print`, and a
  hole with a format spec, which isn't fused. It gives the same output
  as the compiler from before this change, and its debug build reports
  no leaks. `interp_exit.fc` covers failing holes. All golden tests
  pass, in debug builds too.
- `tests/fuzz/json_decode.py` prints every decoded value with `encode`,
  so it covers encoding as well. 240,000 cases matched the previous
  compiler with this change, 40,000 of them in sanitized debug builds.
- The runtime test compares the vector scan with the byte loop at every
  offset of 4,000 random strings of up to 80 bytes, and also runs the
  whole suite built with `-DFC_JSON_SCALAR`. The NEON loop compiles for
  aarch64 (`clang --target=aarch64-linux-gnu`); it had not been run
  when this was written, for want of an ARM machine. Since 2026-12-18 the
  runtime suites, NEON paths included, run on AArch64 in CI
  (`.github/workflows/aarch64.yml`); the loop is not benchmarked there.

## Consequences

Measured on `bench/json` (20,000 orders, 5 runs each):

| | encode ms | encode allocations | encode instructions (2,000 orders) |
|---|---:|---:|---:|
| before (float formatting only, 54c4e47) | 25.7 | 428,575 | |
| writers | 11.7 | 61,909 | |
| writers and vector scans | 12.0 | 61,909 | 15.3M |
| Go encoding/json, same run | 18.7 | | 19.2M |
| Rust serde_json, same run | 5.0 | | 7.5M |

- The strings in that workload are short, so the vector scan changes
  nothing measurable there.
- On `bench/json/long_text.fc` (2,000 documents with 2.4 KB bodies,
  encoded and decoded 20 times), the SSE2 build takes 0.056-0.082 s and
  the byte-loop build 0.172-0.186 s, with the same output.
- Any program gains where it nests string-building functions, not
  only std.json.
- What remains of encode's cost: the 3 allocations per order left are
  string slices (views under 64 bytes are copied, ADR 0050) and the
  final string. serde writes into one `Vec<u8>` with no reference counts
  at all.

## Amendment, same day: accumulators write through `__into`, and buffers become strings

The last point above was wrong. A callgrind profile showed the 3
allocations per order came from the top-level `array_json`: its plain
version kept `out` as a string, called each order's plain `encode`, which
built its own buffer and copied it into a new string, then pushed that
onto `out`. Only `__into` versions passed the buffer down.

1. **An accumulator's plain version is its `__into` version writing
   into a buffer of its own** (`writer::wraps`, `Gen::wrapper`): it makes
   an `FcBuf`, calls `name__into`, and returns `fc_buf_finish`, or drops
   the buffer and returns the error. Every accumulator now gets an
   `__into` version, wherever it is called. Functions the semantic passes
   rewrite (any region other than `Original`) keep their plain version.
   Parameters pass straight through, so ownership is unchanged.
2. **A finished buffer becomes the string.** A heap buffer's block is laid
   out as a string's: room for the `FcStr` header, the bytes, and one byte
   for the NUL. `fc_buf_finish` fills in the header and shrinks the block
   to the length, instead of copying the text into a new string. Without
   this, a 5.26 MB document was held twice at the end, as an 8 MiB buffer
   and its copy, and encode's peak RSS rose from 22.9 to 28.9 MiB. With
   it, the peak is 22.8 MiB.
3. **Appending inline.** `fc_buf_add` is an inline function in `rt.h`
   whose fast path is a `memcpy` when the bytes fit, which the C compiler
   expands for the literal pieces of an interpolation. Growing, fixed
   buffers and overflow go to `fc_buf_add_slow`.

`tests/golden/writers.fc` adds an accumulator's result stored in a
variable, and results of 1.6 MB and 3.2 MB, whose blocks shrink across
and above malloc's 2 MiB limit. Its output is the same under the
compiler from before ADR 0077 (1b90af0), this one, and this one's debug
build. One encode on `bench/json` went from 15.3M to 7.2M instructions,
and allocations from 61,909 to 21,909. In one `run.py` run in a slower
container, encode took 8.79 ms, against 7.55 ms for serde_json and
33.82 ms for Go.

## Amendment, at the merge with main: `mut` arguments (ADR 0073)

Main added `mut` parameters while this ADR's work was on another branch.
A plain call passes a `mut` argument by address, and holds each earlier
argument in a temporary when a later one changes state, so arguments
read left to right. A call written into a buffer through its `__into`
version evaluated its arguments on its own and did neither:
`pair(ys.count(), grow(ys))` read `ys.count()` after `grow` changed it
(main's `tests/golden/mut_params_order.fc` failed), and a writer taking
a `mut` argument was handed the value instead of its address. Both
calls now build their arguments with one function, `Gen::call_args`.
An `__into` version's own `mut` parameters were already right: its
signature is the plain signature with the buffer in front, and the
plain version passes its pointer through.

`tests/golden/mut_writers.fc` covers writer calls whose later arguments
change state, in plain calls, interpolations and `print`, and writers
taking `mut` parameters in both the interpolation and accumulating
forms. Its output is identical under main's compiler (0f5aebe,
which has `mut` parameters and no `__into` versions), this
one and this one's debug build. Without the fix it fails to compile.
