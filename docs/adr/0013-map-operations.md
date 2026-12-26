# ADR 0013: Map operations

- **Status:** Accepted
- **Date:** 2026-12-06
- **Builds on:** [ADR 0003](0003-maps.md), which settles order, hashing,
  missing keys and value semantics.

## Context

ADR 0003 decides what a map is. This ADR fixes what code can do with one,
so phase 2 builds a fixed list, as ADR 0010 did for strings. Helix's maps
grew their API one program at a time, and its `for` over a map gave
`(k, v)` in one engine and `k` in another.

## Decision

### Writing maps

- The type is `{K: V}`. A literal is `{"a": 1, "b": 2}`; `{}` is an empty
  map and, like `[]`, takes its type from where it goes
  (`mut m: {str: int} = {}`). A key written twice in one literal is an
  error.
- **Keys** are the integer types, `str`, `bool`, and tuples and records
  made only of those. ADR 0003 named `int` and `byte`; every integer type
  hashes exactly, so all are allowed. Floats are refused (NaN), and so are
  arrays, maps, optionals and sum types.

### Operations

m is a map with n entries. Every operation that changes a map needs it in
a `mut` place, as `push` does.

| Operation | Gives | Cost | Fails how |
|---|---|---|---|
| `m[k]` | `V` | O(1) | panics if `k` is absent; the message shows a number or `bool` key, and no other, which may hold text a client sent (2026-12-26) |
| `m[k] = v` | — | O(1) amortized | — ; inserts, or replaces in place, keeping the entry's position |
| `m[k] += 1`, `m[k].f = x`, `m[k].push(x)` | — | O(1) | panics if `k` is absent (ADR 0003) |
| `m.get(k)` | `V?` | O(1) | `none` if absent |
| `m.contains(k)` | `bool` | O(1) | — |
| `m.remove(k)` | `V?`, the removed value | O(1) amortized | `none` if absent |
| `m.count()` | `int` | O(1) | — |
| `m.keys()`, `m.values()`, `m.pairs()` | `[K]`, `[V]`, `[(K, V)]` in insertion order | O(n) | — |
| `m == m2` | `bool` | O(n) | — ; the same keys with equal values, in any order |

- **Printing** shows entries in insertion order: `{"a": 1, "b": 2}`, and
  `{}` when empty.
- **Loops** say what they walk: `for k in m.keys()`,
  `for v in m.values()`, `for (k, v) in m.pairs()`. Like the string loops
  of ADR 0010, these walk the map without building the array, over the map
  as it was when the loop began. `for x in m` is an error that names the
  three.
- **Limits:** a map holds at most 2³² − 2 entries; one more panics, never
  an abort.

### Hashing

- The seed is 16 random bytes from `getentropy`, read when the program
  makes its first map. If the system can't provide them, the program
  panics rather than hash with a guessable key.
- Each key type hashes through its descriptor: integers by value, strings
  by length and bytes, tuples and records field by field, so `("ab", "c")`
  and `("a", "bc")` differ.
- The function is chosen by measuring k7 (ADR 0003, point 2); the numbers
  are in `bench/hashing.md`.

### What wordfreq needs besides maps

`xs.take(n)` on an array gives its first n elements, or all of them if
there are fewer; a negative n panics. Design §0's `top_words` ends with it,
and a slice (`xs[..n]`) would panic when there are fewer than n words.

## Rejected alternatives

- **`for (k, v) in m`.** Python walks keys, Go walks pairs, Helix walked
  both depending on the engine. Naming the method costs a few characters
  and leaves no question.
- **Order-sensitive `==`.** Two maps with the same entries are the same
  mapping; insertion order is how they print, not what they hold.
- **`m.has(k)`, `m.len()`, `m.insert(k, v)`, `m.delete(k)`.** One verb per
  concept: `contains` and `count` are the string and array verbs, and
  `m[k] = v` is the only way to insert. The checker suggests each.
- **A sorted map type.** `m.pairs().sort_by(…)` gives sorted output when
  it's wanted.

## Consequences

- Maps get goldens for every operation, a panic golden for a missing key,
  and n vs 4n tests for Helix's four shapes: a map in a local, in a record
  field, in an array, and a map of maps.
- Places reach into maps (`st.index[k].count += 1`), using the same walk
  as arrays: each map on the path is made unique before it changes.
