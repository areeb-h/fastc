# Function values against direct calls (ADR 0008's exit check)

ADR 0008 asks that "a router dispatching to 20 handlers, and a kernel
calling a stored function in its inner loop, must each stay within 1.2× of
the same code with direct calls", and ADR 0070 that this is measured under
GCC and Clang on a named machine. These programs and `run.py` are that
check.

| Group | Program | What it does |
|---|---|---|
| kernel | `kernel_direct.fc` (baseline) | 200M iterations of `acc = step(acc + (i & 255))`, `step` called by name |
| kernel | `kernel_value.fc` | the same loop calling `k.step(…)`, a `fn(int) -> int` field of a record chosen at run time from three (one a lambda reading a local), so the call is a real dispatch |
| router | `router_match.fc` (baseline) | 100M requests over a fixed-seed 4096-entry sequence of keys in 0..20; each a plain `match` on the key calling one of 20 handlers by name, as a programmer would write it without function values |
| router | `router_value.fc` | the 20 handlers in a `[fn(int) -> int]`, indexed by the key |
| router | `router_table.fc` | each request resolved to its handler value first; the loop reads a 4096-entry `[fn(int) -> int]` |
| router | `router_map.fc` | the handlers looked up by path in a `{str: fn(int) -> int}`, once each, into the array the loop indexes |
| router | `router_ints.fc` | no function values: the key goes through a `[int]` of handler numbers, then the plain `match`; it reads memory as `router_value` does |

The verdict of ADR 0008 is on `kernel_value` and `router_value`; the
others show where the time goes. The router programs are written by
`gen_router.py` (the handlers are the same in all of them) and checked in.
Each program takes its iteration count as an optional first argument.

Run from the repository root (needs cargo, gcc and clang; taskset and
perf are used when present):

```bash
python3 bench/function_values/run.py            # --runs 20 --cc gcc,clang
```

It builds this checkout's compiler (or `--fastc PATH`), builds every
program with `CC=gcc` and `CC=clang` through `fastc build` (the release
profile, `-O3`), and refuses to time anything unless the programs of a
group print the same answer at 1000, 12345 and the full count. Then
`--runs` rounds run each program of a group once, in an order rotated
each round, pinned to one CPU. Each round gives a ratio of each candidate
to the baseline run in the same round, in wall time and in CPU time (user
+ system); a shared machine slows both sides of a round alike.

Verdict against 1.20×: **met** when the 95th percentile of the round
ratios is at most 1.20, **missed** when the 5th is above it, otherwise
**inconclusive**. `results.md` and the raw samples (`samples.json`) go to
`--out-dir` (default: this directory). Revision-keyed results and their
analysis: `docs/performance/2026-12-18-function-values.md`.
