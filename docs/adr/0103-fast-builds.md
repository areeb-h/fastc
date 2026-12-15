# ADR 0103: Fast development builds (`--fast`, NB-A)

- **Status:** Accepted 2026-12-15, experimental. Implemented: `fastc run
  --fast` and `fastc build --fast`. This is NB-A of
  [ADR 0096](0096-native-code-generation.md). Numbered 0103 because 0099
  is command-line options, 0101 property tests and 0102 tuple assignment.
- **Builds on:** [ADR 0096](0096-native-code-generation.md) (NB-A, and the
  measurements in
  [2026-12-15-native-compile-cost.md](../performance/2026-12-15-native-compile-cost.md)),
  [ADR 0065](0065-stability-contract.md) (`fastc build` meaning release is
  a Preview promise).

## Context

Most of a cold build is GCC optimizing the generated C. In the 2026-12-15
measurements, a cold release build of `compiler/parse_dump.fc` spent
8.3 s of 9.3 s in `native_compile_link`; `gcc -fsyntax-only` on the same C
took 0.18 s. A developer iterating on a program pays that cost on every
change, and so does an agent looping on `fastc run`.

ADR 0096 proposed NB-A, a development build on the C backend, as most of
the proposal's development-build win for little work. ADR 0065 rules out
the proposal's other route, making development the default: a plain
`fastc build` and `fastc run` stay release builds.

## Decision

1. `fastc run --fast` and `fastc build --fast` compile the program's C at
   `-O0`, without the sanitizers and without `-DFC_DEBUG`. The cflags
   are otherwise the release build's. They are part of the executable
   cache key, so fast and release binaries never share an entry.
2. A fast build links the runtime objects cached for release builds.
   Runtime objects are compiled once per cache and reused. Compiling them
   again at `-O0` would add a second cold cost and slow the runtime's
   own loops, for no gain.
3. The program behaves exactly as its release build does. Every check the
   language promises (overflow, bounds, division, NaN ordering, the
   evaluation order) is in the generated C and stays in it. Panics,
   stdout, stderr and the exit status are the same. Only speed differs.
4. `--fast` and `--debug` together are refused with exit 2: `--debug`
   is the slow, sanitized build, and `--fast` is the quick one.
5. It is experimental: the level, and whether a fast build may differ in
   other ways that are not behaviour (debug info, link options), may
   change.

### Why `-O0`

Program compile and link only, runtime objects already cached. This
container, best of runs, GCC:

| Level | parse_dump build | parse_bench build | parse_bench run |
|---|---|---|---|
| release (`-O3`) | 8.57 s | 6.95 s | 0.280 s |
| `-O1` | 5.66 s | 3.76 s | 0.338 s (1.2×) |
| `-Og` | 2.84 s | 2.18 s | 0.416 s (1.5×) |
| `-O0` | 1.54 s | 1.29 s | 0.908 s (3.2×) |

Through the shipped command, `fastc build --fast compiler/parse_dump.fc`
with the runtime cached took 1.8–2.2 s wall (1.7–2.1 s compile and link).
That is the 1.7 s ADR 0096 estimated. A fully cold fast build, including
the one-time runtime objects, took 2.4–2.7 s.

`-O1` saves too little: a third of the build time. `-Og` was the close
alternative: half the build saving of `-O0` for programs that run twice
as fast. The mode exists for the edit, build, run loop, where the program
usually runs for milliseconds. A program whose run time matters is built
for release, so build time decides.

## Validation

- `crates/cli/tests/fast_builds.rs`:
  - a program's fast and release runs give the same stdout, stderr,
    panic line and exit status (101);
  - a fast binary has no `__asan_init`, the debug binary has it, and the
    fast binary differs from the release one;
  - a fast build adds no second runtime object set to the cache;
  - `--fast` with `--debug` exits 2 with its message, for both `run`
    and `build`.
- `scripts/check-status.py` agrees across the manifest, `docs/stability.md`
  and `fastc --help`.

## Consequences

- An agent or developer can loop on `fastc run --fast app.fc` with the
  release build's behaviour at about a fifth of its cold build time.
- NB1–NB9 have a baseline: a native development build replaces this mode
  only if it is faster than `-O0` C while behaving the same (ADR 0096
  section 2).
- `fastc test` and `fastc bench` do not take `--fast` yet: `bench` must
  stay release, and `test` can take it when the need is measured.
- The C emitter's code is unchanged. A difference between a fast and a
  release run is a bug in the emitter or the runtime (undefined
  behaviour the optimizer exploits), and the first test above is where
  it shows.
