# ADR 0104: Parallel release builds by link-time optimization (NB-B)

- **Status:** Accepted 2026-12-15. Implemented. This is NB-B of
  [ADR 0096](0096-native-code-generation.md). No command, flag or
  language change: a large release build is built differently and runs
  the same.
- **Builds on:** [ADR 0096](0096-native-code-generation.md) (NB-B: "split
  one program's C into units compiled in parallel, and measure"),
  [ADR 0103](0103-fast-builds.md) (`--fast`, the development build),
  [ADR 0065](0065-stability-contract.md) (`fastc build` is a release
  build).

## Context

A release build compiles one program's C with one `cc` process, on one
core. On the self-hosted parser, that is 8.0–8.3 s of an 8.6 s cold build
(2026-12-15 measurements), with three of this machine's four cores idle.
ADR 0096 asked for the C to be split into units compiled in parallel,
measured before anything was decided.

## What was measured

All on this container (4 cores, GCC 13.3.0), runtime objects already
cached, cold program builds, run times best of 5 or 7 on the parser's
test fragments concatenated ten times (375 KB).

**1. Splitting by module**, the existing research path
(`build-modules --partitioned`, once its refusal of unused generic
placeholders was patched for the experiment): 8.2 s → 5.1 s at 7 units.
The parser module alone took 4.9 s, so splitting by module can't use
more cores than the program has large modules.

**2. Splitting by function**, packing functions into units by the size
of their C (a prototype in `emit_c`, not kept):

| Units | parse_dump build |
|---:|---:|
| 1 | 8.0–8.4 s |
| 2 | 4.9–5.3 s |
| 3 | 3.5 s |
| 4 | 3.2 s |
| 8 | 3.0 s |

The output was identical, but `parse_bench` ran **17% slower** at 4 units
(0.288 s against 0.246 s). Of that, 6% came from partition-mode C even in
one unit (every function external, no writing into the caller's buffer)
and 11% from calls across units that the C compiler can no longer
inline. Filling units in source order (callers near their callees) and
keeping a function `static` unless another unit calls it brought the
split build to **2.08 s** and the run to **0.259 s**: still 5–8% slower,
over three interleaved rounds.

**3. Link-time optimization.** GCC's `-flto` with a parallel link
partitions the program itself, after deciding inlining for the whole
program:

| Build of parse_bench | Build | Run (best of 7, three rounds) |
|---|---:|---:|
| One unit (today) | 5.96 s | 0.233–0.248 s |
| 4 units, `-flto`, link `-flto=4` | 2.63 s | 0.237–0.245 s |
| One unit, `-flto`, link `-flto=auto` | 2.65 s | 0.237–0.244 s |
| 4 units, source order, `static` | 2.08 s | 0.252–0.267 s |

Both LTO builds run as fast as today's, within the ±4% noise of these
rounds; the split without LTO is the quickest to build but the slowest to
run. **One unit with `-flto=auto` matches the split LTO build** with no
change to the C at all, so the splitting itself is not needed.

**4. Where LTO pays.** GCC only partitions a program large enough. Plain
against `-flto=auto`, by the bytes of the program's own function
definitions in its C:

| Program | Function C | Plain | LTO |
|---|---:|---:|---:|
| fib, k1_dot, k7_wordcount, wav_header | under 22 KB (all of their C) | 0.08–0.11 s | 0.12–0.16 s |
| line_count | 165 KB | 0.24 s | 0.30 s |
| uuid_keys | 343 KB | 0.79 s | 0.88 s |
| lex_bench, lex_dump, diag_dump, fmt_dump, modules_dump | 369–496 KB | 0.98–1.48 s | 1.11–1.61 s |
| symbols_dump, parse_dump, loader_dump | 1.80–1.83 MB | 7.15–7.91 s | 2.88–3.29 s |
| decls_dump, bodies_dump | 2.25–2.83 MB | 8.06–11.79 s | 3.47–4.83 s |

Below 0.5 MB LTO is slower by 0.04–0.13 s (8–13% on programs that take
about a second, up to 55% on the smallest); from 1.8 MB it is 2.3–2.5×
faster. No program in the repository falls in between.

## Decision

1. A release build whose C holds at least **1 MiB of the program's own
   function definitions** (counted from the C text: shims, types and
   headers left out), compiled by **GCC**, is compiled and linked in one
   step with `-flto=auto`. Every other build is unchanged.
2. **If that build fails for any reason** (a GCC without its LTO plugin,
   one older than `-flto=auto`, a link-time warning under
   `FASTC_STRICT`), the plain build runs, and its result, success or
   error, is the one reported. A failure reads exactly as before.
3. **Clang is left out**: its `-flto` is not spread over the cores the
   same way (that takes ThinLTO and a linker that supports it), so it
   could make builds slower. `cc --version` naming the Free Software
   Foundation is the test.
4. **Development builds never use it**: `--fast` (ADR 0103) and `--debug`
   are unchanged.
5. The decision is a function of the C and the compiler, both already in
   the executable cache key, so a cached binary is never mistaken for the
   other kind. `FASTC_TIMING_FILE` records `native_lto` or
   `native_lto_fallback` when it applies. Research builds can force it
   with `FASTC_LTO=on|off`.
6. **The function-splitting prototype is not kept.** It built a little
   faster (2.08 s against 2.65 s) but its programs ran 5–8% slower. Its
   cost model and `static` rule are recorded above for any later per-unit
   caching work.

The 1 MiB threshold sits in the measured gap (0.5–1.8 MB); it is to be
revisited when a program falls there.

## What is promised

Nothing new. The program's meaning is unchanged: `-ffp-contract=off`
and the other flags apply at compile and link time alike, overflow and
bounds checks are in the C, and the runtime objects are not compiled
for LTO, so their ABI and C interop are as before. The only observable
differences are the build's time and the binary's bytes.

## Validation

- `crates/cli/tests/lto_builds.rs`: forced on, a program's LTO build
  gives the same stdout, stderr, panic line and exit status as its plain
  build; a compiler that refuses `-flto=auto` gets the plain build,
  which succeeds; `--fast` and `--debug` never use it. Passes with GCC
  and with `CC=clang`.
- A unit test of the function-byte count and of the modes.
- The full golden suite with `FASTC_LTO=on`, so every release build in
  it, the integer oracle's included, is an LTO build: 31 of 32 passed in
  the full run, and the integer oracle, which hit its 60 s per-program
  limit there with the other tests running beside it (as it also does
  without LTO on this container), passed 5 of 5 run alone.
- `parse_dump` and `parse_bench` built by the shipped compiler: 3.5 s
  and 2.9 s cold with the runtime cached (from 8.2 s and 6.9 s), output
  identical, run time unchanged within noise.

## Consequences

- Large release builds use the cores the machine has; small ones, the
  gate's workloads included, are built exactly as before.
- NB-C (profiling a release build) and NB-D (facts into the C) start from
  this build: a release build's time is now mostly GCC's link-time
  partitions, run in parallel.
- Per-unit caching (an edit recompiling one unit) remains open. The
  executable cache still rebuilds a program from scratch on any change;
  `--fast` is the edit loop's build.
