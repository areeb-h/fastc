# ADR 0002: Text, bytes and string positions

Historical syntax note (SC1, 2026-12-10): `str ! InvalidUtf8` is now displayed
as `str fails InvalidUtf8`; use explicit `fail` in new error-return code. The
original examples below preserve the recorded decision.

- **Status:** Accepted; point 1 amended by [ADR 0010](0010-string-api.md); point 3 amended by [ADR 0050](0050-string-views.md): slices of 64 bytes or more are views
  (raw data is `[byte]`, not a `bytes` type).
- **Date:** 2026-12-06

## Context

Phase 1 of `docs/roadmap.md` adds string methods (`find`, `split`, slicing)
and needs raw data for sockets and files. Helix's history:

- `Str` indexed by code point. `char_at` was O(i), and character scans went
  quadratic until `char_at` and `index_of(needle, from)` were added.
- Code-point semantics let precomposed and combining forms of "é" compare
  unequal and miss in lookups; `normalize()` was added afterwards.
- Raw data was retrofitted as `Bytes` (Helix ADR 0042) so that `str`
  methods never need a "what if this isn't text" answer.
- Each string was two allocations (`Rc<String>`); k7 spent 80% of its time
  building strings.

## Decision

1. `str` is always valid UTF-8. `bytes` holds any data. `bytes.to_str()`
   returns `str ! InvalidUtf8` and never substitutes U+FFFD; `str.bytes()`
   always succeeds.
2. **Positions are byte offsets.** `s.find(x)` returns `int?`, a byte
   offset. `s[a..b]` slices by byte offsets and panics if a cut falls inside
   a character. `s.byte_count()` is the length in bytes; `s.count()` stays
   the number of characters; `s.chars()` walks characters. There is no
   `size()`: design §2 keeps one verb per concept, and the checker already
   points `size` and `len` to `count()`.
3. **Slices copy** into a new string, one allocation holding header and
   bytes. Sharing views is a later ADR, only if phase 2's k7 shows copying
   keeps it over 1.5× C, and only with a rule against small slices pinning
   large buffers.
4. String methods take literal text, never patterns. Regular expressions are
   a library with their own names.
5. Equality, ordering and hashing are by bytes. Normalization is an explicit
   call, never implicit.
6. A method whose result can outgrow its input computes the size first and
   panics cleanly past the size cap.

```
line = "GET /users/42 HTTP/1.1"
sp = line.find(" ") catch return BadRequest
method = line[0..sp]                       # "GET"
(path, _) = line[sp + 1..].split_once(" ") catch return BadRequest
```

## Rejected alternatives

- **Character positions.** Every position becomes an O(n) walk or needs an
  index; this is Helix's quadratic trap.
- **Grapheme positions.** Correct for display, but every operation needs
  Unicode segmentation tables. Offered later as `s.graphemes()`.
- **One type for text and bytes.** Every text method would need a policy for
  invalid UTF-8.
- **Views from the start.** Faster slicing, but a 10-byte slice can keep a
  1 GB buffer alive; not adopted without a measurement that needs it.

## Consequences

- Offsets from `find` and `split_once` feed straight into slices and into C
  (`cstr`, buffers) with no conversion.
- Code that slices by a computed number can panic on a non-ASCII cut;
  the panic names the offset and the character it splits.
- `count()` and `byte_count()` differ for non-ASCII text, and the docs show both
  next to each other.
