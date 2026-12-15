# Where a cold build's time goes (2026-12-15)

Evidence for [ADR 0096](../adr/0096-native-code-generation.md). One
program, one machine, informal: a shared 4-CPU cloud VM (Intel Xeon
@ 2.10 GHz), GCC 13.3.0, Clang 18.1.3, compiler built at `f27c7c9`
(`cargo build --release -p fastc --no-default-features`).

These are the builds before NB-A and NB-B. Since
[ADR 0103](../adr/0103-fast-builds.md) (`--fast`) and
[ADR 0104](../adr/0104-parallel-release-builds.md) (parallel link-time
optimization for large release builds), this program's cold release build
takes about 3.5 s; the single-process figures below are kept as the record
those decisions were made from.

## The program

`compiler/parse_dump.fc`, the self-hosted parser's driver (ADR 0072).
`fastc explain-c` gives 24,626 lines and 1,877,558 bytes of C with 246
top-level function definitions. `compiler/parse_bench.fc` (the same
parser, timed) was used for the run-time column.

## A cold build, by phase

`FASTC_TIMING_FILE`, empty cache (`XDG_CACHE_HOME` pointed at a new
directory), one run each:

| Mode | Wall | `native_compile_link` | `runtime_objects` |
|---|---:|---:|---:|
| `fastc build` (release, `-O3`) | 9.28 s | 8,287 ms | 848 ms |
| `fastc build --debug` (`-O0`, ASan, UBSan) | 4.74 s | 4,282 ms | 346 ms |

Everything else the compiler does (lex, parse, check, optimize, emit C)
took under 100 ms combined; it is the wall time minus the two columns.
The runtime objects are compiled once per mode and toolchain and cached,
so a second program pays only the first column.

## The generated C alone, by optimization level

The C from `explain-c`, compiled to an object with the release flags
other than the level (`-std=gnu11 -ffp-contract=off -fPIE`; `-march=native`
for GCC), one run each:

| Compiler and level | Time |
|---|---:|
| `gcc -O0 -fsyntax-only` (parse and type-check the C, no code) | 0.18 s |
| `gcc -O0` | 1.33 s |
| `gcc -O1` | 4.45 s |
| `gcc -O2` | 7.20 s |
| `gcc -O3` | 8.38 s |
| `clang -O0` | 2.21 s |
| `clang -O1` | 7.12 s |

Reading C is 0.18 s of the 8.38 s. The rest is GCC's optimizer and code
generator: work a native backend would also have to do to produce
comparable code.

## Build time against run time

`parse_bench` built three ways (a `CC` wrapper replaces `-O3` with the
level shown; everything else is identical), run on the parser's test
fragments concatenated ten times (353 KB), best of 5. All three print
identical output.

| Level | Cold build | Run | Run vs `-O3` |
|---|---:|---:|---:|
| `-O3` (today's release) | 8.55 s | 0.363 s | 1.00× |
| `-O1` | — | 0.463 s | 1.27× slower |
| `-O0` (no sanitizers) | 1.71 s | 0.960 s | 2.64× slower |

## GCC `-O3` by pass

`gcc -O3 -ftime-report` on the same C (flags as above), user time:
8.38 s across leaf passes, 8.44 s total, 0.21 s parsing. No pass takes
more than 0.53 s. The largest: register liveness (`df live regs`) 0.53,
integrated register allocation 0.49, dominator optimization 0.32, tree
FRE 0.23, reload CSE 0.22, `df live&initialized regs` 0.22, alias
statement walking 0.22, tree PRE 0.21, tree PTA 0.20, scheduling 0.20.

Grouped by name (alias and points-to; VRP, FRE, CCP, DCE and DSE;
inlining and IPA; liveness, register allocation, scheduling, expansion,
CSE and combine; everything else): 0.53 s, 0.76 s, 0.23 s, 3.24 s and
3.62 s. The grouping is by pass name and approximate.

The generated C contains no `restrict`, `__builtin_assume`,
`__builtin_unreachable` or `__builtin_expect`.

## Upper bound of source-level simplification

`compiler/parse_bench.fc`'s C (1,628,422 bytes) compiled with the release
flags against three copies of `runtime/include`: unchanged; with
`fc_add`, `fc_sub` and `fc_idx` reduced to the bare operation; and also
with `fc_str_retain`, `fc_str_release`, `fc_arr_retain` and
`fc_arr_release` reduced to nothing. Linked against the cached release
runtime objects. Unsound variants, for measurement only. Output on the
353 KB input is identical across all three.

GCC `-O3` object compile, three rounds: unchanged 5.93 / 6.36 / 6.68 s;
no checks 6.36 / 6.77 / 7.44 s; no checks and no reference counts
5.62 / 5.75 / 6.20 s. `.text`: 318,941, 300,645 and 277,109 bytes.
Run time, best of 8 interleaved: unchanged 0.353 s, no checks 0.336 s.
The variant without reference counts never frees, so its run time
(0.568 s, best of 5) measures memory growth, not code quality.

## What this shows and doesn't

- It shows that on this program the build time is GCC's optimizer, not
  C translation, and that a build at `-O0` without sanitizers is already
  5× faster to produce than today's release build, at 2.6× slower code.
- It doesn't show anything about other programs, about link time
  separately (the compile and link are one `cc` call), or about what a
  native backend would cost: no native backend exists. The numbers are
  single runs on a shared machine; expect 10–30% spread.
