# Function values against direct calls (ADR 0008's exit check)

Measured 2026-12-18 with `bench/function_values/run.py --runs 30` (method
in `bench/function_values/README.md`), before and after commit `10ec997`
("Dispatch function values with many functions through a stored entry").
Raw samples, every run with its wall time, CPU time, load average and
output: `2026-12-18-function-values/before-8b77193.json` (the compiler
built from `8b77193`, run against the programs of `10ec997` with
`--fastc`) and `2026-12-18-function-values/after-10ec997.json`. A third
run, after the hardening of `8ad24e0` (below), is
`2026-12-18-function-values/after-8ad24e0.json` (also
`bench/function_values/samples.json`, whose table is
`bench/function_values/results.md`).

## Machine and compilers

- Intel Xeon Processor @ 2.10 GHz (model 207), 4 vCPUs, one thread per
  core, L2 8 MiB, L3 260 MiB, a KVM guest; Linux 6.18.44-fc-v2836.
- Shared with other work: the one-minute load average was 8 to 18
  during these runs. Every run was pinned to CPU 3 with `taskset`, and
  each round runs the programs of a group back to back, so each ratio
  compares runs made under the same load. CPU time (user + system) is
  reported beside wall time because it leaves out time the process
  spent waiting for the CPU.
- `perf stat` doesn't run on this kernel (no `linux-tools` for it), so
  there are no cycle or instruction counts.
- GCC 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1) and Clang 18.1.3 (Ubuntu
  1ubuntu1), each through `fastc build` with `CC=gcc` or `CC=clang`:
  the release profile, `-O3 -std=gnu11 -ffp-contract=off
  -fstack-protector-strong -fPIE`.

## What is measured

- **Kernel:** 200M iterations of `acc = step(acc + (i & 255))`.
  `kernel_direct` calls `step` by name; `kernel_value` calls
  `k.step(…)`, a `fn(int) -> int` field of a record chosen at run time
  from three (one a lambda reading a local).
- **Router:** 100M requests over a 4096-entry key sequence (keys in
  0..20 from a fixed-seed generator), each dispatched to one of 20 small
  handlers and summed. The baseline, `router_match`, is the plain `match`
  on the key calling the handlers by name (the owner's choice of "the same
  code with direct calls"). `router_value` indexes a `[fn(int) -> int]` by
  the key: the program ADR 0008 judges. `router_table` resolves each
  request to its handler value first, `router_map` builds the array from
  a `{str: fn(int) -> int}`, and `router_ints` has no function values: it
  maps the key through a `[int]` before the plain `match`, so it reads
  memory as `router_value` does.
- The programs of a group print the same answer at 1000, 12345 and the
  full count, under both compilers, before anything is timed.
- Verdict against 1.20×, over the 30 per-round ratios: met when the 95th
  percentile is at most 1.20, missed when the 5th is above it,
  inconclusive otherwise.

## Results

Ratio to the baseline: median of the 30 rounds, 5th–95th percentile in
parentheses.

| Program | CC | Before (`8b77193`), wall | Before, CPU | After (`10ec997`), wall | After, CPU |
|---|---|---|---|---|---|
| kernel_value | gcc | 0.981 (0.949–1.014) met | 0.978 (0.972–0.995) met | 0.990 (0.922–1.103) met | 0.997 (0.966–1.038) met |
| kernel_value | clang | 0.991 (0.857–1.121) met | 0.998 (0.984–1.010) met | 0.994 (0.954–1.037) met | 0.995 (0.961–1.039) met |
| **router_value** | gcc | 1.077 (0.949–1.221) inconclusive | 1.098 (1.075–1.113) met | **0.957 (0.900–1.062) met** | **0.963 (0.937–1.015) met** |
| **router_value** | clang | 1.176 (1.110–1.344) inconclusive | 1.177 (1.145–1.205) inconclusive | **1.045 (0.985–1.151) met** | **1.056 (1.018–1.119) met** |
| router_table | gcc | 0.950 (0.840–1.095) met | 0.966 (0.943–0.976) met | 0.780 (0.712–0.873) met | 0.797 (0.755–0.843) met |
| router_table | clang | 1.094 (0.980–1.272) inconclusive | 1.099 (1.076–1.114) met | 0.933 (0.865–1.016) met | 0.944 (0.897–1.012) met |
| router_map | gcc | 1.078 (0.944–1.176) met | 1.078 (1.058–1.091) met | 1.020 (0.907–1.094) met | 1.027 (0.965–1.125) met |
| router_map | clang | 1.133 (1.051–1.340) inconclusive | 1.127 (1.113–1.150) met | 1.049 (0.965–1.131) met | 1.060 (1.019–1.122) met |
| router_ints (no function values) | gcc | 1.056 (0.957–1.246) inconclusive | 1.062 (1.051–1.078) met | 1.072 (0.989–1.169) met | 1.070 (1.028–1.110) met |
| router_ints (no function values) | clang | 1.120 (0.995–1.318) inconclusive | 1.105 (1.089–1.135) met | 1.109 (1.033–1.231) inconclusive | 1.111 (1.068–1.197) met |

Seconds after the change (median wall / CPU): kernel_direct 0.422 / 0.383
(gcc), 0.439 / 0.408 (clang); kernel_value 0.418 / 0.382, 0.440 / 0.403;
router_match 1.216 / 1.089 (gcc), 1.077 / 0.979 (clang); router_value
1.154 / 1.048, 1.128 / 1.051. The router's absolute times move by 10–20%
between runs with the machine's load; the ratios within a round move far
less.

**Verdict: both checks met under GCC and Clang** after `10ec997`, in wall
time and in CPU time. Before it, the kernel was met and the router was
not: 1.18× under Clang, with its spread across 1.20.

## Why the router missed, and what changed

Before `10ec997` a call through a `fn(int) -> int` was a `switch` on the
value's tag, which both compilers inline into the loop as a jump table.
Read from the generated assembly, `router_value`'s loop and
`router_match`'s differ only in what the program itself does: the value's
tag is read from `handlers[key]`, checked against the array's length. The
chain before the indirect jump is three dependent loads (the key, the tag,
the jump-table entry) against two for the `match` (the key, the table
entry). With 20 targets in a random order, nearly every jump is
mispredicted, and the processor can't resume until that chain is done, so
the extra load costs about a sixth of the loop. `router_ints`, which reads
an `[int]` the same way with no function values, ran at 1.06–1.12×,
`router_value`'s range before the change.

Experiments on the generated C of `router_value` under Clang, 12
alternating rounds each, informal (same machine): a `default:
__builtin_unreachable();` in the switch (no range check before the
table), 1.14× against 1.17×; also no bounds check on `handlers[key]`,
1.13×; calling through a function pointer read from a table indexed by
the key, 1.08–1.11×; the same pointer table indexed by the tag (three
loads again), 1.24×. Only removing a load from the chain helped, and a
pointer kept in the value removes the jump-table load.

`10ec997` does that for function types with five or more functions,
where GCC and Clang build jump tables: the checker gives each function
an entry function (its body alone), each value holds its entry beside
its tag, set by the variant's constructor, and the dispatch function
calls through it. The kernel's type has three functions and keeps its
`switch`, which the compilers lift out of the loop; a pointer call there
measured 1.09× in the same informal experiment. Where the C compiler
sees which value it is, the call through the entry is direct and inlined
(a local `f = sq; f(41)` compiles to the constant 1681 under both
compilers). The `unreachable` default went in too, for every dispatch
switch naming every variant; alone, at 20 rounds, it didn't move Clang's
router (1.178× and 1.197× in two runs, against 1.178× before).

## After the hardening of `8ad24e0`

A security review of `10ec997` found no Fastc program that makes a
function value with a wrong tag or entry, and recommended hardening,
which `8ad24e0` ("Harden calls through function values with stored
entries") does:

- The default of a dispatch `switch` naming every function, and of an
  entry's match on its own function, is `FC_FN_TAG_INVALID`
  (`runtime/include/fastc/rt.h`) instead of `__builtin_unreachable()`:
  a panic naming the location and the C function in debug builds,
  `__builtin_trap()` in release builds. The C compiler keeps one compare
  and branch to the trap before its jump table, where `unreachable` let it
  drop the range check.
- Debug builds check, in the dispatch, that the stored entry is the
  entry of the value's tag (which also catches a NULL entry); release
  builds call through it unchecked, as before.
- A function type's zero value holds an entry that panics instead of
  NULL; nothing calls it.

The release dispatch through a stored entry is unchanged by this, so the
router's measured path is the same; the trap is in the kernel's
three-function `switch` and in the four-function types. Measured the same
way, 30 rounds, pinned to CPU 3, one-minute load average median 8.6 (max
11.6), GCC 13.3.0 and Clang 18.1.3:

| Program | CC | Wall | CPU |
|---|---|---|---|
| kernel_value | gcc | 0.997 (0.938–1.044) met | 0.998 (0.985–1.009) met |
| kernel_value | clang | 1.006 (0.977–1.087) met | 1.000 (0.990–1.018) met |
| **router_value** | gcc | **0.961 (0.881–0.995) met** | **0.961 (0.943–0.970) met** |
| **router_value** | clang | **1.054 (0.962–1.099) met** | **1.056 (1.033–1.087) met** |
| router_table | gcc | 0.786 (0.730–0.845) met | 0.794 (0.776–0.806) met |
| router_table | clang | 0.943 (0.863–0.994) met | 0.945 (0.924–0.969) met |
| router_map | gcc | 1.003 (0.931–1.051) met | 1.010 (0.992–1.028) met |
| router_map | clang | 1.048 (0.962–1.094) met | 1.055 (1.036–1.078) met |
| router_ints (no function values) | gcc | 1.066 (1.004–1.127) met | 1.066 (1.056–1.087) met |
| router_ints (no function values) | clang | 1.098 (1.016–1.141) met | 1.102 (1.074–1.127) met |

**Verdict: both checks still met under GCC and Clang** with the trap, in
wall and CPU time, every 95th percentile at most 1.10. So the trap stays,
and `__builtin_unreachable()` was not measured again: it would only be
kept if the trap missed the bound and it met it. (At `10ec997`, removing
the range check alone didn't move Clang's router, above.)

What the hardening does not change: a value's entry is a code pointer
kept in heap memory (an array, a map, a record or a captured value holds
the function value, entry included), and a release build calls whatever
is stored there. Only the variant's constructor writes it, and no Fastc
program writes the bytes of a value otherwise, so reaching a wrong entry
needs memory corruption from outside the language (C reached through
`extern`, or a compiler or runtime bug). That is the exposure a C
function pointer has; release builds have no control-flow integrity check
for it.

## Not measured

- Cycles and instructions (no `perf` on this kernel).
- A quiet machine: the load average was never under 8. The verdict rests
  on per-round ratios, which held in wall and CPU time alike.
- Handlers that do more work, which would make the dispatch a smaller
  share; these are a few instructions each, the case where it shows most.
