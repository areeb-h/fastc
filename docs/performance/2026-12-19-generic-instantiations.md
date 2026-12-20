# Generic code against code written out by hand (ADR 0058's exit check)

Measured 2026-12-19 with `bench/generics/run.py --runs 15` (method in
`bench/generics/README.md`) at revision `6568562`, for ADR 0119's
promotion of the generics. The table is `bench/generics/results.md`; the
raw samples, every round's wall time per measure and program, are
`bench/generics/samples.json`. `results.md` says "with uncommitted
compiler changes": the working tree then held the change embedding
`fastc examples handlers` (`crates/cli/src/example_cli.rs`), which the
compiler measured didn't include; its checker and C emitter were those
of `6568562`.

## The bound, fixed before measuring

ADR 0058 asked for the measurement without a bound. ADR 0119 fixed one
before this run: the generic program takes at most 1.5× the time of the
one written by hand, met when the 95th percentile of the per-round
ratios is at most 1.5 (missed when the 5th is above it, inconclusive
otherwise), for each measure below.

## Machine and compilers

- Intel Xeon Processor @ 2.30 GHz, 4 vCPUs, a KVM guest; Linux
  6.18.44-fc-v3140.
- Shared with other work: the one-minute load average was about 10 to
  17 during the run (16.6 at its end). Each round times both programs
  back to back, alternating which goes first, so each ratio compares
  runs made under the same load. Not pinned to a CPU: `fastc build`
  runs the C compiler as a child process.
- GCC 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1) and Clang 18.1.3 (Ubuntu
  1ubuntu1), through `fastc build` with `CC=gcc` or `CC=clang` and an
  empty `FASTC_CACHE` each time: the release profile.

## What is measured

`bench/generics/gen.py` writes two programs that print the same total
(61500, checked before timing):

- `generic.fc` (34,413 bytes): 200 record types, each with a `weight`
  function (one name shared by 200 types), each used with the generic
  type `Box[T]` and the generic functions `boxed`, `count_of` (constraint
  `Eq`) and `total` (the user interface `Sized`): 200 instantiations of
  each, 800 copies. Its generated C is 1,050,843 bytes.
- `by_hand.fc` (87,573 bytes): every copy written out (`Box_i`,
  `boxed_i`, `count_of_i`, `total_i`). Its generated C is 1,027,073
  bytes.

Measures: `fastc check` and `fastc explain-c` (the front end, the
copies, lowering and the C emitter), each the best of 5 calls per round;
`fastc build` once per round under each C compiler.

## Results

Wall seconds, median (range); ratio generic / by hand per round, median
(5th–95th percentile):

| Measure | Generic s | By hand s | Ratio | Verdict |
|---|---|---|---|---|
| `check` | 0.020 (0.014–0.034) | 0.026 (0.019–0.043) | 0.682 (0.473–1.474) | met |
| `explain-c` | 0.027 (0.022–0.035) | 0.031 (0.026–0.051) | 0.850 (0.669–1.094) | met |
| `build`, GCC | 8.295 (6.474–13.780) | 8.296 (7.126–11.135) | 1.013 (0.830–1.378) | met |
| `build`, Clang | 5.460 (4.684–6.198) | 5.168 (4.358–7.438) | 1.014 (0.808–1.243) | met |

## Reading

- The bound holds for every measure. The front end is faster on the
  generic program (median 0.68× in `check`, 0.85× in `explain-c`): it
  reads less than half the source, and checks each generic body once
  rather than 200 written-out bodies; the copies themselves cost less than
  that saving here. No profile separates the two.
- A build is the C compiler's time, on C of about the same size
  (2% larger for the generic program, from the copies' names): about
  1.01× under both compilers.
- `check`'s 95th percentile, 1.474, is close to the bound: its times are
  14 to 43 ms on a machine with three to four times as many runnable
  tasks as CPUs, so one slow call moves a round's ratio. Its median and
  its 5th percentile point the other way. A quieter machine would narrow
  the spread; this run is the one recorded.
- An earlier run of 10 rounds the same day, made while the compiler was
  being rebuilt on the same machine, gave the same picture (0.77×,
  0.87×, 0.99× and 1.02×) and is not counted.
