---
title: Basics
description: Bindings, mutability, comments, functions and control flow in Fastc.
---
Fastc reads like a script: no semicolons, types inferred where they're obvious, blocks in braces. Underneath, every type is known and checked before the program runs.

## Bindings and comments

@example basics/bindings.fc run

- A binding is immutable unless written `mut`. Reassigning a plain binding is an error.
- Types are inferred; write one after a colon when you want to, `year: int = 1843`, or when nothing else says it, as for an empty array (`xs: [int] = []`).
- An unused binding is an error, unless its name starts with `_`.
- Comments start with `#` and run to the end of the line. There are no block comments.
- `+=`, `-=`, `*=` and the other compound assignments work on `mut` bindings, fields and elements. `x += y` is `x = x + y`, reading `x` first.

## Functions

@example basics/functions.fc run

- `fn name(param: Type, …) -> Result { … }`. A block body's last line is its value; `return` leaves early.
- `fn name(…) -> Result = expression` is a one-line body.
- A function that returns nothing omits `-> …`.
- Parameters are immutable. A `mut` parameter is the caller's variable, changed in place: see [Ownership](ownership.html#mut-parameters).
- Parameters may have defaults and calls may name arguments: see [Functions and lambdas](functions.html).
- Functions in one module may share a name when their first parameters have different types: see [Interfaces](interfaces.html#shared-function-names).

## Control flow

@example basics/control.fc run

- Conditions must be `bool`; there is no truthiness. `and`, `or` and `not` are words, not `&&`, `||` and `!`.
- `if c { … } else { … }` is a statement; `if c then a else b` is an expression. A one-line statement form is `if c then statement`.
- `for x in xs { … }` walks an array, `for i in a..b` a range up to b - 1, `for i in a..=b` up to b. `for … do statement` is the one-line form.
- A range can only be used in a `for` loop; `(0..10).step(3)` is refused.
- `for (i, x) in xs.enumerate()` gives the index too; `for (k, v) in map` walks a map's pairs in insertion order.
- `while cond { … }`, with `break` and `continue`.
- `match` chooses among cases: see [Sum types and match](sum-types.html).

## Expressions everywhere

Blocks, `if … then … else`, `match` and `catch` are expressions with values, so you can write

- `parity = if n % 2 == 0 then "even" else "odd"`
- `label = match shape { Circle(r) => "circle", … }` (one arm per line)
- `n = text.to_int() catch 0`

but a jump such as `continue` is not a value outside a `match` arm or a `catch` handler: `v = if x then continue else 1` is refused.

## The entry point

A program starts at `fn main()`. `main` takes no parameters (read arguments with [std.process](../std/process.html)); it may be declared `fn main() fails E`, in which case an error that reaches its end stops the program with exit status 1 and a report. Only the entry file's `main` runs; another module's `main` is an ordinary function.
