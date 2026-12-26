# ADR 0010: The string API

Historical syntax note (SC1, 2026-12-10): `str ! InvalidUtf8` is now displayed
as `str fails InvalidUtf8`; use explicit `fail` in new error-return code. The
original examples below preserve the recorded decision.

- **Status:** Accepted; pieces of 64 bytes or more became views in [ADR 0050](0050-string-views.md)
- **Date:** 2026-12-06
- **Amends:** [ADR 0002](0002-text-and-bytes.md), point 1: raw data is
  `[byte]`, not a separate `bytes` type.

## Context

ADR 0002 settled what a string is: always valid UTF-8, positions are byte
offsets, slices copy, methods take literal text. This ADR settles the
methods, so phase 1 builds a fixed list instead of growing one per program.
Helix grew its list that way and paid for it:

- `index_of(needle, from)` arrived after character scans went quadratic.
  Here a slice copies, so `s[at..].find(x)` in a loop would be quadratic
  too: searching from a position has to exist from the start.
- `replace_first` was added after `replace`, and regex verbs after both.
- A value past 1 GB aborted the process (Helix CL:47).
- Building a string in a record field was 10.1× slower per 4× more input
  (Helix `STATE.md:407`).

## Decision

### The methods

`s` is a `str`; offsets are byte offsets (ADR 0002). n is the length of the
string being read, m of the argument, r of the result.

| Method | Gives | Cost | Fails how |
|---|---|---|---|
| `s.count()` | `int`, characters | O(n) | — |
| `s.byte_count()` | `int`, bytes | O(1) | — |
| `s[a..b]`, `s[a..]`, `s[..b]` | `str`, a copy | O(b - a) | panics if a bound is outside `0..=byte_count()`, `a > b`, or a cut falls inside a character; the message names the offset and the bytes of the character, not the character (2026-12-26). `s[a..=b]` is refused: the end is exclusive |
| `s.byte_at(i)` | `byte` | O(1) | panics outside `0..byte_count()` |
| `s.find(x)`, `s.find_from(x, at)` | `int?`, the first offset at or after `at` | O(n + m) | `none` if absent; `at` outside `0..=byte_count()` panics |
| `s.find_last(x)` | `int?` | O(n + m) | `none` if absent |
| `s.contains(x)`, `s.starts_with(x)`, `s.ends_with(x)` | `bool` | O(n + m), O(m), O(m) | — |
| `s.strip_prefix(p)`, `s.strip_suffix(p)` | `str?`, the rest | O(n) | `none` if `s` doesn't start (end) with it |
| `s.split(sep)` | `[str]` | O(n) | an empty `sep` panics; `"a,,b"` gives `["a", "", "b"]`, `""` gives `[""]` |
| `s.split_once(sep)` | `(str, str)?` | O(n) | `none` if `sep` is absent; an empty `sep` panics |
| `s.lines()` | `[str]` | O(n) | — ; splits on `\n`, drops a `\r` before it, and a final `\n` adds no empty line |
| `s.words()` | `[str]` | O(n) | — ; splits on runs of ASCII whitespace, never gives an empty word |
| `s.trim()`, `s.trim_start()`, `s.trim_end()` | `str` | O(n) | — ; ASCII whitespace |
| `s.lower()`, `s.upper()` | `str` | O(n) | — ; ASCII letters only; other characters are kept as they are (amended by ADR 0122, 2026-12-19: Unicode's full case conversion, no locale; `s.ascii_lower()` and `s.ascii_upper()` change ASCII letters only) |
| `s.replace(old, new)` | `str`, every occurrence replaced | O(n + r) | an empty `old` panics |
| `s.repeat(k)` | `str` | O(r) | a negative `k` panics |
| `parts.join(sep)` on `[str]` | `str` | O(r) | — |
| `s.chars()` | `[str]`, one character each | O(n) | — |
| `s.bytes()` | `[byte]`, a copy | O(n) | — |
| `s.to_int()`, `s.to_float()` | `int?`, `float?` | O(n) | `none` unless the whole string is the number |
| `s.push(x)` on a `mut` string | appends `x` | amortized O(m) | — |
| `xs.to_str()` on `[byte]` | `str ! InvalidUtf8` | O(n) | the error, `InvalidUtf8(at: int)`, holds the offset of the first invalid byte; every program has the type |

**Every size is computed before allocating**, with checked arithmetic. A
result too large to allocate panics with exit 101, never an abort: this
covers `repeat`, `replace`, `join`, `push` and slicing.

### Rules for the list

1. **`push` builds strings**, the same verb as arrays. On a string no one
   else holds it grows in place, so a loop of `s.push(x)` is linear, in a
   local, a record field or an array element alike (n vs 4n tests, phase 1
   exit). `+` and `+=` stay refused on strings; one-off joins are
   interpolation: `"{a}{b}"`.
2. **Loops don't build what they walk.** `for c in s.chars()`,
   `for w in s.words()`, `for l in s.lines()` and `for p in s.split(sep)`
   walk the string without building the array, as
   `for (i, x) in xs.enumerate()` does (ADR 0005). Each piece is still its
   own string, because slices copy; phase 2's k7 decides whether views are
   worth an ADR.
3. **`s[i]` is not an operation.** A string has no single meaning for its
   i-th element: the error points to `s.byte_at(i)` for a byte and
   `s.chars()` for characters.
4. **Raw data is `[byte]`.** ADR 0002's separate `bytes` type would be a
   second array with its own methods, printing and C conversion. `[byte]`
   is already compact (one byte per element) and has every array
   operation; `str` and `[byte]` stay distinct types, which is what ADR
   0002 needed. Text methods that would help on raw data (`find`,
   `starts_with`, `split`) are added to `[byte]` by the ADR of the phase
   that needs them (phase 4's, for sockets).
5. **No aliases, no defaults.** One name per operation: no `len`, `strip`,
   `index_of`, `substring` or `replace_first`; the checker suggests the
   real name for each. A method with an optional argument is two methods
   (`find`, `find_from`), since fastc has no default arguments.

```
fn request_line(line: str) -> (str, str) ! BadRequest {
    (method, rest) = line.split_once(" ") catch return BadRequest
    path = rest.strip_suffix(" HTTP/1.1") catch return BadRequest
    (method, path)
}

mut out = ""
for w in text.words() {
    out.push(w.lower())
    out.push(" ")
}
```

## Rejected alternatives

- **`+` and `+=` on strings.** `+=` makes building a string look like
  arithmetic, and `+` alone builds a new string per step. `push` says what
  happens, and is the verb arrays use.
- **Unicode case mapping and whitespace now.** Correct `lower()` needs
  tables (about 30 KB) and changes byte lengths. ASCII is exact and enough
  for protocols; Unicode case is its own ADR, with its size measured.
  (Done by ADR 0122, 2026-12-19: 6.2 KB of tables, and `ascii_lower()`
  and `ascii_upper()` keep ASCII mapping for protocols.)
- **`s[i]` giving a byte or a character.** Either reading is a surprise to
  someone; a named method is not.
- **A `bytes` type** (ADR 0002 as written). Kept the distinction it was
  for, without a second container.
- **Patterns in `split` and `replace`.** ADR 0002: literal text only;
  regular expressions are a library with their own names.

## Consequences

- Phase 1 builds this list, each method with goldens for ASCII,
  multi-byte text and its failure, and nothing else. A method not listed
  here needs an ADR.
- HTTP parsing (phase 6) is `split_once`, `strip_prefix`, `find_from` and
  slices, with offsets that pass straight to C.
- ADR 0002's status says it is amended by this one.
