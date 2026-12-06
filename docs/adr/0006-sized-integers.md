# ADR 0006: Sized integers and `byte`

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

C interop (phase 4) passes `int32_t`, `uint8_t` buffers and so on; network
and file data is bytes. Design §3 lists exact widths with no implicit
conversions. Helix wrapped integers silently and its audit flagged it.

## Decision

1. The integer types are `int` (64-bit), `i8`, `i16`, `i32`, `u16`, `u32`,
   `u64` and `byte` (unsigned 8-bit). `byte` is the only name for an
   unsigned 8-bit integer; there is no `u8` and no `i64`, so each width has
   one name.
2. Arithmetic and comparison take two operands of the same type and give
   that type. `+ - *` panic when the result leaves the type's range, as they
   do for `int`. `//` and `%` are euclidean, and dividing by zero panics.
   `/` gives a `float`, as it does for `int`.
3. Mixing types is a compile error that names the fix: `a + b.to(i32)`.
4. An integer literal takes the type its context expects when there is one,
   and a literal that doesn't fit is a compile error. Otherwise it is `int`.
5. `x.to(T)` converts between integer types and panics when the value
   doesn't fit; `x.wrap(T)` keeps the low bits (two's complement). Every
   integer type has `to_float()`; `float.to_int()` stays as it is.
6. Arrays of a sized type are packed: `[byte]` uses one byte per element.
7. Bitwise operators are not part of this ADR; they get their own.

```
port: u16 = 8080
b: byte = 200
next = b + 100           # panics: 300 doesn't fit in a byte
low = (300).wrap(byte)   # 44
n = port.to(int) * 2
```

## Rejected alternatives

- **Implicit widening (`i32 + int`).** C's promotion rules are where its
  integer bugs come from, and the rule is a second thing to learn.
- **`u8` as well as `byte`.** Two names for one type (design §2).
- **Wrapping arithmetic for the unsigned types.** The same silent wrap Helix's
  audit flagged; `wrap` says it out loud.

## Consequences

Each width needs checked arithmetic helpers and a runtime type descriptor.
Phase 4 maps these types directly onto C's fixed-width types.
