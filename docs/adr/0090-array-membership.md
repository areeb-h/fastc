# ADR 0090: Array membership, `xs.contains(x)` and `x in xs`

- **Status:** Accepted 2026-12-14; implemented; Preview since 2026-12-18
  (`array_contains`, ADR 0070 batch 3; exit checks below)
- **Date:** 2026-12-14
- **Revised by:** ADR 0133 (2026-12-26): `x in xs` evaluates `x` first;
  `xs.contains(x)` keeps the order below
- **Builds on:** ADR 0008 (equality), ADR 0072 (SH2c, the self-hosted
  declaration parser, which found the gap)

## Context

`x in s` and `x not in s` lower in the parser to `s.contains(x)` and its
negation. Strings and maps had `contains`; arrays did not. So the
membership test a program reaches for first on a list,

```
if name in tests {
    error(p, at, "duplicate test name")
}
```

was refused with "[str] has no method `contains`". Porting the
declaration parser to Fastc hit it twice: duplicate test names, and
duplicate names in an import list. The only spelling left was
`tests.any(t => t == name)`, a lambda to say what `in` already says.
The owner's direction is to fix gaps like this in the language, not
around them.

## Decision

An array `xs: [T]` has `xs.contains(x)`, which takes one `T` and gives
`true` when some element `== x`. Because membership lowers to
`contains`, `x in xs` and `x not in xs` work on arrays too.

```
keywords = ["fn", "type", "test"]
print("fn" in keywords, "let" not in keywords)   # true true
print([1, 2, 3].contains(4))                     # false
```

- **Equality is `==`'s.** The elements are compared the way `==`
  compares them: strings by bytes, records, sums, tuples and nested
  arrays by value, floats by IEEE `==` (`nan` is in no array).
- **The same refusals as `==`.** Arrays of functions or handles, of a
  type declared `without(Eq)`, and of a type parameter without an `Eq`
  bound are refused, with the message and help `==` gives for that
  type. Generic code writes `[T: Eq]`.
- **One argument, of the element type.** `[1].contains("a")` is a type
  mismatch, and `xs.contains()` is refused with a hint.
- **Order and cost.** The array is evaluated, then the value; the
  search stops at the first equal element. It is a linear scan that
  allocates nothing, and is not an effect beyond its operands' own.

`fastc docs "[str]" --json --signatures` lists `contains` with
`"constraints":"T must support =="`.

## Consequences

- Membership reads the same for strings, maps and arrays.
- A set-like lookup on a large array stays linear; a map remains the
  structure for that (ADR 0013).
- Implementation: `Builtin::ArrContains` in the checker (`call.rs`; the
  `==` refusals move to one `eq_refusal` helper in `expr.rs` that both
  use), and a loop over `compare(Cmp::Eq, …)` in `emit_c`.

## Validation

- `tests/golden/array_contains.fc`: strings, ints, floats, records,
  sums, nested arrays, tuples, a generic `[T: Eq]` function, an empty
  array, an owned temporary as the value; clean under `--debug`
  (AddressSanitizer and the leak tracker).
- `tests/golden/err_array_contains.fc`: functions, `without(Eq)`, a
  type parameter without `Eq`, a mismatched argument, a missing one.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its decision and
Validation section, each is met:

- **Equality is `==`'s:** strings, ints, floats, records, sums, nested
  arrays and tuples, an empty array, an owned temporary as the value,
  clean in debug (sanitizers, leak tracker) and release
  (`tests/golden/array_contains.fc`).
- **`nan` is in no array,** not even `[nan]`, in both spellings
  (`array_contains.fc`).
- **Order:** the array, then the value, for `xs.contains(x)` and
  `x in xs` alike (`array_contains.fc`, and
  `tests/golden/evaluation_order.fc`). The language spec states it:
  `x in c` is `c.contains(x)`, so `c` comes first, for arrays, strings
  and maps.
- **Refusals:** functions, `without(Eq)`, a mismatched argument, a
  missing one (`tests/golden/err_array_contains.fc`).
- No formatter test: `in` and a method call add no syntax.
- **Part of another item:** the generic `has[T: Eq]` case and the
  "type parameter without `Eq`" refusal are generic functions' part
  (ADR 0058) and follow `generic_functions`' level.
