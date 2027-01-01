---
title: Arrays, maps and tuples
description: Arrays, slices, membership, sorting, maps, tuples, tuple assignment and collection pipelines.
status: collection_pipelines, array_slices, array_contains, array_ends, array_sort, array_truncate, tuple_assignment
---
Collections are values. Assigning one to another binding shares its storage until either changes, and then the one that changes is copied first (copy-on-write), so the other keeps its value. You never see aliasing.

## Arrays

@example collections/arrays.fc run

- `[1, 2, 3]` is a `[int]`. An empty array needs its type: `xs: [str] = []`.
- `xs[i]` reads an element; `xs[-1]` is the last. An index out of range panics.
- `push` adds one element to a `mut` array, `append` adds an array, `pop` removes and returns the last, `truncate(n)` keeps the first `n` (Preview; a negative `n` panics).
- `xs[a..b]`, `xs[a..]` and `xs[..b]` slice (Preview). Out of range panics; bounds are never negative literals. A slice of 64 bytes or more shares its source and keeps all of it alive.
- `x in xs`, `x not in xs` and `xs.contains(x)` test membership with `==` (Preview). Elements must support `==`, so generic code writes `[T: Eq]`.
- `xs.first()` and `xs.last()` give `T?`, `none` when empty (Preview; refused on `[T?]`).
- `xs.flatten()` joins `[[T]]` into `[T]`, one level.
- `xs.sort()` sorts a `mut` array in place by `<`, and `xs.sort(a..b)` only the elements at `a` up to `b - 1` (Preview): no copy, not stable, NaN panics. `xs.sort_by(key)` gives a stable sorted copy.
- `[0].repeat(n)` makes `n` copies, `xs.take(n)` the first `n`.

Every method, with its signature: [Arrays](../builtins/array.html).

## Maps

@example collections/maps.fc run

- `{K: V}` is a map; `{}` is an empty one when its type is known. Keys must be `Hash`: numbers, strings, `bool`, and records and tuples of those.
- `m[k]` reads a value and **panics** when the key is missing; `m.get(k)` gives `V?`. `m[k] = v` adds or replaces.
- `m.remove(k)` gives the removed value as `V?`. `m.contains(k)` and `k in m` test for a key.
- Maps keep insertion order: `for (k, v) in m`, `m.keys()`, `m.values()` and `m.pairs()` follow it. `==` ignores order.

All methods: [Maps](../builtins/map.html).

## Tuples

@example collections/tuples.fc run

- `(1, "one")` is an `(int, str)`; read the parts with `.0`, `.1`.
- `(a, b) = pair` unpacks; the names take their types from the value. `mut (a, b) = …` declares both mutable.
- **Tuple assignment** (Preview) assigns existing `mut` names and places, reading every value before anything changes: `(a, b) = (b, a + b)` and `(xs[i], xs[j]) = (xs[j], xs[i])` need no temporary.

## Pipelines

@example collections/pipelines.fc run

- `filter`, `map`, `reduce`, `sum`, `count`, `any`, `all`, `find`, `enumerate` and `take` chain.
- In a short lambda, `it` is the element: `orders.filter(it.qty >= 3)`. Or name the parameter: `o => o.qty`.
- A lambda's parameters are names; read a tuple by field, `pairs.map(p => p.0)`.
- A chain of `filter` and `map` ending in `sum`, `count`, `reduce`, `any`, `all` or `find` runs as one loop with no temporary arrays when every lambda only reads its parameter, fields, captured values and literals. There's no syntax for this, and results don't change; `fastc explain resources` reports each chain as `fused` or `kept`, with the reason. See [Performance](../guides/performance.html).

## Values, not references

@example ownership/values.fc run

The compiler counts references and copies only when a shared value is changed. It also removes many of those counts when it can prove them unnecessary; see [Ownership and memory](ownership.html).
