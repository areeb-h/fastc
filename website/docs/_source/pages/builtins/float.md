---
title: float
description: Methods on float, Fastc's IEEE 754 64-bit floating-point type.
status: number_min_max
---
A `float` is an IEEE 754 binary64. `round` rounds halves away from zero, `floor` toward negative infinity, `ceil` toward positive infinity and `trunc` toward zero; each returns a `float`. Ordering comparisons and `min`/`max` panic on NaN. More functions, under C's names, are in [std.math](../std/math.html).

@example std/math.fc run
