---
title: Generics
description: Generic functions and types, constraints, explicit type arguments, and giving constraints up with without.
status: generic_functions, generic_types, explicit_type_arguments, without_constraints
---
## Generic functions

@example generics/functions.fc run

- Type parameters are uppercase names in brackets after the function's name: `fn first[T](xs: [T]) -> T?`.
- They are inferred from the arguments (a lambda argument's result counts) or from where the result goes.
- Or name them in the call, the bracket touching the name: `first[int]([])`, `xs.first[int]()`, `decode[Todo](text)?`. A type parameter used by neither the parameters nor the result must be named: `fn zero[T]() -> int`, called `zero[int]()`.
- Constructors, extern functions, function values and built-in methods take no type arguments: annotate instead, `p: Page[int] = Page(items: [])`.

## Constraints

A constraint follows a colon; join several with `+`: `[T: Ordered + Show]`.

| Constraint | Allows |
|---|---|
| `Eq` | `==` and `!=` |
| `Ordered` | `<`, `>`, `<=`, `>=`, `sort`; implies `Eq` |
| `Hash` | use as a map key; implies `Eq` |
| `Show` | `print` and interpolation |
| `Encode`, `Decode`, `Data` | written as JSON, read from JSON, both (through std.json) |
| `Log` | written by std.log (operational diagnostics) |
| `Add`, `Sub`, `Mul`, `Div`, `Rem`, `Neg` | the operator (experimental; see [Operators](interfaces.html#operators-for-your-types)) |
| an interface | its functions: see [Interfaces](interfaces.html) |

A generic body may do only what its constraints allow, and its errors are reported once, at the declaration. Each set of type arguments a program uses is compiled as one copy (no boxing, no run-time type information), at most 1000 per function.

## Generic types

@example generics/types.fc run

- `type Page[T](items: [T] = [])`, `type Tree[T] = Leaf | Node(children: [Tree[T]], value: T)`.
- Type arguments are inferred when a value is built; write them in a type (`Page[int]`) when nothing else says, as for `Leaf` or `Page()`.
- Each type parameter must appear in a field. A type can't hold itself directly: put recursive parts in an array.

## Giving abilities up: without

A type gives built-in abilities up after its fields (Preview): `type Hash(text: str) without(Encode, Eq)` can be decoded but not sent or compared. A type holding one, such as `[Hash]` or a record with a `Hash` field, gives them up too. The names are `Encode`, `Decode`, `Data`, `Eq`, `Hash`, `Log` and `Show`. std.secret's `Secret[T]` is `opaque without(Data, Eq, Hash, Log)`. See [Type clauses](type-clauses.html).
