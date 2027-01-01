---
title: Interfaces and operators
description: Interfaces as constraints, functions sharing a name, and arithmetic operators on your own types.
status: interfaces, shared_function_names, operators_for_user_types
---
## Interfaces

@example interfaces/shapes.fc run

- `interface Shape { fn area(self) -> float }` lists functions; each one's first parameter is `self`, without a type.
- A type satisfies an interface when functions of those names take the type first, with the other parameters and result, found in the type's module (exported) or the interface's module. There is no `impl`.
- An interface is only a constraint: `x: Shape` and `[Shape]` are errors. For a mix of shapes in one array, use a [sum type](sum-types.html).
- Two modules both providing a function for one type is an error, and a satisfying function can't be generic.

## Shared function names

@status shared_function_names

Functions in one module may share a name when their first parameters have different types; a call chooses by the first argument. `area(c: Circle)` and `area(s: Square)` above are two functions. A shared name isn't a function value: wrap it, `s => area(s)`. Functions sharing a name are exported together or not at all.

## Operators for your types

@status operators_for_user_types

@example interfaces/operators.fc run

Experimental. `a + b`, `a - b`, `a * b`, `a / b`, `a % b` and `-a` on a record or sum type call `add`, `sub`, `mul`, `div`, `rem` and `neg`:

- functions of the type's own module (exported for other modules), taking and giving values of the type, not generic and without `mut` parameters;
- compiled to direct calls the C compiler inlines;
- one may fail (`fn div(a: Ratio, b: Ratio) -> Ratio fails DivideByZero`): write `(a / b)?` or `catch`;
- `x += y` works on a variable or a field (`p.pos += p.vel`), not on `xs[i]` (write `xs[i] = xs[i] + v`);
- both operands have the one type: `v * 2.0` is refused, so name a function (`v.scale(2.0)`).

`==` and `!=` already compare records field by field and can't be redefined, and records have no `<`. `Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` are constraints: numbers satisfy them where the operator keeps their type (ints have no `Div`, since `/` on ints gives a float; floats have no `Rem`), and records do with their functions, if those can't fail.
