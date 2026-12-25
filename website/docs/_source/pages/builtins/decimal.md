---
title: decimal
description: Methods on exact decimals, decimal[P, S].
status: exact_decimals
---
`decimal[P, S]` holds up to P digits, S of them after the point, exactly. The methods below are shown on `decimal[18, 2]`. `P`, `S` and `scale:` are numbers written in the source, since they decide the result's type, and `mode:` is one of `HalfEven`, `HalfUp`, `HalfDown`, `Up`, `Down`, `Ceiling` and `Floor`. An array of decimals has `sum()`, and `str` and `int` have `to_decimal(P, S)`. See [Exact decimals](../language/types.html#exact-decimals).

@example types/decimals.fc run
