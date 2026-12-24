# ADR 0082: Everyday syntax: byte literals, block `catch` handlers, jumps in arms

- **Status:** Accepted 2026-12-14 (approved with conditions: bytes and
  Unicode scalars kept distinct, block handlers unambiguous, no runtime
  overhead, parity with the self-hosted parser, positive, negative,
  ambiguity, ownership and performance tests). Implemented (experimental,
  released in v0.2.3): capabilities `byte_literals`, `catch_blocks`,
  `match_arm_jumps`. See *Implementation* below. All three are Preview
  since 2026-12-18 (ADR 0070 batch 3; exit checks at the end).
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

## Decision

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
takes, like a `match` block arm (ADR 0075), or leaves. (Since ADR 0094,
a `catch` that is a statement, whose value nothing reads, has a block of
plain statements.)

```fastc
o: Order = decode_form(fields) catch e {
    eprint("bad form: {e.message}")
    return "error"
}
```

`catch e => value` stays for one expression, and `catch _ => {}` stays a
map. The parser tells the forms apart by the token after the name, so
there's no guessing. As implemented, `catch { … }` without a name stays
what it was, a map fallback (`x catch {}`); a block that ignores the error
is `catch _ { … }`. The proposal's nameless block would have changed the
meaning of existing code.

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

## Resolved questions

- `'é'` is refused, not a `char`: one literal kind, `byte`, and no
  character type. The error names the byte count and points to the string
  (`` `'é'` is 2 bytes in UTF-8, not one byte ``).
- `catch e { … }` was chosen over `catch e => do { … }`. `catch e => { … }`
  is refused with a fix ("a `catch` handler after `=>` is one expression,
  not a block").
- `catch { … }` stays a map value; `catch _ { … }` is the unnamed block.

## Implementation (2026-12-14)

**Unambiguity.** Two places would otherwise read differently:

- *Heads.* In the head of an `if` (statement and expression), `if let`,
  `while`, `for` and `match`, `x catch y {` was and stays the fallback `y`
  followed by the body. The parser records each token's nesting level
  (parentheses, brackets, braces); a `catch NAME {` at the head's own level
  is the old reading, and one inside parentheses is a block handler:
  `if (f() catch e { … }) > 0 {`. When the head's fallback name is
  undefined, the checker's help says so and shows the parenthesized form.
- *Guards.* In `pat if cond => body`, a `name =>` or `(…) =>` at the
  guard's own level ends the guard instead of starting a function value.
  This fixed a parse failure already in v0.2.2 (`_ if x == n => …`).
- Interpolation holes are parsed fresh, without either restriction.

**Lowering.** A byte literal is `HExprKind::Int` typed `byte`; a jump arm
is the braced arm (`ArmBody::Block` of one statement); a block handler is
`HHandler::Block(block, value)`, its value `None` when the block leaves
or the result is unit, otherwise its last line, lowered as a valued
`match` arm (ADR 0075): same scopes, frames and releases. Ownership,
linearity (O6 blocks), resource facts, `fastc symbols` and the runtime
capability scan handle the new handler.

**Self-hosting.** `compiler/syntax/lexer.fc` and `parser.fc` implement the
same rules (levels, head and guard restrictions). Comparison:
`scripts/self-host-lexer.sh` 437 files and `scripts/self-host-parser.sh`
16,951 fragments (1,220 blocks, 593 diagnostics), identical, with new
cases `tests/self-host/lexer/byte_*.fc` and
`tests/self-host/parser/{bytes,adr0082}.frag`.

**Tests.** Goldens: `byte_literals`, `catch_blocks` (with stderr),
`arm_jumps` (guards, a test block), `match_arm_fail` (was
`err_match_arm_jump`), and refusals `err_byte_literals`, `err_byte_types`,
`err_catch_blocks`, `err_catch_map_block`, `err_catch_arrow_block`,
`err_arm_jumps`, `err_catch_block` (updated). Debug builds (ASan, UBSan,
leak tracker) of block handlers holding strings, arrays and errors with
strings, leaving by every jump, exit clean; valgrind clean.

**Performance.** No runtime change:

- A function with `0 => continue`, `-1 => break`, `-2 => fail …`,
  `100 => return sum` and the same function with braced arms emit the same
  C, apart from `#line` numbers.
- `v = parse(n) catch e { eprint(…); continue }` emits the error branch
  inline (print, `continue`). The form it replaces, a helper returning an
  optional, adds two functions and an optional wrap and unwrap.
- The rewritten self-hosted lexer and parser, built from before and after
  the rewrite and run alternately on the same input (best of 7, three
  rounds): parse 620/627/627 ms before, 614/631/624 ms after; lex
  64/61/60 ms before, 62/59/63 ms after. Equal within noise.
  `--timing` against Rust: lex 147 vs 293 ms, parse 626 vs 1,021 ms (20
  passes), as before the rewrite (143 vs 279, 658 vs 1,100; a shared
  4-core machine).

**Rewrite (section 4).** Lines, and `.to(int)`/`.to(u64)` conversions,
before and after:

| File | Lines | Conversions |
|---|---|---|
| std/json.fc | 1,270 → 1,223 | 50 → 9 |
| compiler/syntax/lexer.fc | 785 → 769 | 22 → 7 |
| compiler/syntax/parser.fc | 1,946 → 1,945 | 102 → 14 |
| compiler/parse_dump.fc | 553 → 547 | 18 → 5 |
| compiler/lex_dump.fc | 77 → 76 | 1 → 0 |

(The ports' "before" already include this ADR's parser features.) The
remaining conversions are real: byte to `int` for arithmetic, `u64`
values into `int` node fields. std.crypto's `unhex` and std.auth's base64
`sextet` take a `byte` too. std.http is unchanged.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR's status lists the conditions it was approved with; it had no
exit-check section. Written from those conditions and *Implementation*,
each is met. The self-hosted lexer and parser comparisons, the
performance record and the rewrite table above stand as written.

**`byte_literals`:**

- Positive: every escape, ranges and alternatives in patterns, bytes
  compared, a `byte` context for integer literals, and the edges
  `'\x7f'`, `'\xff'`, `'\0'` and `'\''` (`tests/golden/byte_literals.fc`).
- Negative: empty, more than one character, `'é'` (the byte count
  named), an unknown escape, a bad `\x`, unterminated
  (`tests/golden/err_byte_literals.fc`); `int` and `str` mismatches,
  `300` not fitting, a byte matched against an `int` and `'z'..'a'`
  matching nothing (`tests/golden/err_byte_types.fc`).
- Bytes and scalars stay distinct: there is no character type, and
  `'é'` is refused rather than read as one.
- Formatter: `crates/syntax/tests/fmt_constructs.rs`
  `byte_literals_and_byte_patterns` (`'0'..='9'` and `'a'` patterns,
  `'\n'` kept).

**`catch_blocks`:**

- Positive, with no experimental feature: a handler that leaves with
  `return`, one that ends with a value, `catch _ { … }`, `continue` and
  `break` from a loop, a unit result, the head-of-`if` fallback and
  the parenthesised block there, in debug (sanitizers, leak tracker)
  and release (`tests/golden/catch_blocks_core.fc`).
  `tests/golden/catch_blocks.fc` adds std.json errors and `eprint`;
  the std.json part follows that module's level.
- Negative: an unused name, a block without a value, a value of the
  wrong type, a fallback name undefined in a head
  (`tests/golden/err_catch_blocks.fc`); `catch { … }` as a map
  (`err_catch_map_block.fc`); `catch e => { … }`
  (`err_catch_arrow_block.fc`, `err_catch_block.fc`); `match` arms
  written straight in the block, which the help turns into
  `catch e => match e { … }` (`err_catch_arms.fc`), while a block may
  still end in a lambda (`catch_block_lambda.fc`).
- Unambiguity, the condition of approval: in the head of an `if`,
  `x catch name {` stays the fallback and the body
  (`catch_blocks_core.fc`, and `err_catch_blocks.fc`'s help showing the
  parenthesised form); the self-hosted parser agrees
  (`tests/self-host/parser/adr0082.frag`).
- Ownership: lowered as a valued `match` arm (ADR 0075), with the same
  scopes and releases; strings, arrays and errors holding strings made
  in handlers leave nothing behind in the debug runs.
- Formatter: `fmt_constructs.rs` `catch_block_handlers` (a block and the
  parenthesised form in an `if` head).

**`match_arm_jumps`:**

- Positive: `return`, `fail`, `break` and `continue` written as arms,
  guards ending at `name =>`, a test block (`tests/golden/arm_jumps.fc`,
  `match_arm_fail.fc`).
- Negative: a jump where a value is expected, and a second arm on the
  same line (`tests/golden/err_arm_jumps.fc`).
- No runtime cost: the same C as the braced arm (*Performance* above).
- Formatter: `fmt_constructs.rs` `valued_match_block_arms_and_jump_arms`
  (`1=>return 5` and `_=>fail NotFound(n)`).
- A jump arm inside a valued `match` rests on ADR 0075's leaving arms;
  `match_block_values` is promoted in the same batch.
