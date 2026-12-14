# ADR 0082: Everyday syntax: byte literals, block `catch` handlers, jumps in arms

- **Status:** Proposed. Nothing here is implemented.
- **Date:** 2026-12-14
- **Builds on:** ADR 0009 (numbers), ADR 0054 (SC1 failure syntax), ADR 0075
  (`match` block values), ADR 0072 (self-hosted parser: lexer and parser
  changes are made in both).

## Context

Asked why Fastc doesn't read as cleanly as TypeScript or Go, the owner
pointed at code written in it. Three rules account for most of the
noise in real code (std/json.fc, compiler/syntax/parser.fc, and the
trials' programs); short programs in the guide aren't affected.

1. **No character literals.** A byte is compared with its number:
   `s.byte_at(i) == 45` for `-`. Go writes `s[i] == '-'`. `'` is an
   unknown character today.
2. **A `catch` handler is one expression.** Two steps, such as printing
   and returning, need a function of their own:

   ```fastc
   fn report(e: JsonError) -> str = "error: {e.message}"

   fn show(fields: [(str, str)]) -> str {
       o: Order = decode_form(fields) catch e => return report(e)
       "qty {o.qty}"
   }
   ```

   The block form is refused because `catch _ => {}` is a value already,
   an empty map, and a `{ … }` after `=>` can't be both.
3. **A jump in a `match` arm needs braces:** `_ => { fail NotFound(n) }`;
   `_ => fail NotFound(n)` is refused ("`fail` is a statement, not a
   value"), as are `return`, `break` and `continue`.

Two things that looked like rules aren't: literals already take their
type from where they're used (`v * 10 + 1` with `v: u64`), and a `byte`
compares with a number (`s.byte_at(i) == 45`). std/json.fc writes
`(10).to(u64)` and `s.byte_at(i).to(int) == 45` anyway; that's the file's
style, fixed by rewriting it, not by the language.

## Decision (proposed)

### 1. Byte literals

`'a'` is a `byte`: one ASCII character, or an escape `\n`, `\t`, `\r`,
`\0`, `\\`, `\'` or `\xNN`. A non-ASCII character between quotes is an
error that says to use a string ("`'é'` is two bytes in UTF-8: compare
with `\"é\"`, or its bytes"). Like a `byte` value, it compares with
numbers and other bytes; passing one where an `int` is expected takes
`.to(int)`, as it does today.

```fastc
if i < s.byte_count() and s.byte_at(i) == '-' {
```

Not proposed: `s[i]` giving a byte. Strings index by character for
people and by byte for parsers; `byte_at` says which, and the current
refusal of `s[i]` already explains both.

### 2. Block `catch` handlers: `catch e { … }`

Without `=>`, a block follows. It ends with the value the expression
takes, like a `match` block arm (ADR 0075), or leaves:

```fastc
o: Order = decode_form(fields) catch e {
    eprint("bad form: {e.message}")
    return "error"
}
```

`catch e => value` stays for one expression, and `catch _ => {}` stays a
map. `catch { … }` (no name) handles without binding. The parser tells
the forms apart by the token after the name, so there's no guessing.

### 3. Jumps directly in arms

`fail …`, `return …`, `break` and `continue` may be an arm's body:
`_ => fail NotFound(n)`. The arm leaves, as `{ fail NotFound(n) }` does
today; a `match` whose arms all leave gives no value and is accepted
where one that leaves is (`block_leaves`, B1.8).

### 4. std and compiler sources in the plainer style

Rewrite std/json.fc and the Fastc compiler ports with 1–3 and without
needless conversions, as their test of the change: the same tests and the
self-host comparisons must pass, and the line count is reported.

## Consequences

- Lexer and parser change in Rust and in `compiler/` (ADR 0072), with
  self-host cases for each form and its errors.
- Formatter, VS Code grammar (byte literals), guide, language spec,
  common-mistakes section (two entries go away), capabilities
  (experimental entries) and recipes change in the same batch.
- No runtime or emitted-C change: a byte literal is a `byte` constant, a
  block handler lowers as a `match` block arm does, a jump arm as the
  braced arm.

## Open questions

- Should `'é'` instead be a `char` (a Unicode scalar), with a separate
  `b'a'` for bytes, as Rust does? This ADR keeps one literal kind; a
  `char` type is a larger change (string iteration, `chars()`).
- `catch e { … }` vs. `catch e => do { … }`: the first is shorter; the
  second keeps `=>` in every handler. Proposed: the first.
