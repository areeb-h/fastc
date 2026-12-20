---
title: int
description: Methods on int and the fixed-width integer types.
status: number_min_max, wrapping_arithmetic
---
`int` is a 64-bit signed integer; `i8`, `i16`, `i32`, `byte`, `u16`, `u32` and `u64` have fixed widths. Arithmetic panics on overflow; `wrapping_*` methods don't. Convert with `.to_float()`, or `.to(T)` between integer types. See [Values and types](../language/types.html).

@example types/numbers.fc run
