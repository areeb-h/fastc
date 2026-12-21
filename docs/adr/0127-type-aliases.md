# ADR 0127: Type aliases

- **Status:** Proposed 2026-12-20. Nothing here is implemented; the
  examples are the intended surface and have not been compiled.
- **Date:** 2026-12-20
- **Builds on:** ADR 0058 (generics), ADR 0086 (`decimal[P, S]`),
  ADR 0113 (the module contract), ADR 0116 (import aliases)

## Context

Fastc has import aliases (`import std.json as j`) but no way to name a
type. Decimal code repeats `decimal[18, 2]` in every field, parameter
and result, and a change from 2 to 4 decimals means editing each one.
Long generic types (`{str: [(Uuid, decimal[18, 2])]}`) and function
types (`fn(Request) -> Response fails HttpError`) repeat the same way.

A record with one field (`type Amount(value: decimal[18, 2])`) makes a
new type, not a name for an existing one. It loses the decimal's
operators and literals and needs `.value` everywhere. That is right when
the types must not mix (money in different currencies, ADR 0086's
follow-up), and wrong when the goal is only a shorter name.

## Decision

### 1. Syntax

```fastc
alias Amount = decimal[18, 2]
alias Rate = decimal[12, 6]
export alias Handler = fn(Request) -> Response fails HttpError
alias Index[T] = {str: [T]}

fee: Amount = 2.50
fn convert(a: Amount, r: Rate) -> Amount = (a * r).round(cents).fit(18, 2)
# a * r is decimal[30, 8]; round(cents) gives decimal[25, 2]; fit(18, 2) narrows,
# panicking if the value has more than 16 integer digits (try_fit fails instead)
```

- `alias NAME = TYPE` and `export alias NAME = TYPE` at the top level,
  starting their line. A generic alias takes type parameters
  (`alias Index[T] = {str: [T]}`) and constraints as a generic type does.
- `alias` is a keyword only there: at the start of a top-level line,
  before a name and `=`. Elsewhere it stays an ordinary name; the
  self-hosted compiler uses `alias` as a variable and a field.

### 2. Meaning: a second name, not a new type

- An alias *is* its type. `Amount` and `decimal[18, 2]` are the same
  type everywhere: assignment, arguments, generics, interfaces,
  operators, literals, JSON, SQL columns and `==`. The checker replaces
  the alias when it reads the type, before any other rule applies.
- Types that must not mix stay records or sum types. The guide says so
  next to aliases, with the money example.
- An alias can name any type expression, including decimals, arrays,
  maps, optionals, tuples, function types and applied generics. It can't
  name a module.

### 3. Refusals

Refused when compiling, each with an error golden:

- an alias that refers to itself, directly or through other aliases
  ("`A` is defined through itself: A → B → A");
- a name already taken by a type, alias or function in the module;
- type parameters the alias doesn't use;
- an alias used with the wrong number of type arguments;
- an exported alias of a type the module doesn't export;
- `alias X = Y` where `Y` is a constructor or variant, not a type.

An alias changes no rule. Ownership, borrowing, `Secret` and other
sensitive-data rules, generic bounds, interfaces and visibility apply to
the type it names exactly as if that type were written: an exported
alias of a private type is refused, and an alias of a `Secret` type is
as unloggable as the type. An alias has no runtime representation.

### 4. Tools show both names

Errors, hover and `fastc symbols` show the name written, with the full
type the first time in a message: "expected `Amount` (`decimal[18, 2]`),
found `decimal[18, 4]`". `fastc docs` lists a module's exported aliases
with their types. An exported alias is part of the module's contract
(ADR 0113): changing what it names changes the module's API.

## Alternatives considered

- **`type Amount = decimal[18, 2]`:** `type X = A | B` already declares a
  sum type, and `type X = Y` would be read as a sum with one variant `Y`.
  Making one form mean two things would hurt more than a new word costs.
- **A new type with operators passed through** (a "newtype"): useful for
  money, and covered by records with ADR 0120 operators and later by
  ADR 0086's money ADR. It's a different feature. Aliases are transparent:
  with `alias USD = decimal[18, 2]` and `alias EUR = decimal[18, 2]`, a
  `USD` value passes where an `EUR` is expected, because both are the
  same type. Keeping currencies apart is docs/next-batches.md 9.3's money
  types, not aliases.
- **No aliases, constants for scales:** decimal scales are part of the
  type, so a constant can't stand in for `decimal[18, 2]`.

## Consequences

- Parser (Rust and the `compiler/` port), the module loader's exports,
  the checker's type reading, `fastc symbols`, `fastc docs`, hover, the
  editor grammar and the formatter change in one slice.
- The self-host symbols and parser scripts compare the new declarations.
- The guide gets an "aliases or records?" entry; the decimal recipes use
  aliases.

## Slices

1. **A1:** non-generic aliases, exports, refusals and tool output.
2. **A2:** generic aliases.
