# ADR 0005: Tuples and destructuring

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Maps hand out `(key, value)` pairs, `split_once` returns two strings, and
`sort_by` needs multi-key sorts (design §3). Helix grew destructuring three
times in a week (Helix ADR 0046, 0053); design §5 asks for the full form on
day one.

## Decision

1. `(a, b)` builds a tuple of two or more values; `(x)` is grouping. There is
   no one-element or empty tuple. The type is written `(A, B)`.
2. Tuples are values like records: compared with `==`, printed as
   `(1, "a")`, and released by generated code. Fields are `t.0`, `t.1`.
3. Tuples are **ordered lexicographically** when every element type is
   ordered (`int`, the sized integers, `float`, `str`, tuples of these).
   That gives multi-key sorts: `sort_by(p => (-p.1, p.0))`.
4. A tuple pattern `(p, q)` works in `match`, nested at any depth, and in
   two binding positions: `(a, b) = pair` and `for (k, v) in pairs`.
   A binding position takes only patterns that can't fail: names, `_`
   and tuples of those. Anything else needs `match`. (This ADR first
   listed lambda parameters as a third position; that was never
   implemented. A lambda's parameters are names, typed or not since
   ADR 0116, and a tuple argument is read by field:
   `pairs.map(p => p.0 + p.1)` or `(p: (int, int)) => p.0 + p.1`.)
   (ADR 0102 lets the statement form also assign existing `mut` names
   and places, `(a, b) = (b, a + b)`, and declare mutable names,
   `mut (a, b) = …`. ADR 0055's revision of 2026-12-18 adds record
   patterns, `Point(x, y)`, to `=` and `for`, since a record always
   matches.)
5. `for (i, x) in xs.enumerate()` walks the array with no tuple array built.
   `xs.enumerate()` elsewhere returns `[(int, T)]`.

```
(name, age) = ("ada", 36)
for (i, w) in words.enumerate() { print("{i}: {w}") }
match point {
    (0, 0) => "origin"
    (x, 0) => "on the x axis at {x}"
    _ => "elsewhere"
}
```

## Rejected alternatives

- **Tuple types as records with generated names.** Error messages would show
  names the user never wrote.
- **`let (a, b) = …` with a keyword.** fastc declares by `=` (design §2);
  destructuring follows the same rule.

## Consequences

Tuples are the first structural type: `(int, str)` is the same type wherever
it is written. They share the generated helpers of `T?` (one C struct per
distinct tuple type).
