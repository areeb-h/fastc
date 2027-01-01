---
title: Modules and imports
description: Modules as files, export, imports, grouped imports, aliases, qualified names and the rules the checker enforces.
status: local_modules, grouped_imports, import_aliases, module_constants
---
A module is one `.fc` file. `import shop.cart` loads `shop/cart.fc` from the project's folder (the nearest folder at or above the file with `fastc.toml`), else from the entry file's folder. See [Projects](../getting-started/projects.html) for a complete example.

## export

Everything is private unless written `export`: `export fn`, `export type`, `export interface`, `export const`. An exported type exports its constructors, and its variants come with it. `extern` declarations stay in their module (export a Fastc function that calls them), and `export predicate` is refused.

## import

| Form | Binds |
|---|---|
| `import shop.cart` | `cart`; reach exports through it: `cart.total(c)`, `x: cart.Cart`, `cart.Line(…)`, `cart.FREE_SHIPPING` |
| `import shop.cart.{Line, total}` | `Line` and `total` directly; importing a type brings its variants |
| `import std.{http, json}` | several modules of a namespace (`std`, or a folder with no file of its name), as if each were on its own line (Preview) |
| `import shop.cart as c` | the module as `c` only (experimental) |
| `import shop.cart.{total as subtotal}` | the export under another name (experimental) |
| `import std.{math as m}` | an alias inside a group (experimental) |

@file project/main.fc fastc

- One level only: no nested groups, no `import { … }`.
- A file imports one module whole under one name, and one export under one name.
- Importing a variant alone is refused: import its type.
- `m.f` isn't a value: write `x => m.f(x)`. A function imported by name is a value as a local one is.

## What the checker refuses

Every module rule is checked when compiling; nothing about modules is left to run time:

- cycles (listing each import on the loop), private names, a missing module;
- two imports binding one name, a name both defined and imported, and redefining `print`, `eprint` or `panic`;
- statements or variables at the top level of a module: modules hold declarations only (functions, types, interfaces, constants, `extern` blocks, tests, views, `database` and `predicate` lines).

A local or parameter named like a module hides it in its scope.

## What importing does

Nothing runs: only the entry's `main` starts the program, and another module's `main` is an ordinary function. Constants are computed when compiling, so import order changes nothing. A program is one C translation unit; a panic in an imported function names that module's file and line.

A graph holds at most 256 modules, 4,096 imports, 64 levels deep, and 8 MiB of source in all.

## std modules

`import std.NAME` is reserved for the [standard library](../std/index.html), shipped inside the compiler; a project's own `std/` folder can't be imported. Beside std.http, import `std.json.{encode, decode}`: the module name `json` would clash with std.http's `json` function.

The `run-modules`, `check-modules`, `explain-modules` and `build-modules` commands are experimental, with no promotion planned: use `run`, `check` and `build`, which load the module graph whenever the entry imports or exports.
