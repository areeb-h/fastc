# ADR 0120: Unicode case mapping for `upper()` and `lower()`, and `ascii_upper()` and `ascii_lower()`

- **Status:** Accepted 2026-12-19; implemented; `unicode_case` is
  experimental
- **Date:** 2026-12-19
- **Amends:** ADR 0010 (its table row for `lower()` and `upper()`, and the
  rejected alternative "Unicode case mapping and whitespace now")
- **Batch item:** B6.7 (`docs/next-batches.md`)

## Context

`s.upper()` and `s.lower()` changed ASCII letters only (ADR 0010), so
`"straße émile".upper()` gave `STRAßE éMILE`. ADR 0010 put Unicode off
until its tables could be measured, and noted that ASCII is what protocols
want. Both uses exist in the repository: std.http lowercases header names,
media types and the `Bearer` scheme, where only ASCII may match; programs
lowercase names, titles and search text, where ASCII-only is wrong for
most of the world's text.

Unicode case mapping changes more than letters' looks:

- lengths change: `ß` (2 bytes) is `SS`, `ΐ` (2 bytes) is three code
  points, six bytes; `İ` lowercases to `i` and a combining dot;
- characters outside ASCII map into it: the Kelvin sign `K` (U+212A)
  lowercases to `k`, `ſ` and `ı` uppercase to `S` and `I`, `ﬁ` to `FI`;
- a capital sigma lowercases to `ς` at the end of a word and `σ` inside
  one (Unicode's Final_Sigma), so `lower()` reads context;
- Turkish, Azeri and Lithuanian have rules of their own for `i`, `I` and
  combining dots.

The second point is why protocol text must not use Unicode mapping: with
it, `"K-Foo".lower() == "k-foo"` and a response header named with a
Kelvin sign would pass std.http's token check as `k-foo`.

## Decision

1. **`upper()` and `lower()` follow Unicode's full default case
   conversion**, the mappings of `UnicodeData.txt` and the unconditional
   ones of `SpecialCasing.txt`, with no locale: `"straße émile".upper()`
   is `STRASSE ÉMILE`. The one conditional mapping that depends on no
   language, Final_Sigma, applies in `lower()`. The language-specific
   rules (Turkish and Azeri `i`, Lithuanian dots) do not: a program gets
   the same text on every machine. Characters without a mapping, and
   bytes that aren't UTF-8 (a `str` from C may hold them), are kept as
   they are. The results are Python 3.13's `str.upper()` and
   `str.lower()`, which implement the same definition.
2. **The Unicode version is pinned: 15.1.0.** The tables are generated
   by `scripts/gen-case-tables.py` into `runtime/src/case_data.h`; the
   script refuses any other version, so moving to a newer one is an
   amendment of this ADR, which regenerates the tables and the
   comparison below.
3. **`ascii_upper()` and `ascii_lower()` change ASCII letters only**, as
   `upper()` and `lower()` did. They are what protocol text uses:
   std.http's header names, media types and the `Bearer` scheme now use
   `ascii_lower()`, so its behaviour is unchanged.
4. **ASCII stays fast.** A string with no byte above 0x7F is copied and
   mapped in one loop the C compiler vectorizes; only text holding other
   bytes is decoded and looked up.
5. **Not provided:** title case, case folding for comparison
   (`casefold()`), normalization (a decomposed `é` stays decomposed) and
   locale-specific mapping. A case-insensitive comparison written as
   `a.lower() == b.lower()` is right for most text and wrong for some
   (`ß` and `ẞ` lower differently than they fold); folding is a later
   ADR if programs need it.

## Implementation

`runtime/src/str.c` decodes UTF-8 strictly (no overlong forms, no
surrogates, nothing past U+10FFFF), keeps any byte that doesn't start a
well-formed sequence, and looks each code point up in the generated
tables:

| Table | Entries | Bytes |
| --- | ---: | ---: |
| `upper()`: runs of one delta (stride 1 or 2) | 194 | 1,552 |
| `upper()`: code points becoming 2 or 3 | 102 | 816 |
| `lower()`: runs | 181 | 1,448 |
| `lower()`: `İ` | 1 | 8 |
| Case_Ignorable ranges (Final_Sigma) | 437 | 1,748 |
| Cased and not Case_Ignorable ranges | 150 | 600 |
| **Total** | | **6,172** |

ADR 0010 expected about 30 KB. The tables are linked only into programs
that call `upper()` or `lower()` (release builds discard unused sections).
The result's length is measured before it is allocated, with checked
additions; a result longer than the string limit panics, as other string
growth does. Final_Sigma scans back and forward from each capital sigma
over case-ignorable characters only, and stops at the first other one, so
the sigmas of a string read each character at most twice between them:
`lower()` stays linear in its input.

The checker (`text.rs`, `TextOp::AsciiLower` and `AsciiUpper`), the
emitter's list of functions making new values, the native-backend
research IR (`crates/nir`), `fastc docs str` (from the checker), the
self-hosted checker (`compiler/check/bodies.fc`: method list, builtin
names, signatures and the hint for `to_ascii_lowercase` and
`to_ascii_uppercase`, which point to the new methods in both checkers)
and `docs/api-baseline.json` know the two new methods.

## Rejected alternatives

- **ICU or the C library's `towupper`.** ICU is a large system
  dependency (security-guidelines section 6); `towupper` maps one code
  point to one, so `ß` stays `ß`, and depends on the locale.
- **Simple mappings only** (one code point to one). Smaller, but
  `"straße".upper()` would stay `STRAßE`, the case the batch item names.
- **Locale-aware mapping.** Output would change with the environment a
  program runs in, which Fastc avoids everywhere else.
- **Keeping `upper()` and `lower()` ASCII and adding Unicode methods.**
  The names most programmers reach for would stay wrong for most text;
  protocol code is the smaller, more careful audience, and gets the
  explicit names.
- **Reading the Unicode data files directly.** They aren't available
  offline here; Python's `unicodedata` is the same data at a pinned
  version, and the generator checks the version.

## Consequences

- **Migration:** `upper()` and `lower()` give different text for input
  outside ASCII; byte counts can change. Code comparing protocol tokens
  should call `ascii_lower()`, as std.http now does. std.uuid's
  `urn:uuid:` prefix test keeps `lower()`, which gives the same answer
  for that prefix and matches the compiler's own check of UUID literals
  (`crates/check/src/uuid_literal.rs`, Rust's `to_lowercase`).
- **Identity comparison:** full case mapping folds some letters outside
  ASCII into ASCII: `ı` uppercases to `I`, `ſ` to `S`, the Kelvin sign
  U+212A lowercases to `k`, `ß` to `SS`. A program that normalises user
  names, emails or allowlists with `upper()` or `lower()` would map
  distinct strings onto one (`"admın".upper() == "ADMIN"`), which ASCII
  folding didn't. The guide says to compare identities exactly or with
  `ascii_lower()`; Unicode normalisation and confusable detection are
  out of scope. (Raised by this change's security review.)
- Cost, measured with callgrind (instructions per call, allocation
  included, GCC 13 `-O3`, x86-64): `"Content-Type".lower()` 390 before,
  469 after; a 111-byte ASCII sentence 1,089 before, 605 after (the loop
  now vectorizes); a 48-byte string of Latin and Greek text 638 before
  (copied, nothing mapped), 11,134 after.
- The `unicode_case` capability is experimental: to reach Preview it
  needs one release of use and a decision on case folding.

## Validation (2026-12-19)

- `scripts/check-case-mapping.py`: 7,072,391 conversions, every code point
  alone, after a letter and before a capital sigma, and after a capital
  sigma, 200,000 random strings of cased letters, case-ignorable
  characters and sigmas, and bytes that aren't UTF-8, agree with Python
  3.13.18 (Unicode 15.1.0); with GCC, and with Clang and GCC under
  AddressSanitizer and UBSan.
- `scripts/gen-case-tables.py --check`: the committed tables are the
  generator's output.
- Goldens `unicode_case` (new) and `text` (its `upper()` line now
  `GRÜSSE`), debug and release, and the self-hosted checker comparison
  (`scripts/self-host-bodies.sh`), whose method cases include the new
  methods and hints.

Not applicable: editor grammars (methods aren't highlighted by name),
the language server (its completion offers keywords only), recipes (none
lowercases protocol text by hand).
