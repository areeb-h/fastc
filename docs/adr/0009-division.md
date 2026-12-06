# ADR 0009: Division

- **Status:** Accepted
- **Date:** 2026-12-06
- **Settles:** whether `/` on two ints gives a float, left open in design §16.

## Context

Helix changed division after release. Its ADR 0036 made a float divided by
zero an error, and weeks later its ADR 0048 made it IEEE `inf`, because a
tensor and a scalar gave different answers to the same `/`. Code written
between the two broke. fastc's design (§2, "Numbers") took Helix's final
rules, and the compiler already implements them, but §16 left one of them
open: `/` on two ints giving a float surprises C programmers. This
ADR closes the question before phase 1 builds on it.

## Decision

1. **`/` always gives a float**, for every number type: `7 / 2` is `3.5`.
   Integer operands are converted to float first, so `/` is IEEE division
   and never panics: `1 / 0` is `inf`, `-1 / 0` is `-inf`, `0 / 0` is
   `nan`. One operator, one meaning, whatever the operand types.
2. **`//` and `%` are integer division and remainder**, defined for every
   integer type and refused for floats. Both are **euclidean**: the
   remainder is never negative, so `i % n` is always a valid index into
   `n` items.

   | | `7 // 2` | `-7 // 2` | `7 // -2` | `-7 // -2` |
   |---|---|---|---|---|
   | `//` | 3 | -4 | -3 | 4 |
   | `%` | 1 | 1 | 1 | 1 |

   For a positive divisor this is Python's answer; C truncates instead
   (`-7 / 2` is -3 in C).
3. **Integer division by zero panics**: `x // 0` and `x % 0`. So does the
   one overflowing case, `MIN // -1` for each signed type, while
   `MIN % -1` is 0. When the divisor is the literal `0`, it is a compile
   error even where it can't run (`true or 1 // 0 == 0`): the division
   would panic if reached, so it's a mistake either way.
4. **Rounding is float semantics, not an error.** An int beyond 2⁵³ has no
   exact float, so `/` and `x.to_float()` round it to the nearest one, as
   every float operation rounds. Exact integer arithmetic is `//` and `%`.
5. **Float to int is checked**: `x.to_int()` truncates toward zero
   (`(-2.5).to_int()` is -2) and panics on `nan` or a value outside `int`.
6. **NaN:** `==` and `!=` stay IEEE (`nan != nan`). `<` and its
   relatives panic on a NaN operand, as design §2 says, because that is
   where a NaN quietly becomes a wrong answer.

## Rejected alternatives

- **C's rule, `int / int` gives int.** It's what C programmers expect, but
  `average = total / count` silently truncates, and that bug is a classic.
  With fastc's rule the mistake can't compile quietly: assigning `7 / 2` to
  an `int` is a type error whose fix (`//`) the message names.
- **Floor division** (Python's `//` and `%` for negative divisors). The
  remainder takes the divisor's sign, so `i % n` can be negative when `n`
  is. Euclidean keeps it in `0..|n|` always.
- **A float divided by zero is an error** (Helix ADR 0036). Helix reversed
  it: IEEE gives the same answer from every kind of number container, and
  `inf` is a value programs test for.
- **Panicking when `/` meets an int beyond 2⁵³.** It would make `/` fail
  where an approximate float answer is what was asked for. `//` exists for
  exact answers.
- **`//` and `%` on floats.** C's `fmod` sign rules differ from the integer
  ones. A float program that needs them gets a named method, decided when
  one does.

## Consequences

- No change to generated code. This records what the compiler does, adds
  the compile error for a literal zero divisor, and pins each rule with a
  golden (`division.fc`, `err_division.fc`).
- C programmers meet one surprise, `7 / 2`, and the type checker catches
  every case where it would matter.
- Shifts are settled with the bitwise operators (roadmap phase 1).
