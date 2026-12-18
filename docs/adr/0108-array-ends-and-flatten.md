# ADR 0108: An array's ends, `xs.first()` and `xs.last()`, and `xs.flatten()`

- **Status:** Accepted 2026-12-15; implemented; Preview since 2026-12-18
  (`array_ends`, ADR 0070 batch 3; exit checks below)
- **Date:** 2026-12-15
- **Builds on:** ADR 0049 (slices and `xs[-1]`), ADR 0057 (std.http's
  route tables and their `flatten`), ADR 0090 (`contains`, the last
  method added to arrays)
- **Batch item:** B6.4 (`docs/next-batches.md`)

## Context

The v0.2.0 agent trial looked for `.first()` and `.last()` on an array
and for `flatten()` on an array of arrays. None existed. What it had:

- `xs[0]` and `xs[-1]`, which panic on an empty array, so each use
  needs a `xs.count() > 0` test in front of it;
- `xs.find(_ => true)` for the first element, a lambda to say "first",
  and no counterpart for the last;
- std.http's `flatten`, which joins route tables only
  (`[[Route[S, E]]]`); for any other array of arrays, a loop with
  `append`.

## Decision

On an array `xs: [T]`:

- `xs.first()` gives `T?`: the first element, or `none` when `xs` is
  empty. `xs.last()` gives the last the same way.
- `xs.flatten()`, when `T` is itself an array `[U]`, gives `[U]`: the
  inner arrays' elements in order. `[[1, 2], [], [3]].flatten()` is
  `[1, 2, 3]`. It joins one level: `[[[1]], [[2]]].flatten()` is
  `[[1], [2]]`.

```
xs = [3, 1, 4]
print(xs.first(), xs.last())          # 3 4
if let n = names.first() {
    print(n)
}
rows = [[1, 2], [], [3]].flatten()    # [1, 2, 3]
```

The rules:

- **The receiver is evaluated once.** `counted().last()` calls
  `counted` once. `first` and `last` are the receiver bound once, its
  count tested, then `xs[0]` or `xs[-1]`, which can't fail after the
  test. So they never panic and add no runtime code.
- **Not on an array of optionals.** On `[T?]`, `first()` would give
  `T??`, where `none` could mean an empty array or a first element that
  is `none`. That is refused, naming both meanings, with the help
  showing the count test and the index. (`find` has the same ambiguity
  today; it isn't changed here.)
- **`flatten` only on an array of arrays.** On anything else it is
  refused: "`.flatten()` joins an array of arrays; this is [int]".
- **Names a program or a module already uses keep their meaning.** The
  methods apply only when no function of the name takes the receiver.
  std.http's `flatten` on route tables is still the one called, so the
  route checks and the OpenAPI listing that know it are unchanged. A
  program's own `fn first(points: [Point])` is still called by
  `points.first()`. No existing program changes meaning.
- **`flatten` copies once.** The runtime sums the inner counts, checks
  the total can be allocated (a total past the address space panics
  naming `flatten`), allocates once, copies each inner array's
  elements, and retains them when the element type holds references.
  The arrays given are not changed.

`fastc docs` lists `first` and `last` for its array receivers
(`[int]`, `[str]`, …). A refused method's help lists them for arrays
whose elements aren't optional, and `flatten` for arrays of arrays,
which `fastc docs` has no receiver for.

## Alternatives

- **Panicking `first()` and `last()`**, like `xs[0]`. Rejected: the
  index already panics, and the reason to want a method is the empty
  case. An optional makes that case visible where it is used.
- **`first(n)` and `last(n)` taking a count.** `xs.take(n)` already
  gives the first n. A count would change the result type with an
  argument. Not now; a slice `xs[-n..]` gives the last n.
- **`flatten()` joining every level.** The result type would depend on
  how deep the nesting is, and joining one level is what the trial and
  route tables need. Rejected.
- **`concat()` or `join()` instead of `flatten()`.** `join` already
  means joining strings with a separator (`[str].join(sep)`), and
  std.http's `flatten` already says this for route tables. Same word,
  same meaning.
- **Moving std.http's `flatten` onto the new method.** Possible later.
  It is a `builtin fn` the route checks know by name, and changing that
  here would touch route checking for no gain to programs.

## Consequences

- Three methods on arrays, in the language spec (experimental at first,
  Preview since ADR 0070 batch 3).
- `first` and `last` are written by the checker from existing parts
  (bind, count, index, optional), so ownership and bounds analysis see
  what they already handle. `flatten` adds one runtime function,
  `fc_arr_flatten`, run under AddressSanitizer and the leak tracker by
  the golden tests' debug builds.
- The self-hosted checker doesn't know these methods yet; a file that
  uses them is outside what it compares, as for other methods it
  hasn't ported.

## Tests

- `tests/golden/array_ends.fc`: values, empty arrays, the receiver
  evaluated once, strings (retained elements), records, `flatten` of
  empty and nested arrays, and a program's own `first` taking
  precedence.
- `tests/golden/err_array_ends.fc`: an argument given, `flatten` on a
  flat array, and `first` and `last` on `[int?]`.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its rules and Tests
section, each is met or replaced:

- Values, empty arrays, strings (retained elements), records
  (`tests/golden/array_ends.fc`, debug with the sanitizers and leak
  tracker, and release).
- **The receiver evaluated once** (`array_ends.fc`'s `counted()`).
- **`flatten` copies once:** empty inner arrays, an empty outer array,
  and three levels flattened one at a time (`array_ends.fc`).
- **A program's own `first` keeps its meaning** (`array_ends.fc`).
- **Refusals:** an argument given, `flatten` on a flat array, and
  `first` and `last` on `[int?]` (`tests/golden/err_array_ends.fc`).
- **Deviation: the address-space panic of `flatten`** has no fixture.
  Reaching it needs inner arrays whose counts sum past what can be
  allocated, which no test machine can build; the check is in
  `fc_arr_flatten` and stays untested.
- **Correction:** Consequences said "in the language spec" before the
  spec said anything; the spec states the three methods since this
  revision (Collections and ownership).
- No formatter test: a method call has no syntax of its own. std.http's
  `flatten` keeping its meaning is std.http's part.
