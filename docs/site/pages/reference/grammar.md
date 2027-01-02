---
title: Syntax summary
description: The lexical rules of Z27, reserved and contextual words, operators and their precedence, read from the compiler's lexer and parser.
---
A quick reference to the surface syntax. The [language guide](../language/basics.html) explains each form; this page lists them.

## Lexical rules

- Source is UTF-8. A line ends a statement; an expression continues onto the next line only after a trailing operator or inside an open bracket.
- `#` starts a comment that runs to the end of the line. There are no block comments.
- Names start with a letter or `_` and continue with letters, digits and `_` (ASCII).
- Blocks are written in braces `{ … }`; indentation has no meaning (but `fastc fmt` uses four spaces).

## Literals

| Literal | Examples |
|---|---|
| Integers | `42`, `1_000_000`, `0xff`, `0b1010` |
| Floats | `3.14`, `2.0`, `1e-9` |
| Strings | `"text {hole} \n"`, with `{{` and `}}` for braces ([formats](../language/strings.html#formatting)) |
| Raw strings | `"""no {holes} or \escapes"""` |
| Bytes | `'a'`, `'\n'`, `'\x7f'` |
| Booleans | `true`, `false` |
| Absent value | `none` |
| Arrays, maps, tuples | `[1, 2]`, `{"a": 1}`, `(1, "x")` |

## Reserved words

These 22 words are always keywords and can't be names:

`and` `assert` `break` `catch` `continue` `else` `fail` `false` `fn` `for` `if` `in` `match` `mut` `none` `not` `or` `return` `then` `true` `type` `while`

## Contextual words

These are keywords only where the parser expects them, and names elsewhere:

| Word | Where |
|---|---|
| `import`, `export`, `as`, `const` | [modules](../language/modules.html) |
| `do` | `for x in xs do …`, one-line loops |
| `fails` | a function's errors: `fn f() -> T fails E` |
| `let` | `if let x = optional { … }` |
| `test`, `panics` | [tests](../language/tests.html) |
| `interface` | [interfaces](../language/interfaces.html) |
| `sealed`, `opaque`, `literal`, `without` | [type clauses](../language/type-clauses.html) |
| `borrow` | [borrow and mut parameters](../language/ownership.html) |
| `region` | [regions](../language/ownership.html) |
| `layout` | [record layouts](../language/systems.html#record-layouts) |
| `extern` | [C interop](../language/c-interop.html) |
| `table`, `predicate`, `transaction`, `read`, `serializable`, `snapshot`, `database`, `sql { … }` | [SQL](../language/sql.html) |
| `view`, `client` | [views](../language/views.html) |

## Operators, loosest first

| Level | Operators | Notes |
|---|---|---|
| 1 | `catch` | applies to everything on its left: `a + f() catch 0` is `(a + f()) catch 0` |
| 2 | `or` | |
| 3 | `and` | |
| 4 | `not` | |
| 5 | `==` `!=` `<` `<=` `>` `>=` `in` `not in` | comparisons don't chain: write `a < b and b < c` |
| 6 | `\|` | bitwise or |
| 7 | `^` | bitwise xor |
| 8 | `&` | bitwise and |
| 9 | `<<` `>>` | shifts |
| 10 | `..` `..=` | ranges, in `for` loops, slices and patterns |
| 11 | `+` `-` | |
| 12 | `*` `/` `//` `%` | `//` is Euclidean integer division (`7 // -2` is `-3`); `%` is its remainder, never negative |
| 13 | `-x` `~x` | negation, bitwise not |
| 14 | `f(…)` `x.y` `x[i]` `x?` | calls, fields and methods, indexing, passing an error or `none` on |

Bitwise operators bind tighter than comparisons, as in Python, so `x & 1 == 0` is `(x & 1) == 0`.

@example reference/precedence.fc run

Assignment is a statement: `=`, and `+=`, `-=`, `*=`, `/=`, `&=`, `|=`, `^=`, `<<=`, `>>=` on a `mut` variable. `=>` separates a pattern from its arm and a lambda's parameters from its body.
