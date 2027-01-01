# ADR 0079: Decoded fields nothing reads are checked, not built

- **Status:** Accepted and implemented 2026-12-14; records in arrays fixed
  2027-01-01 (below).
- **Date:** 2026-12-14
- **Builds on:** ADR 0056 (std.json conversions the compiler writes),
  ADR 0077 (direct decoding), ADR 0078 (strings written in place).

## Context

`decode` builds every field of every record it reads: each string is
copied out of the text, and each array is allocated and filled. A program
that decodes orders and reads only `items[].qty` still pays for every
customer name, email, note and tag. The compiler can see which fields a
program ever reads.

Skipping work must not change what `decode` accepts or reports. The text
must still be valid JSON, and a skipped value must still have the right
type, with no unknown or duplicate keys where those are refused, and with
every required field sent. Nesting limits and `check:` functions apply
exactly as before.

## Decision

1. **A whole-program analysis of field reads** (`crates/check/src/unread.rs`).
   After generic copies are built, every function, including the
   conversions the compiler writes, is walked once. A field counts as read
   when:
   - `x.f` names it, or a place's path goes through it;
   - a `match` pattern takes its record apart;
   - a value holding its record is used whole by something other than
     compiled code: formatted (interpolation, `print`, std.log), compared,
     used as a map key, passed to C or to a builtin other than the few
     that only move values (`count`, `enumerate`, `take`, slices, `copy`,
     `repeat`), or sorted by;
   - it is in an error type, since the runtime prints errors whole.

   Anything the analysis doesn't recognize is treated as a whole use, so
   the error can only make the set of read fields too large, never too
   small. `encode` reads every field it writes, so a type that is both
   encoded and decoded loses nothing.

2. **Unread fields are checked, not built.** When some field of a decoded
   record is unread and its type has an obvious empty value (int, float,
   bool, str, optional or array), the direct decoder (ADR 0077) calls
   `read_skip` for that field instead of `read_value` and stores the empty
   value. `read_skip` is a compiler builtin written per type, like
   `read_value`:
   - numbers and booleans are parsed as before and their values are
     dropped, so number syntax and range are still checked;
   - a string is scanned for escapes and its end (`skip_str`), and nothing
     is copied;
   - an optional skips `null` or its value, and an array skips each item
     (`skip_optional`, `skip_array`), with the same depth limit;
   - a record with no `check:` is skipped in one pass: each known key once,
     a duplicate is refused, every required field must be present
     (`read_all`), and a field's default is evaluated if it wasn't sent,
     since evaluating it is observable (`read_unseen`);
   - anything else, including a record with a `check:`, is decoded in
     full and dropped.

3. **On doubt, the general path.** Like every direct read, a skip that
   meets anything unusual fails `Miss`, and `decode` falls back to the
   general tree path, which builds everything and reports errors as it
   always did. Errors, refusals and the values a program can see are
   therefore the same as before. Only the time and memory spent on values
   nobody reads change.

4. **No syntax, no new types.** Nothing changes in the language or in
   std.json's public API. The helpers are private `builtin fn`s.
   `read_optional` and `read_bool` now compare words in place
   (`word_at`) instead of slicing the text.

## Evidence

- `tests/golden/json_unread.fc` covers skipped strings with escapes,
  optionals, arrays, nested and checked records, defaults, missing
  required fields, duplicates, unknown keys and malformed input.
  None of its defaults has a side effect; `read_unseen` keeps their
  evaluation where reading would do it, but no test observes that. Its output is the
  same as the compiler before this change, in release and debug
  (sanitizer) builds.
- `tests/fuzz/json_decode.py --program tests/fuzz/json_select.fc` compares
  decoding that reads only some fields against the compiler at 1b90af0 on
  random and mutated JSON: 100,000 cases with seed 42 and 20,000 debug
  cases with seed 43, with 0 differences. The regular fuzz program also
  gave 0 differences (seed 44, 100,000 cases; seed 45, 20,000 debug).
- A planted bug, `read_all` not checking required fields, was caught by
  the fuzzer and then reverted.
- `bench/json/select.fc` decodes the same 20,000 orders as `orders.fc`
  and reads only `qty`: about 18 ms per decode, against about 25 ms for
  the full decode in the same run (4-CPU cloud container, 5 runs, median
  of total time minus generation divided by 10 repeats). This is one
  machine and one shape of data. It is not a claim about any other
  workload.

## Records in arrays (2027-01-01)

ADR 0080's scratch stack, a day after this, had `read_array` move each
element through `scratch_push`. The analysis took that builtin for a whole
use, so from then on a record decoded as an array's element had every
field built; results were right, only slower. `scratch_push` moves its
value (the emitted code retains a borrowed one and hands it to the stack),
so it is on the list now.

- `crates/cli/tests/json_unread.rs` checks that the C of such a program
  calls `read_skip`, which the golden tests can't see. `json_unread.fc`
  also decodes arrays; its expected output is the earlier compiler's.
- `bench/json/select.fc`, whose text is an array of 20,000 orders: 24.7 ms
  per decode before, 18.0 ms after (median of 7 runs of 30 decodes, less
  the time to make the text; 4-CPU cloud container).
- `tests/fuzz/json_decode.py --program json_select.fc` against the earlier
  compiler: 100,000 cases (seed 42) and 20,000 debug cases (seed 43), 0
  differences.

## Not done

- Unread fields whose type is a record, a sum or a map are still built.
  No empty value is invented for them.
- Records with more than 62 fields use the full decoder (the seen mask is
  one integer).
- The analysis is whole-program and doesn't distinguish call sites: one
  read of `Order.email` anywhere makes every decode of `Order` build it.
