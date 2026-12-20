---
title: Projects and fastc.toml
description: Start a project with fastc new, lay out modules in folders, configure databases and logging in fastc.toml, and add dependencies.
status: local_modules, grouped_imports, cmd:new, packages
---
A single `.fc` file is a program. When it grows, split it into modules: one file each, in folders under the folder holding `fastc.toml`.

## Start a project

```sh
$ fastc new shop
created shop/ with fastc.toml and main.fc
run it: cd shop && fastc run
$ cd shop && fastc run
hello from fastc
```

`fastc new` (experimental) writes:

@file project/fastc.toml toml

`fastc run`, `build` and `check` given no file use the project's entry: `main.fc` beside `fastc.toml`, or the file `[package] entry = "src/main.fc"` names.

## Layout

A module is one file, named by its path from the project folder: `shop/cart.fc` is the module `shop.cart`. Here is a small project:

```text
shop/
├── fastc.toml
├── main.fc            the entry: its main runs
├── shop/
│   └── cart.fc        import shop.cart
└── geo/
    └── units.fc       import geo.units
```

@file project/shop/cart.fc fastc

@file project/geo/units.fc fastc

@example project/main.fc run

Only names written `export` are visible to other modules. `x.f()` finds `f` in the module that declares `x`'s type without an import, which is why `c.shipping()` works above. Modules hold declarations only, never statements or variables, so importing runs nothing. See [Modules and imports](../language/modules.html) for every rule.

A file in a subfolder checked alone (`fastc check shop/cart.fc`, or your editor) resolves its imports, databases and log settings from the project's folder, as the project's build does. `fastc test .` runs the tests of every file under the folder:

@example project/main.fc test

## fastc.toml

| Table | What it sets |
|---|---|
| `[package]` | `name`, `version`, and `entry` (the entry file, `main.fc` by default) |
| `[dependencies]` | packages, written by `fastc add` (experimental) |
| `[database.NAME]` | a database: `migrations = "migrations/NAME"`, `engine = "postgres"`, `sqlite_minimum = "3.31"`, `exclusive = true` (experimental; see [SQL and databases](../language/sql.html#databases-and-migrations)) |
| `[log]` | `level`, `format`, `max_field`, `max_event`, `buffer`, `remove_below` for std.log (experimental; see [Logging](../guides/logging.html)) |

## Dependencies

Packages are experimental. `fastc add NAME --git URL [--rev COMMIT]` or `--path DIR` pins a dependency in `fastc.toml` and `fastc.lock`; `fastc sync` fetches what the lock pins and `fastc verify` checks the hashes. `import json.{parse}` loads the package's `lib.fc`, `import json.value` its `value.fc`. There is no package registry. See [Packages](../tools/packages.html).
