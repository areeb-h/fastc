# ADR 0070: Strings written into the buffer that holds them

- **Status:** Accepted and implemented 2026-12-14.
- **Date:** 2026-12-14
- **Builds on:** ADR 0010 (strings), ADR 0056 (std.json conversions the
  compiler writes), ADR 0069 (direct decoding).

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
   dropped (the leak fix in ADR 0069 registers interpolation and `print`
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
  aarch64 (`clang --target=aarch64-linux-gnu`) but has not been run: no
  ARM machine was available.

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
