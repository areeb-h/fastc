---
title: Parallelism
description: std.par runs pure work on several threads with the same result, output and failure at every thread count.
status: std:par
---
:::warning Experimental
std.par is experimental. Fastc has no concurrency syntax yet; `serve` runs worker processes, and std.par is the way to use several threads.
:::

`import std.par`, then:

| Call | Gives |
|---|---|
| `par.map(xs, f)` | `xs.map(f)`, in order |
| `par.map_indexed(xs, (i, x) => …)` | `f(i, xs[i])` for each `i` |
| `par.tabulate(n, i => …)` | `[f(0), f(1), …, f(n - 1)]` |
| `par.sum(xs)` | the sum of `[float]` (in a fixed order) or of an integer array (exactly) |
| `par.reduce(xs, identity, (a, b) => …)` | `xs` combined in a fixed tree |
| `par.map_reduce(xs, identity, x => …, (a, b) => …)` | `reduce` over `f(x)`, without the array of `f(x)` |

@example std/par.fc run

The same program with `FASTC_THREADS=1` and `FASTC_THREADS=8` prints the same three lines; that is the contract.

## Same answer at every thread count

- `par.sum` over floats adds in a fixed order (blocks of 4,096, eight accumulators, a pairwise tree), so it can differ from `xs.sum()` in the last bits, but never between runs or thread counts. Integer sums are exact; a total that doesn't fit panics.
- `reduce` and `map_reduce` combine leaves of `chunk:` elements (default `max(1, ceil(n / 4096))`) pairwise, level by level.
- A failing worker (`x => parse(x)?`) makes the call fail with the lowest index's error; `?` or `catch` it. A panic has the sequential program's message.
- Under 8,192 elements a call runs on the calling thread, with the same result, unless the call gives `chunk:` (below).

## Splitting the work

The 8,192-element cutoff counts elements, not work. Two named arguments, which never change a map's result, say how a call is split:

- `chunk: c` (1 or more; every function but `par.sum`) is the fewest elements per piece of work, and a call with fewer than two pieces runs on the calling thread. `par.tabulate(500, i => simulate(i), chunk: 1)` spreads 500 slow elements over every thread; a larger chunk keeps many cheap elements from paying for the hand-off. For `reduce` and `map_reduce`, `chunk:` is the leaf size, which is also part of a float result's definition.
- `threads: t` (1 or more) uses at most `t` threads for this call, the calling thread included: fewer for a memory-bound call, which can be slower on every core. More than there are uses them all.

Both are checked when the call runs: below 1 panics where the call is.

## What a worker may do

The work function is a lambda or a function's name, never a function value. Workers (it and every function it calls) may only compute plain values (numbers, `bool`, `byte`, records, tuples, optionals and sum types of them), read captured values and arrays of plain values, call std.math, panic and fail.

The checker refuses, naming the call chain: `print`, std.log, C calls (std.time's clocks, files, sockets), strings, arrays or interpolation built in a worker, a captured `str` or handle, changing a captured variable or passing it as `mut`, `region`, and a nested `par` call.

## Threads

`FASTC_THREADS` (1 to 1024; anything else exits 2 before `main`) sets the threads. The default is the CPUs the process may use (affinity and cgroup v2 `cpu.max`), and 1 in a `serve_workers` child. A call in a request handler runs on that worker. `serve_workers` refuses to fork once a call has started threads: serve first, or set `FASTC_THREADS=1`. `threads:` lowers a single call's count below that. `FASTC_PAR_CUTOFF=0` turns off the small-input cutoff, for tests.

Not yet: in-place forms, buckets and counted elements.
