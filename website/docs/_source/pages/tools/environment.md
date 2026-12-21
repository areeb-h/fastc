---
title: Environment variables
description: The environment variables the compiler and compiled programs read.
---
## The compiler

| Variable | Sets |
|---|---|
| `CC` | the C compiler (default `cc`) |
| `FASTC_CACHE` | the build cache's folder |
| `FASTC_TARGET_CPU` | the CPU level: portable by default; `x86-64-v2`, `v3` or `v4` on x86_64 |
| `FASTC_STRICT=1` | compile the generated C with `-Wall -Wextra -Werror` |
| `FASTC_TIMING_FILE` | append each phase's PID, name and microseconds, as TSV |
| `FASTC_WASM_CC`, `FASTC_WASM_LD` | the wasm32 compiler and linker for `fastc ui` (default `clang --target=wasm32`, `wasm-ld`) |
| `NO_COLOR`, `TERM=dumb` | plain output |

`fastc doctor` shows what the compiler found: its version, host, C compiler, `git`, cache and CPU target.

## Compiled programs

| Variable | Read by | Sets |
|---|---|---|
| `FASTC_LOG` | std.log | the level, by module: `warn,billing=debug` |
| `FASTC_LOG_FORMAT` | std.log | `json` or `text` |
| `FASTC_LOG_MAX_FIELD`, `FASTC_LOG_MAX_EVENT`, `FASTC_LOG_BUFFER` | std.log | limits in bytes |
| `FASTC_THREADS` | std.par | threads per call, 1 to 1024 (a call's `threads:` can lower it) |
| `FASTC_PAR_CUTOFF=0` | std.par | no small-input cutoff, for tests |

A program reads its own variables with `std.process.env(name)`; see [Files and the environment](../guides/files.html#environment-variables).
