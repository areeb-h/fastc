# ADR 0077: Direct typed JSON decoding

- **Status:** Accepted and implemented 2026-12-14 for records, arrays,
  optionals, `int`, `float`, `bool` and `str`. Every other type is
  still read through the tree, inside the direct reader.
- **Date:** 2026-12-14
- **Builds on:** ADR 0060 (JSON shapes: `rename`, `skip`, `deny_unknown`,
  `omit_none`), ADR 0061 (`visible:` and `writable:` rules), ADR 0062
  (`check:` invariants), [the 2026-12-14 measurements](../performance/2026-12-14-std-http-json.md).

## Context

`json.decode` parsed text into a tree of `Node`s, then converted the tree
into the target type with `from_node`, which the compiler writes for each
type. Measured on `bench/json` (20,000 orders), building and freeing the
tree was most of the decode time: 970,000 allocations and 73 MB per
decode, against 323,000 values actually kept.

The compiler knows the target type, so it can read the text straight
into it, the way serde does with a generated `Deserialize`. The risk is
having two decoders that disagree: one accepts what the other refuses, or
they report different errors. Fastc's error contract (offset, message,
field), `check:` invariants, duplicate keys, `deny_unknown`, defaults and
`writable:` rules all have to stay exactly as they are.

## Decision

1. **Two paths, one specification.** `decode` first tries the direct
   path: `read_value[T]`, written by the compiler for each type
   (`crates/check/src/derive.rs`, `direct` and `direct_record`), from
   readers in `std/json.fc`. If it can't confirm a value, it gives up
   with a private `Miss`, and the general path (parse a tree, then
   `from_node`) runs on the whole text. The general path is the
   specification: it produces every error, and the direct path only
   ever returns values the general path would also return.

2. **Refuse rather than decide.** The direct path gives up on:
   - unknown keys (`deny_unknown` or not), keys with escapes, and
     duplicate keys (a bitmask of the fields seen, so records have at
     most 62 fields);
   - missing required fields, failed `check:`s, and malformed text;
   - numbers outside `int`, or `int` text with a fraction or exponent.

   The general path then reports the error, or accepts the value (an
   unknown key that isn't denied, an escaped key). Those inputs cost one
   extra pass. They are rare in API traffic, and each can move to the
   direct path later once a differential test covers it.

3. **The same grammar functions.** The direct readers call the same
   `number`, `whole`, `string` and `space` functions as the parser, and
   the same `to_int` and `to_float` conversions as `node_int` and
   `node_float`. Negative zero, rounding, overflow, surrogates and
   escapes follow automatically. Arrays and records check the same
   512-deep nesting limit as the parser.

4. **Types not read directly yet** (sum types, maps, tuples, fixed-width
   integers, `u64`, `[byte]`, records of more than 62 fields) are read by
   `read_tree`: the value's own subtree is parsed and converted with
   `from_node`. A field of one of these types doesn't send the whole
   document back to the general path.

5. **Viewer rules.** `decode(text, viewer: v)` takes the direct value
   when `refused_keys` for that viewer is empty. With no refusing rules,
   no key the client sent can be refused. Otherwise the general path
   decides which keys were set, as before. Requests to routes whose types
   have no `writable:` rules, and requests from viewers allowed every
   field, take the direct path.

6. **No new syntax, no new dependencies.** The readers are ordinary
   std.json functions. The compiler writes only `read_value`, as it
   already writes `from_node`, `encode` and `refused_keys`.

## Verification

- All golden tests pass unchanged, including the sanitized debug builds
  of `json_fast_paths`, `forms`, `bodies`, `writable` and `actions`.
- `tests/fuzz/json_decode.py` generates random documents for the types in
  `tests/fuzz/json_decode.fc`:
  - valid documents, and mutations of them: dropped, inserted and
    replaced characters, edge numbers, escaped, duplicated, unknown and
    missing keys, truncation, nesting up to 600 deep, stray whitespace;
  - writable rules for an allowed and a refused viewer.

  It runs each document under two compilers and requires every output
  line to match: the value read, or the error's offset, message and
  field. On 2026-12-14, 590,000 cases matched the compiler from before
  this change (1b90af0), with about 30% decoded and 70% refused. Of
  those, 120,000 (seeds 11 and 12) used the final compiler, viewer cases
  included, and 40,000 (seeds 9 and 12) ran in a sanitized debug build
  with the leak tracker.
- The harness does catch a real difference: a deliberately broken key
  comparison was flagged within 20,000 cases.
- The debug runs found a leak, in both compilers: a string interpolation
  whose hole failed with `?` leaked its buffer. It is fixed in
  `crates/emit_c` (the buffer is registered for cleanup like any other
  temporary), and `tests/golden/interp_exit.fc` covers it.

## Consequences

- `bench/json` decode: 178 ms to 33 ms for 20,000 orders, allocations
  970k to 323k, peak RSS 83.5 to 35.6 MiB (see
  [bench/json/results.md](../../bench/json/results.md)). serde_json takes
  about 18 ms on the same run.
- Error paths cost one extra parse. A document that fails is read
  partially by the direct path, then fully by the general one.
- A future change to the general path's acceptance must keep the direct
  readers in step. The fuzz harness is the check: run it against the
  previous compiler as baseline.

## Next

- Sum types tagged by a leading `"type"` key, maps and fixed-width
  integers in the direct path, each with fuzz coverage first.
- Selective materialization (decoding only the fields a handler reads)
  must still validate what it skips: duplicate keys, `check:`s,
  `writable:` rules and malformed text.
- Encoding into one buffer for the whole value, and shortest float
  formatting without `snprintf`.
