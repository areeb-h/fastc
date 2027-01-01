---
title: Calling C
description: Declare C functions in extern blocks, the boundary types, handles closed after their last use, and what is refused.
status: c_interop
---
:::warning In progress
C interop is **in progress** in `fastc capabilities --json`: partly implemented, not shipped as a whole. Prefer std modules; reach for `extern` only when none covers what you need.
:::

@example interop/libc.fc run

## extern blocks

`extern "header.h" link "lib" { fn name(x: c_int) -> c_int }` declares C functions, called like Fastc functions, by position. `run` and `build` report a declaration the header disagrees with.

Boundary types:

| Type | Is |
|---|---|
| `i8` … `u64`, `c_int`, `c_uint`, `c_long`, `c_ulong`, `size_t`, `ssize_t`, `c_double`, `bool` | numbers |
| `cstr` | a `str` argument; a `cstr` result is `[byte]`, and `cstr?` gives `none` for NULL |
| `[byte]` | data and a `size_t` length |
| `mut [byte]` | a buffer C may write: pass a `mut` variable, e.g. `[0].repeat(n)` |

`int`, `float` and `str` are refused at the boundary: convert in a Fastc wrapper, as `text_len` does with `.wrap(int)`, an explicit conversion that keeps the low bits.

## Handles

- `type Db = ptr sqlite3 drop sqlite3_close` or `type Fd = c_int drop close` declares a handle, closed after its last use.
- `out Db?` becomes an extra result: `(code, db) = sqlite3_open(path)`.
- `const NAME: c_int` inside an extern block reads a C constant.

## Rules

- Nothing in an extern block can be exported: wrap it in Fastc functions and records, which are the API.
- A module's `extern` declarations stay private to it.
- Don't declare `getenv`, `argv` access or file reads in an extern block: [std.process](../std/process.html) and [std.fs](../std/fs.html) cover them.
- Generated programs can have side effects; inspect source before running it.
