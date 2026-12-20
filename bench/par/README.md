# bench/par: ADR 0117's K3 and K4

Fastc's `std.par` (ADR 0117 slices P0 and P1, experimental) against the
same work in OpenMP C and plain pthreads C.

| Kernel | Fastc | OpenMP C | pthreads C |
| --- | --- | --- | --- |
| K3: float sum and sum of squares | `k3_sum.fc` (`par.sum`, `par.map_reduce`) | `k3_sum_omp.c` | `k3_sum_pthreads.c` |
| K4: compute-bound map (a 32-step polynomial per element) and memory-bound map (`x * x + 1.0`) | `k4_map.fc` (`par.map`) | `k4_map_omp.c` | `k4_map_pthreads.c` |

```sh
cargo build --release
python3 -I bench/par/run.py                       # n = 10^7, 15 samples, threads 1, 2, 4, nproc
python3 -I bench/par/run.py --n 100000000 --samples 20 --threads 1,4
```

## Method

- **Same work, same order, same output.** Every program makes the same
  seeded data (an LCG, `common.h` and the `inputs` functions) and prints
  the same results. The C reductions use `std.par`'s order, not their
  library's: `par.sum`'s blocks of 4096 with eight accumulators, and
  `map_reduce`'s leaves of `max(1, ceil(n / 4096))` elements, each folded
  from 0.0, combined by the same pairwise tree (ADR 0117 sections 3.2 and
  3.3). OpenMP's `reduction` clause is not used: its grouping depends on
  the thread count. `run.py` stops if any program's results differ, as
  floats, from the first program's, at any thread count.
- **Same flags.** C at `-O3 -ffp-contract=off` (no contraction, as
  Fastc's own C), with `-fopenmp` or `-pthread`; Fastc with
  `fastc build` (release), which keeps its default checks. The C
  programs have no overflow or bounds checks: they are the unchecked
  floor of ADR 0064 section 10; the checked C build it also asks for is
  not written yet.
- **Threads.** `FASTC_THREADS`, `OMP_NUM_THREADS` (with
  `OMP_PROC_BIND=false`, `OMP_WAIT_POLICY=passive`) and `THREADS` for the
  pthreads programs, which create and join their threads on every call
  (no pool). Fastc's pool starts its threads at the first call and keeps
  them.
- **Times.** Each kernel's wall time is read by the program itself,
  around the kernel alone (the result's allocation included, the data's
  generation not), from a monotonic clock. `cpu(all)` is the whole
  process's user and system time, generation included. Runs are
  interleaved in a shuffled order, one sample of every program at every
  thread count per round, after one warm-up round; 15 samples by default.
  Each cell is the median with a 95% bootstrap interval of the median.
  `fastc/omp` is the ratio of medians; `speedup` is Fastc's median at the
  smallest thread count over its median at this one.
- **Inconclusive on a loaded machine.** `run.py` records the load
  average, `/proc/pressure/cpu` and a fixed C control loop before and
  after. A load average above half the CPUs, or a control drift above
  10%, makes the result **inconclusive**, with the reason. No target is
  checked here: ADR 0117's slice table holds the targets, and an
  inconclusive run neither meets nor misses one.
- **Rayon is not compared.** ADR 0117 names rayon as a comparator; the
  crate isn't available offline here and the repository takes no new
  Rust dependencies, so there is no Rust program yet.
- **n.** ADR 0117's kernels use 10^8 elements; the default here is 10^7
  (80 MB per array) because the measuring machine is shared. `--n` sets
  it.

## Results

Historical, not a target: revision on branch `claude/b6-par` (ADR 0117
P0 and P1), 2026-12-19, a shared 4-CPU Linux container (cgroup v1, no
CPU quota), gcc 13.3, n = 10^7, 15 samples. The machine's load average
was about 12 during the run, with CPU pressure (`some avg10`) near 80%:
the result is **inconclusive**, and none of these figures says whether
`std.par` meets ADR 0117's targets.

```text
# n=10000000 samples=15 threads=[1, 2, 4] cpus=4 affinity=4
# cc=cc -O3 -ffp-contract=off; cc (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0
# load1 12.41 -> 11.93; cpu pressure avg10 avg10=82.09 -> avg10=82.28; control 462 ms -> 462 ms
kernel           threads                fastc ms                  omp ms             pthreads ms  fastc/omp  speedup
k3_sum.sum             1           7.2 [5.0,7.8]         10.1 [8.6,12.0]           8.7 [7.9,9.4]       0.72     1.00
k3_sum.sum             2           5.6 [4.4,7.3]           9.0 [8.1,9.2]           8.0 [7.7,8.7]       0.63     1.29
k3_sum.sum             4           5.0 [4.7,6.9]          9.3 [7.6,12.5]           6.8 [5.6,7.8]       0.53     1.46
k3_sum.squares         1        13.2 [12.6,15.7]        16.3 [15.6,18.4]        16.3 [15.4,17.6]       0.81     1.00
k3_sum.squares         2         12.3 [9.9,14.9]        15.0 [12.4,16.0]        14.2 [10.5,14.9]       0.82     1.08
k3_sum.squares         4         12.0 [8.1,14.8]        13.8 [12.0,17.6]         11.6 [8.5,13.9]       0.87     1.10
k3_sum cpu(all)        1        49.4 [45.9,53.2]        79.6 [74.5,83.8]        79.8 [73.1,81.7]       0.62     1.00
k3_sum cpu(all)        2        53.4 [49.5,58.8]        80.0 [75.2,83.1]        75.6 [73.8,80.9]       0.67     0.93
k3_sum cpu(all)        4        51.5 [49.1,54.1]        79.5 [74.5,83.5]        76.0 [74.0,84.5]       0.65     0.96
k4_map.poly            1     384.0 [377.4,403.3]     402.0 [379.1,410.5]     393.1 [379.4,414.2]       0.96     1.00
k4_map.poly            2     302.0 [282.1,324.4]     306.8 [265.5,323.1]     295.9 [226.4,352.9]       0.98     1.27
k4_map.poly            4     283.4 [260.0,344.7]     300.5 [288.0,352.8]     273.1 [245.4,294.4]       0.94     1.36
k4_map.square          1        28.4 [27.2,34.9]        34.0 [32.9,36.5]        36.8 [31.4,40.3]       0.83     1.00
k4_map.square          2        22.4 [21.7,25.5]        29.6 [27.0,35.9]        32.8 [28.8,37.5]       0.76     1.27
k4_map.square          4        25.5 [22.4,27.4]        30.3 [28.3,38.0]        27.7 [25.9,36.4]       0.84     1.11
k4_map cpu(all)        1     422.1 [418.1,432.0]     480.6 [473.9,489.9]     480.6 [475.0,497.9]       0.88     1.00
k4_map cpu(all)        2     429.3 [422.4,435.8]     485.2 [481.2,489.2]     483.6 [481.2,490.9]       0.88     0.98
k4_map cpu(all)        4     435.2 [417.8,438.0]     488.8 [483.2,503.0]     485.8 [479.7,497.5]       0.89     0.97
# result: INCONCLUSIVE (load average above 2.0)
```

What the figures can and can't say, under that load: the outputs agreed
at every thread count; the threads (here 1, 2 and 4) rarely got four CPUs
at once, so no speedup here is a measure of scaling (Fastc's best is
1.46× for `par.sum` at 4 threads, against ADR 0117's target of 3.0× for
K4, which this run can't test); the intervals of Fastc, OpenMP and
pthreads overlap for most cells. `cpu(all)` includes generating the data,
which isn't timed per kernel; why it is larger for the C programs was not
investigated.
