# ADR 0047 — `std.regex`: regular expressions in linear time

- **Status:** Accepted 2026-12-12. Step 1 in progress.
- **Date:** 2026-12-12

## Context

fastc has string methods (`find`, `split`, `replace`, `starts_with` and
others) but no pattern matching. The [standard library
roadmap](../standard-library-roadmap.md) lists regex search, capture and
replace under SL2, and `std.regex` under SL5–SL7. Servers need it for
input validation, log scanning and routing rules, and those inputs come
from strangers.

The language shapes the API:

- **Positions are byte offsets** (ADR 0002). `s[a..b]` slices by them and
  panics on a cut inside a character. Strings are always valid UTF-8.
- **A string literal has escapes and interpolation.** `\s` is a lexer error
  (the valid escapes are `\n \t \r \0 \\ \"`), so a pattern writes `\\s`.
  `{` starts interpolation, so a pattern's `{4}` is written `{{4}}`.
- **Failures are typed** (`fails E`), and UFCS makes `re.find(s)` call
  `find(re, s)`. There are no generic types.
- **Handles** (ADR 0042) own a C resource, are closed when their owner's
  scope ends, and can't be compared.
- **Std modules** are fastc source plus an optional C shim compiled into
  the program (ADR 0043). Nothing is downloaded or linked from outside.

Backtracking engines (PCRE, JavaScript, Python, Java) take exponential
time on patterns like `(a+)+$` against `aaaa…b`. A server matching a
crafted input with one stalls a core: this is a known denial-of-service
class (ReDoS). Go's `regexp` and Rust's `regex` avoid it by never
backtracking, at the cost of backreferences and lookaround.

## Decision

### Exports

```
export type Regex(pattern: str, program: Program)
export type Match(start: int, end: int, text: str)
export type Captures(text: str, spans: [(int, int)], names: [(str, int)])
export type RegexError(at: int, why: str)

export fn compile(pattern: str) -> Regex fails RegexError

export fn matches(re: Regex, s: str) -> bool
export fn find(re: Regex, s: str) -> Match?
export fn find_all(re: Regex, s: str) -> [Match]
export fn captures(re: Regex, s: str) -> Captures?
export fn replace_all(re: Regex, s: str, with: str) -> str
export fn split(re: Regex, s: str) -> [str]

export fn group(c: Captures, i: int) -> str?
export fn named(c: Captures, name: str) -> str?
```

`Program` is a handle to the compiled pattern, freed with its owner. With
UFCS these read as methods:

```fastc
import std.regex.{Regex, compile}

email = compile("^[a-z0-9._%+-]+@[a-z0-9.-]+\\.[a-z]{{2,}}$") catch e => panic("{e}")
if email.matches(input) {
    …
}

date = compile("(?<year>[0-9]{{4}})-([0-9]{{2}})") catch e => panic("{e}")
if let c = date.captures("due 2026-12-12") {
    print(c.named("year"), c.group(2))      # "2026" "12"
}
for m in date.find_all(log) {
    print(m.start, m.text)
}
spaced = (compile("\\s+") catch e => panic("{e}")).replace_all(text, " ")
```

### Matching

- **`matches`** is true when the whole string matches, as if the pattern
  were wrapped in `^(?:…)$`. Searching is `find`.
- **`find`** gives the leftmost match. Among matches starting there, the
  one the pattern prefers wins, as in Perl, Go and Rust: alternatives are
  tried left to right, `*` and `+` are greedy, and `*?`, `+?` and `??` are
  lazy. `start` and `end` are byte offsets, so `s[m.start..m.end]` is
  `m.text`.
- **`find_all`** gives non-overlapping matches from left to right. After an
  empty match the search moves on by one character, never splitting one.
- **`captures`** gives the first match's groups. Group 0 is the whole match.
  `group(c, i)` and `named(c, name)` are `none` for a group that didn't
  take part in the match, or doesn't exist.
- **`replace_all`** replaces every match. In `with`, `$1` and `${name}`
  insert a group, empty if it didn't take part, and `$$` is a `$`. Any
  other `$` is a literal `$`.
- **`split`** gives the text between matches, empty pieces included, as
  `str.split` does.

### Syntax

The patterns Go's `regexp` accepts, with these parts:

- **Characters:** literals, `.` (any character except `\n`), escapes `\t
  \n \r \f \v \x7F \x{10FFFF}`, and `\` before any punctuation.
- **Classes:** `[abc]`, `[^abc]`, `[a-z]`, the ASCII Perl classes `\d \w
  \s` and their negations `\D \W \S`, and named ASCII classes such as
  `[[:alpha:]]`. A non-ASCII range like `[à-ÿ]` matches characters, not
  bytes.
- **Anchors:** `^` and `$` (the text's ends, or lines' with `(?m)`), `\A`,
  `\z`, and the ASCII word boundaries `\b` and `\B`.
- **Groups:** `(…)`, `(?:…)`, and named `(?<name>…)` or `(?P<name>…)`.
- **Repetition:** `*`, `+`, `?`, `{n}`, `{n,}` and `{n,m}`, each with a lazy
  form ending in `?`.
- **Flags:** `(?i)` ASCII case-insensitivity, `(?m)` multi-line anchors,
  `(?s)` `.` matches `\n`; also scoped, as in `(?i:…)`.

`compile` refuses, with `RegexError(at, why)` where `at` is the byte offset
in the pattern:

- backreferences (`\1`), lookahead and lookbehind (`(?=…)`, `(?<=…)`),
  atomic groups and possessive repetition, each with a `why` saying the
  matcher never backtracks;
- Unicode classes such as `\p{L}`, until SL2 settles the Unicode version;
- a repetition count over 1000, and a compiled pattern over 1 MiB, so a
  pattern can't exhaust memory.

### Cost

- **Time** grows linearly with the input: at most the pattern's size
  times the input's length, whatever the pattern and input. This is the
  module's central promise, and the fuzz tests below check it.
- **Memory** for matching is bounded by the pattern's size, never the
  input's. Results (`Match`, `Captures`, `[str]`) are allocated as values
  are today.

### Implementation shape

- **`std/regex.fc`** holds the types, `find_all`, `split`, `replace_all`
  and the `$` expansion, written over the shim's calls.
- **`std/regex.c`** parses a pattern into a program of instructions and
  runs it, in up to three ways, cheapest first:
  1. a literal prefix or required literal searched with `memchr` or
     `memmem` before anything else runs;
  2. a lazy DFA, states built as the input needs them and kept in a
     bounded cache, for `matches` and for where a match ends;
  3. a Pike VM, which tracks every thread at once, for capture positions,
     run only over the span the DFA found.
  If the cache fills, the DFA is cleared and rebuilt; the VM alone remains
  linear. The shim is split into files under 1000 lines, and `std_shim`
  learns to join them.

### Steps

1. **Parser and Pike VM.** The whole API, correct and linear, with the
   tests below.
2. **Lazy DFA and literal search.** Benchmarked against Go's `regexp` and
   Rust's `regex` in `bench/regex/`, on the same patterns and inputs:
   validating lines, scanning a log with `find_all`, and `replace_all`.
3. **Patterns checked at build time.** When `compile`'s argument is a
   string literal, the compiler parses the pattern while checking, so a
   bad pattern is a compile error at the literal. The program behaves
   the same.
4. **Patterns compiled at build time,** only if step 2's measurements show
   the interpreter behind: a literal pattern becomes generated C code
   specialized to it, as re2c does. Its results must equal the
   interpreter's on every test.

Each step is its own change, with its own ADR status update.

## Rejected alternatives

- **A backtracking engine,** like PCRE or our own. It allows
  backreferences and lookaround, and any pattern meeting the wrong input
  can stall a server. fastc's servers parse untrusted input, so linear
  time is a requirement, not a preference.
- **POSIX `regex.h`** from libc. Leftmost-longest matching, no named
  groups or lazy repetition, behavior varying by platform and locale, and
  glibc's matcher isn't linear on every pattern.
- **PCRE2 or another C library.** An outside dependency, against ADR 0043,
  and a backtracking matcher.
- **The matcher written in fastc.** Safer to fuzz, but its inner loops
  need unchecked table lookups and raw byte access that fastc doesn't
  offer. The C matcher's safety comes from fuzzing under the sanitizers.
- **Regex literals in the language,** `/…/`. A language change for what
  step 3 gives a string argument: errors at build time, and no runtime
  parsing cost.
- **Unicode-aware `\w`, `\d`, `\b` and `(?i)` now.** They need Unicode
  tables and a settled Unicode version (SL2). The ASCII meanings are Go's
  defaults (Rust's with Unicode turned off), and are cheap.

## Consequences

- Patterns are noisy in today's strings: `\\s` for `\s`, `{{4}}` for
  `{4}`. Raw strings (`r"\s{4}"`, no escapes and no interpolation) would
  fix this, and need their own ADR.
- A pattern compiled once and used for every request is the intended
  use: a lambda reading a `Regex` from the variables around it (ADR 0008)
  keeps one compiled program alive for the server's life.
- The DFA cache is changed while matching. When servers run one loop per
  core, each core needs its own cache, or its own `Regex`. That ADR must
  say which.
- Exit checks for step 1:
  - goldens for every syntax form, refusal and API function, under the
    sanitizers;
  - a fuzz test of random patterns and inputs under the sanitizers,
    compared with a small backtracking oracle written in fastc that runs
    only on tiny inputs, where its exponential time doesn't matter;
  - a linear-time test: `(a+)+$`, `(a|a)*b` and `(x+x+)+y` against inputs
    growing from 1 KiB to 1 MiB, where time must grow no faster than the
    input.
- Exit check for step 2: at least Go's `regexp` speed on every benchmark,
  with the gap to Rust's `regex` reported, not hidden.
