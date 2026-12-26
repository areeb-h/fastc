---
title: Performance
description: Build modes, what the compiler optimizes by itself, and how to see what a function allocates, copies and fuses.
status: cmd:build, cmd:explain
---
Fastc compiles to C and links only the C library. Optimizations are selected automatically: there are no move, fusion or reuse annotations to write.

## Build modes

| Command | Builds |
|---|---|
| `fastc build app.fc` | an optimized native binary (`-o out` names it) |
| `fastc run --fast app.fc` | the quickest build, for an edit-run loop |
| `fastc build --debug app.fc` | with AddressSanitizer, UBSan and the leak tracker |
| `fastc test --release` | tests built optimized |

`FASTC_TARGET_CPU` picks a CPU level (the default is portable; `x86-64-v2`, `v3` or `v4` on x86_64). `fastc run` caches builds in `FASTC_CACHE`.

## What the compiler does by itself

- **Pipelines run as one loop.** `xs.filter(…).map(…).sum()` makes no temporary arrays.
- **Moves at the last use.** A value passed on at its last use isn't retained and released. A function that changes its own copy of a parameter and returns it works in place, so `b = add(b, x)` in a loop doesn't copy `b` each time. Neither does taking a field out, changing it and putting it back with `b = S(...b, xs: xs)`.
- **No snapshot for loops that can't change their array.**
- **Reuse in place.** An array that isn't shared is changed where it is.

See it on a small function:

@example guides/pipeline.fc run

@cmd explain resources guides/pipeline.fc

The last lines count what the compiler kept and what it removed. Add `--facts` for each name's last use and whether it moved, `--json` for a tool. More in [Ownership and memory](../language/ownership.html).

## Writing fast code

- Use `decimal[18, 2]` (experimental) or `int` minor units for money, `int` for counts, `float` for measurements. A decimal of up to 18 digits is stored as a 64-bit integer.
- Prefer pipelines and `for` loops over building arrays one element at a time in a `while`.
- Pass large values to functions that only read them as they are: the parameter is read, not copied. `name: borrow T` asks the checker to prove that.
- Use a `region name { … }` for many short-lived values, and [std.par](parallelism.html) for pure work on large arrays.
- Read rows one at a time with `db.rows[T](sql { … })` in a `for` loop rather than `all` when there are many.

## Measuring

`FASTC_TIMING_FILE=path` appends the compiler's phases with their microseconds, to see where a build spends its time. For the program, std.time's `monotonic()` and `elapsed` measure a span:

```text
start = monotonic()
work()
print(elapsed(start))
```

`fastc explain-c app.fc` prints the generated C.
