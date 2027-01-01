---
title: Sum types and match
description: Sum types, exhaustive match, guards, literals and ranges, record and positional patterns, match values and arms that jump.
status: positional_patterns, match_block_values, match_arm_jumps
---
A sum type is one of several variants, each with its own fields (or none):

@example sums/shapes.fc run

## match

- `match value { pattern => result … }`, one arm per line.
- A `match` must cover every case; one that doesn't is refused, and so is an arm that can never be reached.
- Patterns: a variant with its fields (`Circle(r)`), a literal (`0`, `"GET"`, `'a'`), a range (`3..=9`, `'0'..='9'`), alternatives (`1 | 2`), a name that binds anything, `_` for anything, and tuples of patterns.
- A **guard** follows a pattern: `x if x < 0 => …`.
- A name in a pattern makes a new binding; to compare with an existing value, use a guard (`v if v == id => …`). The checker says so when you shadow one by mistake.

## Patterns

@example sums/patterns.fc run

- Bare names match a record's or variant's fields **by position** and must list every field (`_` to skip one) (Preview).
- `Name(field: pattern)` or `Name(field:)` matches **by name** and may list some fields. The two styles don't mix.
- A record pattern also unpacks in `for` and `=`: `for Point(x, y) in points`, `Point(x, y) = p`, `mut Point(x, y) = p`. Inside those, only names, `_`, tuples and records are allowed. A variant of a sum type might not match, so `Circle(r) = shape` is refused: use `match`.
- Variants of an imported sum type match by their bare names (`Circle(r)` against `shapes.Shape`), or qualified as they're built (`shapes.Circle(r)`, experimental), which tells apart two errors with one case name: `net.Denied => …`, `fs.Denied(path:) => …`.

## match as a value

@example sums/match-values.fc run

- An arm is `pattern => value` or `pattern => { statements }`. In a `match` used as a value, a block arm gives its last line (Preview).
- An arm may be a jump directly: `0 => continue`, `_ => fail NotFound(n)`, `0 => return sum`, `-1 => break` (Preview).
- A `match` on a line of its own ignores its arms' values; binding a `match` whose block arm gives nothing is refused.
- An assignment needs a block arm:

@example sums/arm-assign.fc error

## Optionals in conditions

`if let x = optional { … } else { … }` runs the first block with the value when there is one. It is the form the checker suggests for an optional, which isn't compared with `none`. See [Errors and optionals](errors.html#optionals).
