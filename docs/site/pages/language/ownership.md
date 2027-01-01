---
title: Ownership and memory
description: Value semantics and copy-on-write, the optimizations the compiler applies on its own, borrow and mut parameters, and regions.
status: borrow_parameters, mut_parameters, regions
---
Fastc has no garbage collector and no lifetimes to write. Values are reference counted and copied only when a shared one is changed (copy-on-write), so every binding behaves as its own value. The compiler then removes the counting it can prove unnecessary.

:::note For application code
You can skip this page when writing apps. `borrow` and `mut` parameters, `region` and `std.memory` blocks are for systems code and measured hot paths. The compiler already moves, shares and reuses values on its own.
:::

## Value semantics

@example ownership/values.fc run

## What the compiler does on its own

None of these has syntax, and none changes what a program means; `fastc explain resources app.fc` shows each one, by line, with its reason.

| Optimization | What it removes |
|---|---|
| Loops that only read (O2) | the snapshot of an array a `for` walks, when the loop doesn't change it |
| Moves at the last use (O3) | the retain and later release of a local string, array or map stored, returned or used as a map key for the last time |
| Pipelines as one loop (RI1) | the temporary arrays of a `filter`/`map` chain ending in `sum`, `count`, `reduce`, `any`, `all` or `find`, when no step before the end can fail (whole-number arithmetic that may overflow can) |
| Reuse in place (O4) | the new array of `xs = xs.map(f)` or `xs.filter(p)` over ints, floats or bools when nothing else holds `xs` |
| Index loops (ADR 0118) | bounds and overflow checks in `for i in a..b` loops, after one test before the loop proves them |

For example, a pipeline:

@example guides/pipeline.fc run

@cmd explain resources guides/pipeline.fc --facts

Each optimization can be turned off to compare (`FASTC_OWNERSHIP_BORROW=0`, `FASTC_OWNERSHIP_MOVE=0`, `FASTC_PIPELINE_FUSION=0`, `FASTC_OWNERSHIP_REUSE=0`); the report then marks what it would have removed. Debug builds check each removed operation; a failure there is a compiler bug.

## mut parameters

@status mut_parameters

@example ownership/mut-params.fc run

`name: mut T` makes the parameter the caller's variable (Preview): the function reads and changes it (fields, elements, `push`, or a whole new value), and the caller sees the change when the call returns, including changes made before the function fails. Nothing is copied.

- The argument is a `mut` variable of the caller, written as a plain name (`add(p, 7)`, `p.add(7)`), or a `mut` parameter passed on.
- Refused: an argument that isn't a variable (`add(b.items, 1)`, a literal), a variable that isn't `mut`, the same variable given to another argument of the call, a function with a `mut` parameter used as a function value, `mut` with a default, on a record field or in an interface's function.

## borrow parameters

@status borrow_parameters

@example ownership/borrow.fc run

`items: borrow [Expense]` asks the checker to prove the function only reads the parameter, which the compiler already infers (Preview). `borrow` changes no meaning and no generated C: removing it from a program that compiles changes nothing. The checker refuses it when the function may return the parameter or part of it, keep it, change storage it may share, call C with anything but numbers, `bool`s and strings, or sleep (a std.log call is fine):

@example ownership/borrow-refused.fc error

`borrow` is refused on a record field, a function type, a C parameter, an interface's function, and a type that is copied anyway (`borrow int`).

## Regions

@status regions

@example ownership/region.fc run

`region name { … }` is a statement (Preview): every value made while it runs, in the block or the functions it calls, comes from the region's memory and is freed at once when the block ends, by any path. Counts are still kept, for copy-on-write; what goes away is the allocator call and the free for each value.

- Values that need no freeing (`int`, `float`, `bool`, records of scalars) leave freely. `value.copy()` takes anything else out: a deep copy made outside the region (including `opaque` records and `Secret[T]`, while refusing handles, blocks and function values even through generic type arguments).
- Refused, at the region's name with the line: changing a binding declared before the region whose type needs freeing (unless the value is exactly `….copy()`), `return v` of such a value (write `return v.copy()`), failing with an error that needs freeing, passing such a value to C or to a function that keeps it, and any call that may suspend.
- Debug builds give each value in a region its own block, so AddressSanitizer reports a use after the region.

## Owned blocks and layouts

`std.memory` blocks, allocated and freed by the program and checked to be used up exactly once on every path, and records with a fixed byte layout are on [Blocks, layouts and bytes](systems.html).
