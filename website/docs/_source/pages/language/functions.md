---
title: Functions and lambdas
description: Default parameters, named arguments, function values, lambdas and closures, typed lambda parameters and failing function types.
status: defaults_and_named_arguments, function_values, failing_function_values, typed_lambda_parameters
---
## Defaults and named arguments

@example functions/defaults.fc run

- A parameter may have `= value`; parameters with defaults come last. A default can't read other parameters.
- Functions declared with `fn` take arguments by name after the positional ones, evaluated in the order written (Preview). Builtins, C functions and function values take arguments by position only.
- Named arguments work through a module too: `geo.area(h: 3, w: 2)`.

## Function values

@example functions/values.fc run

- `fn(A, B) -> R` is a type like any other: locals, fields, arrays, maps, optionals (`(fn(int) -> int)?`) and results (Preview).
- A lambda (`x => x * 2`, `(a, b) => a + b`) or a function's name becomes a value where a function type is expected; `f = double` works too.
- A lambda reads the variables around it, copied when the value is made, and can't change them.
- Call the value of any expression that is a function: `f(x)`, `r.handler(x)`, `ops["add"](2, 3)`, `pair.0(x)`, `multiplier(10)(5)`. The `(` goes on the same line. The function is found first, then the arguments run left to right, by position.
- A function of a module is a value too: `xs.map(math.sqrt)`.
- Function values print as their type and can't be compared, copied with `.copy()` or used as map keys. What they capture is released with them.
- Refused for now: a generic function or a shared name as a value (wrap it: `x => first(x)`), a function with a `mut` parameter, and a lambda holding a value of its own type.

### Typed lambda parameters

@status typed_lambda_parameters

A lambda's parameters may all carry types (experimental): `inc = (i: int) => i + 1`, `(a: int, b: int) => a + b`. All typed or none, and no return type. A typed lambda is a function value even where no type is expected.

## Function types that fail

@example functions/failing-values.fc run

`fn(str) -> int fails ParseError` is a function type that can fail (Preview). A function failing with those errors fits it, and so does one failing with fewer or none; a lambda made for it may use `?` and `fail`. Calls through it need `?` or `catch`, like direct calls.

## Evaluation order

Operands, arguments (named ones too), record fields, array and map entries are each evaluated once, left to right as written. A method's receiver is evaluated before its arguments. A lambda's body runs only when it's called.
