# ADR 0011: Bitwise operators

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

UTF-8 validation (phase 1), hashing (phase 2), protocol parsing (phase 6)
and Helix's kernel k5 (an xorshift64 random stream) need bit operations.
Helix had only signed integers and an arithmetic `>>`, so its k5 emulated
C's unsigned shift with masks: `(s >> 7) & 144115188075855871`. fastc has
`u64` (ADR 0006), so the same code can say what it means.

C's bitwise operators carry three traps: `x & 1 == 0` parses as
`x & (1 == 0)`; shifting by the width or more is undefined; and shifting
a signed value left into or past the sign bit is undefined.

## Decision

1. **Operators:** `a & b`, `a | b`, `a ^ b`, `~a`, `a << n`, `a >> n`, and
   the assignments `&=`, `|=`, `^=`, `<<=`, `>>=`. They work on every
   integer type and nothing else. `&`, `|` and `^` take two operands of
   the same type (a literal takes the other side's type), as `+` does.
2. **Precedence is Python's, not C's.** From loosest: `or`, `and`, `not`,
   comparisons, `|`, `^`, `&`, shifts, ranges, `+ -`, `* / // %`, unary
   `-` and `~`. So `x & 1 == 0` is `(x & 1) == 0`.
3. **Shifts:**
   - The amount can be any integer type; the result has the left
     operand's type.
   - An amount outside `0..width` (0 to 63 for `int` and `u64`, 0 to 7
     for `byte`) panics. A literal amount outside it is a compile error,
     as a literal zero divisor is (ADR 0009).
   - `<<` drops the bits shifted out, signed or not: `1 << 63` is `int`'s
     minimum. Shifting is bit work, never checked arithmetic; `x * 2`
     is the checked form.
   - `>>` copies the sign bit for signed types (`-8 >> 1` is -4) and
     shifts in zeros for unsigned ones.
4. **`~a`** flips every bit of `a`'s type: `~0` is -1 as an `int` and 255
   as a `byte`.
5. **Nothing else panics.** `&`, `|`, `^` and `~` always give a value of
   the operands' type.
6. **Not on `bool`.** `a & b` on bools is an error pointing to `and`, and
   `a ^ b` to `a != b`, because `and` and `or` are how fastc spells logic.
7. **Hex and binary literals:** `0xFF` and `0b1010`, with `_` between
   digits as in decimal (`0xFFFF_0000`, `1_000`). Every integer literal is
   read as up to 64 bits and takes the type its context expects, so
   `big: u64 = 0xFFFF_FFFF_FFFF_FFFF` holds; with no such context it is an
   `int`, and a value outside `int` is an error that suggests `u64`.

## Rejected alternatives

- **C's precedence.** It's what C programmers remember, and it's the
  source of `x & mask == 0` bugs; every C compiler warns about it.
- **Checking `<<` for lost bits.** Hash functions and random generators
  shift bits out on purpose; a check would make them panic or need a
  second operator.
- **Shift amounts wrapping modulo the width** (x86's behaviour, Java's
  rule). `x << 64` giving `x` is never what was meant.
- **Bitwise operators on `bool`.** Two spellings for one operation.

## Consequences

- The generated C never shifts a signed value left or by the width: left
  shifts go through the unsigned type, and both shift directions check the
  amount, so the C has no undefined behaviour here.
- k5 is ported with `u64` and plain shifts, and joins the benchmarks.
  Its shifts by literal amounts compile to plain C shifts once the C
  compiler inlines the check.
