---
title: Symbols and API docs
description: fastc symbols lists a program's checked declarations; fastc docs describes built-in types and std modules, and inspects routes and log events without running.
status: cmd:symbols, cmd:docs
---
## Symbols

`fastc symbols FILE --json` lists a checked program's functions, types, constants, predicates and tests:

@cmd symbols generics/types.fc --json --pretty --lines=40

- `--locals` adds each function's locals with their inferred types, mutability and binding kinds, and the region a local is declared in.
- `--name exact` keeps one declaration.
- A project's folder or its `fastc.toml` gives every module's declarations, under `"modules"`.
- Local IDs aren't stable across edits. On a source error, use `fastc check --json-v1`.

## Built-in types

`fastc docs RECEIVER --json` lists the methods of a built-in type (`str`, `int`, `float`, `byte`, `[int]`, `map`, …); add `--signatures` for parameters, results and an example of each. The [built-in types](../builtins/str.html) pages are made from it.

@cmd docs byte --json --signatures --pretty --lines=30

## Standard library

`fastc docs std.MODULE --json` lists a std module's exports with signatures and descriptions, and `--source` prints its shipped source and C shim: read it rather than guessing what a function does. The [standard library](../std/index.html) pages are made from both.

## Routes and log events

`fastc docs --openapi app.fc` writes OpenAPI 3.1 for the routes a program serves, and `fastc docs --logs app.fc` every event it logs; neither runs the program. See [HTTP services](../guides/http.html) and [Logging](../guides/logging.html).
