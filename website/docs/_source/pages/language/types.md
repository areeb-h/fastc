---
title: Values and types
description: Integers of every width, floats, booleans, conversions, checked and wrapping arithmetic, and module constants.
status: number_min_max, wrapping_arithmetic, exact_decimals, module_constants
---
## The built-in types

| Type | What it holds |
|---|---|
| `int` | a 64-bit signed integer |
| `i8`, `i16`, `i32`, `byte`, `u16`, `u32`, `u64` | fixed-width integers (`byte` is an unsigned 8-bit integer) |
| `float` | an IEEE 754 64-bit float |
| `decimal[P, S]` | an exact base-10 number: see [Exact decimals](#exact-decimals) |
| `bool` | `true` or `false` |
| `str` | UTF-8 text: see [Strings](strings.html) |
| `[T]` | an array: see [Arrays, maps and tuples](collections.html) |
| `{K: V}` | a map, in insertion order |
| `(A, B)` | a tuple |
| `T?` | an optional: a `T` or `none`; see [Errors and optionals](errors.html#optionals) |
| `fn(A) -> R` | a function value: see [Functions](functions.html#function-values) |

You define records and sum types with `type`: see [Records](records.html) and [Sum types](sum-types.html).

## Numbers

@example types/numbers.fc run

- `/` always gives a `float`, even for two ints, so whole numbers above 2^53 may be rounded before it divides. `//` divides integers and `%` is its remainder; both are Euclidean, so the remainder is never negative: `-7 % 2` is `1`, `-7 // 2` is `-4` and `7 // -2` is `-3`.
- Ints and floats don't mix: convert with `x.to_float()`, `f.to_int()`, or `x.to(T)` for a fixed-width type (`b.to(int)`, `n.to(u64)`).
- Integer literals take their type from where they're used, so `v: u64 = 0` and `v * 10` need no conversion. Hex `0x1F`, binary `0b1010` and `_` separators are allowed.
- `a.min(b)` and `a.max(b)` are methods (Preview): `at.max(0).min(n)` clamps. The other value takes the receiver's type, ties give the receiver, and NaN panics.
- Floats have `abs`, `floor`, `ceil`, `round` (halves away from zero), `trunc` and `sqrt`. More functions are in [std.math](../std/math.html).
- Ordering comparisons (`<`, `>`, …) panic on NaN; `==` and `!=` don't. Test with `math.is_nan(x)`.

## Overflow is checked

Integer `+`, `-` and `*` panic on overflow, as do a shift outside the width and a division by zero:

@example types/overflow.fc run exit=101

### Wrapping arithmetic

@status wrapping_arithmetic

For hashes and random number generators that overflow on purpose, `a.wrapping_add(b)`, `wrapping_sub`, `wrapping_mul` and `a.wrapping_neg()` give the result modulo 2^bits of the receiver's type (two's complement for signed types) and never panic:

@example types/wrapping.fc run

## Exact decimals

@status exact_decimals

`decimal[18, 2]` holds up to 18 digits, 2 of them after the point, exactly: amounts of money, rates, doses. It never goes through a float. The first number is at most 38.

@example types/decimals.fc run

- **Literals.** `0.075d` is a decimal anywhere. Where a decimal is expected, or beside one, the `d` isn't needed.
- **`+`, `-` and `*` are exact.** The compiler gives the result a type wide enough for every value, so they can't overflow. A result that would need more than 38 digits is a compile error.
- **Rounding is always written.** `x.round(scale: 2, mode: HalfEven)`; the modes are `HalfEven`, `HalfUp`, `HalfDown`, `Up`, `Down`, `Ceiling` and `Floor`. There is no `/`: use `x.div(y, scale: 2, mode: HalfUp)`, which panics when `y` is zero. `checked_div` gives `none` instead.
- **Narrowing is checked.** `x.fit(18, 2)` panics when the value has too many digits; `x.checked_fit(18, 2)` gives `none`.
- **From text.** `text.to_decimal(18, 2)` gives an optional, `none` for anything it would have to round.
- **Floats don't mix in.** A float value beside a decimal is an error. `x.to_float()` converts, inexactly.
- **JSON is exact.** `encode` writes a number with all its digits, `149.90`. `decode` reads the digits, never a float, and fails when the type can't hold them exactly. Forms, command-line options and query parameters work the same way.

SQL, path parameters and C declarations don't take decimals yet: the compiler refuses them. Send text, or `x.units()`, the integer count of the last digit.

## Constants

@status module_constants

`const NAME = value` at the top level of a file names an `int`, `float`, decimal, `bool` or `str` computed when compiling, from literals, other constants and operators. With its type written, a constant may be an exact-width integer, such as a hash multiplier past `int`'s range: `const K: u64 = 13787848793156543929`.

@example types/constants.fc run

A constant isn't assignable and isn't a pattern (compare with a guard, `x if x == LIMIT => …`), and no local may take its name. `export const` makes it visible to other modules.

## Equality, ordering and printing

- `==` and `!=` work on numbers, strings, arrays, maps (ignoring order), tuples, optionals, records and sum types, field by field. Function values can't be compared.
- `<` and the other orderings work on numbers and strings. Records have no `<` (std.uuid's `Uuid` is the one exception, ordered by its bytes).
- `print` and string interpolation work on every type that is `Show`, which is every type unless it gives that up with `without(Show)`: see [Type clauses](type-clauses.html).

These are the built-in constraints a generic function can ask for: `Eq`, `Ordered`, `Hash` and `Show`. See [Generics](generics.html#constraints).
