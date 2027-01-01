Use every core for pure work, with the same answer as the sequential code. `par.map`, `par.tabulate`, `par.sum`, `par.reduce` and `par.map_reduce` give the same results, output and failures at every thread count; the checker refuses work functions that print, log, build strings or touch shared state.

See [Parallelism](../guides/parallelism.html).
