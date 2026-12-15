# Where a cold build's time goes (2026-12-15)

Evidence for [ADR 0094](../adr/0094-native-code-generation.md). One
program, one machine, informal: a shared 4-CPU cloud VM (Intel Xeon
@ 2.10 GHz), GCC 13.3.0, Clang 18.1.3, compiler built at `f27c7c9`
(`cargo build --release -p fastc --no-default-features`).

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

## What this shows and doesn't

- It shows that on this program the build time is GCC's optimizer, not
  C translation, and that a build at `-O0` without sanitizers is already
  5× faster to produce than today's release build, at 2.6× slower code.
- It doesn't show anything about other programs, about link time
  separately (the compile and link are one `cc` call), or about what a
  native backend would cost: no native backend exists. The numbers are
  single runs on a shared machine; expect 10–30% spread.
