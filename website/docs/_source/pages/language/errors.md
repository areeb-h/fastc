---
title: Errors, optionals and catch
description: Typed failure with fails, fail, ? and catch; catch blocks; optionals; sets of errors; panics; and errors that leave main.
status: explicit_typed_fail, catch_blocks, error_set_parameters, failing_function_values
---
Fastc has no exceptions. A function that can fail says what it fails with, in its type, and every caller handles the error or passes it on. Expected problems (bad input, a missing file, a row not found) are errors; bugs (an index out of range, an overflow) are panics, which stop the program.

## fails, fail and ?

@example errors/fails.fc run

- `fn f(…) -> T fails E` can fail with `E`, a record or sum type. A function returning nothing writes `fn work() fails E`. Bare `fails` infers the set from the body.
- `fail value` leaves the function with an error.
- `call()?` passes the call's error on to your caller; your function must list it.
- `fails A | B` lists several error types. A `match` on such an error names each type's variants.

## catch

`catch` handles an error (or a `none`) where it happens. The handler is everything after `catch`, so put the whole expression in parentheses when something follows: `(find(db, 9) catch fallback).name`.

| Form | Meaning |
|---|---|
| `x catch fallback` | the fallback value when `x` fails |
| `n: T? = x catch none` | an optional, `none` when `x` fails; the type is written, or known from where the value goes |
| `x catch e => expr` | an expression that sees the error |
| `x catch e => match e { … }` | a handler per error case |
| `x catch fail Other(…)` / `x catch e => fail Wrap(e)` | turn it into your own error |
| `x catch return v`, `catch continue`, `catch break` | a jump |
| `x catch e { … }` | a block (Preview) |

### catch blocks

@example errors/catch-blocks.fc run

A block handler runs when the call fails; it leaves (`return`, `fail`, `break`, `continue`) or ends with the value, as a block `match` arm does. As a statement, its block is plain statements: `save(x) catch e { eprint("{e}") }`. `catch _ { … }` when the error isn't used.

- `catch e => { … }` is refused: a handler after `=>` is one expression. Drop the `=>`.
- `catch { … }` without a name is a map literal fallback, not a block.
- In the head of an `if`, `while`, `for` or `match`, `x catch y {` reads `y` as the fallback and `{` as the body; put the expression in parentheses for a block there.

## Optionals

@example errors/optionals.fc run

- `T?` is a `T` or `none`. `none` is written as is: `email: str? = none`, or as an argument.
- `?` on an optional passes `none` up, from a function returning an optional.
- `catch` gives a fallback: `nick catch "anonymous"`.
- `if let x = opt { … } else { … }` runs with the value when there is one.
- `x == none` and `x != none` ask only whether a value is there, for any `T?`. Neither unwraps it: to use the value, write `if let`, `catch` or `match`.
- In a function that fails with an error, turn `none` into the error: `item = db.items.find(it.id == id) catch fail NotFound(id)`. `x = list.find(…)?` there is refused: `?` would pass `none` up, but the function returns an `Item`.

## Sets of errors as type parameters

@example errors/error-sets.fc run

A type parameter in `fails` stands for the errors of the functions given for it (Preview). `E | F` joins two sets, also as a type argument (`retry[int, Busy | Gone](…)`) or a parameter's type (`e: Busy | Gone`). Only records and sum types are errors. The set can't be empty yet: pass something that can fail.

## Errors that leave main

`fn main() fails E` may let an error reach its end. The program then stops with exit status 1 and a report naming where the error was raised and each `?` it passed through:

@example errors/main-error.fc run exit=1

An error whose type isn't `Show` and `Log` is named by its type instead of written out. In a test, `?` works the same way: an error fails the test.

## Panics

A panic stops the program at once, with its location and exit status 101: integer overflow, an index or slice out of range, a missing map key, a failed `assert`, NaN in an ordering, and `panic("message")`. Panics aren't caught. Under std.http's `serve(routes: …)` or `serve_workers`, a panic in a handler answers that request 500 and its worker process is started again, after a wait of up to a second when it keeps crashing. Recursion too deep ends a release build with `panic: stack overflow`, exit status 101.

:::tip Errors or panics?
Fail with an error for anything a caller or a user could cause: bad input, a missing row, a refused request. Panic only for a broken assumption inside your program.
:::
