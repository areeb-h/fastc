# ADR 0081: Program output: line-buffered `print` and `eprint`

- **Status:** Accepted, implemented (experimental for `eprint`).
- **Date:** 2026-12-14
- **Builds on:** ADR 0048 (http workers flush before they fork), ADR 0063
  (std.log writes whole lines to stderr), ADR 0076 (the browser build's
  freestanding C library).

## Context

`print` wrote through C's `stdout`, which C buffers in blocks of 4 KiB
when stdout isn't a terminal. A server started as `./server > log.txt`
printed "listening on 8080" and nothing reached the file until 4 KiB had
built up or the program exited. A zero-knowledge agent trial on v0.1.0
hit this (docs/next-batches.md, B2.1): its server's lines never appeared,
and it couldn't tell whether the server had started.

Programs also had no way to write a line to stderr other than std.log
(structured operational events, ADR 0063) and `panic`. A command-line
tool reporting "file not found" on stderr while its results go to stdout
had no tool for it.

Other languages' `print` to a file or pipe:

| Language | `print` to a file or pipe | Bulk output |
|---|---|---|
| Java (`System.out.println`) | written each line (autoflush) | `BufferedWriter` |
| Go (`fmt.Println`) | written each call (unbuffered `os.Stdout`) | `bufio.Writer` |
| Rust (`println!`) | written each line (`LineWriter`) | `BufWriter` on a locked stdout |
| Node (`console.log`) | written each call to files | streams |
| Python (`print`) | buffered in blocks; lines lost on a crash or kill | `-u`, `flush=True` |

Python's choice is the one the trial hit, and its fixes (`-u`,
`PYTHONUNBUFFERED`, `flush=True`) are folklore.

## Decision

1. `stdout` is line-buffered in every program, whatever it is connected
   to: the generated `main` calls `setvbuf(stdout, NULL, _IOLBF, 0)`
   first. Each `print` is one line, so each is written when printed.
2. `eprint(…)` takes what `print` takes (any number of `Show` values,
   separated by spaces) and writes the line to stderr, which C leaves
   unbuffered. It's a builtin like `print` and `panic`: a function or
   import can't take its name. Experimental (`stderr_print`).
3. A line is written with one `write` call, its newline included
   (`fc_buf_print` appends the newline to the formatted line). Lines from
   `print`, `eprint` and std.log sent to one file keep the order they were
   printed in, and a line from one can't split another's.
4. There is no `flush()`: with each line written when printed, nothing is
   waiting. A buffered writer for bulk output, with its own flush, is a
   separate std addition if programs need one (docs/next-batches.md).

The browser build (ADR 0076) collects output and hands it over when a run
returns, so its `setvbuf` accepts every mode and changes nothing.

## Cost

Measured on the development container (4 vCPU Intel Xeon @ 2.10 GHz,
Linux 6.18, glibc 2.39, GCC 13.3), a release build printing 2,000,000
lines (1,000,000 interpolated strings, then 1,000,000 ints), best of 5
runs for the file and one run each for the others:

| stdout | Before (block-buffered) | After (line-buffered) | `write` calls |
|---|---:|---:|---|
| a file | 0.17 s | 0.79 s | 8,003 → 2,000,000 |
| `/dev/null` | 0.10 s | 0.34 s | |
| a pipe to `cat` | 0.18 s | 2.35 s | |

The output is byte-identical. The cost is one `write` per line, about
0.3 µs to a file and about 1 µs to a pipe, where each line also wakes the
reader. Java, Go and Rust programs pay the same for their `print`. A
program printing a few lines a second, such as a server, sees no
difference; one producing millions of lines as its result pays for each,
and writing the result with std.fs's `write_text` is one call.

The alternative kept full speed: block buffering with a helper thread
flushing within a few milliseconds of a print. It adds a thread to every
program printing to a file or pipe, reorders stdout against stderr unless
every stderr writer flushes stdout first, and leaves lines unwritten when
a program is killed. Fully buffered output with a flush before blocking
calls (accept, read) still loses a line printed before a long computation.

## Tests

- `crates/cli/tests/print_output.rs`: a release and a debug build print
  with stdout and stderr redirected to files, and the test reads the
  lines while the program is still blocked reading stdin; with one file
  for both, they're in the order printed. Without the `setvbuf` call the
  file stays empty for the 20 seconds the test waits.
- `tests/golden/eprint.fc`: `eprint` with each kind of value, and
  `.stderr` holding its lines.
- `tests/golden/err_eprint.fc`: a function named `eprint` and a value
  that isn't `Show` are refused.
