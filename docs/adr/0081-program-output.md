# ADR 0081: Program output: `print` by destination, and `eprint`

- **Status:** Accepted, implemented; `eprint` (`stderr_print`) is
  Preview since 2026-12-18 (ADR 0070 batch 3; exit checks below). Amended
  2026-12-14 before release: the first decision (stdout line-buffered
  everywhere) made bulk output 6 to 13 times slower and was replaced by
  the destination-aware output below. See "History".
- **Date:** 2026-12-14
- **Builds on:** ADR 0048 (http workers flush before they fork), ADR 0063
  (std.log writes whole lines to stderr), ADR 0076 (the browser build's
  freestanding C library), ADR 0078 (strings written in place).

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

The two uses of `print` want different things. Two million records
written to a file want throughput. A line saying a server is listening
wants to be seen now. Other languages pick one for `print` and leave the
other to the programmer:

| Language | `print` to a file or pipe | Bulk output |
|---|---|---|
| Java (`System.out.println`) | written each line (autoflush) | `BufferedWriter` |
| Go (`fmt.Println`) | written each call (unbuffered `os.Stdout`) | `bufio.Writer` |
| Rust (`println!`) | written each line (`LineWriter`) | `BufWriter` on a locked stdout |
| Node (`console.log`) | written each call to files | streams |
| C (`printf`), Python (`print`) | buffered in blocks; lines lost on a crash or kill, and held back while the program waits | `setvbuf`, `-u`, `flush=True` |

Choosing per line ("is this urgent?") would put a decision on every
`print`. But where a line is urgent is known without asking: a line
matters to a person when it can be seen. That happens when a terminal
shows it, when the program stops to wait for something (a request,
input, a child process), or when time passes. A program printing in a
tight loop is producing data, and no one can tell whether its lines
leave one at a time.

## Decision

1. **stdout is written by the runtime, by where it leads**
   (`runtime/src/out.c`), decided at the first line printed:

   | stdout | Lines are written |
   |---|---|
   | a terminal | each when printed, as one `write` with its newline |
   | a regular file | gathered in a 64 KiB buffer, written in whole lines |
   | a pipe or socket | gathered the same way, written at most `PIPE_BUF` (4 KiB on Linux) bytes at a time, cut at line ends, so another program writing to the same pipe can't split a line |

   `FASTC_STDOUT=line` writes each line when printed wherever stdout
   leads, for a program that must never hold a line (it costs what line
   buffering costs; see the measurements).

2. **A gathered line is written by the earliest of these:**
   - the buffer filling;
   - **any call into C**: the emitter writes `fc_out_sync()` before every
     `extern` call. Every way a Fastc program waits goes through one:
     std.http and std.net accepting and reading, reading stdin, sleeping,
     std.fs, starting a process, and forking workers. So does every way C
     code could write to stdout or stderr itself. A server's lines are
     written before it waits for the next request, and a prompt is
     written before the program reads the answer;
   - `eprint`, a std.log event (an `extern` call), a panic, an error
     leaving `main`, and exit. Lines sent to one file keep the order they
     were printed in;
   - **10 ms of the program's running time** after a line is buffered,
     whatever the program is doing: a one-shot `ITIMER_VIRTUAL` timer is
     armed while lines wait, and its `SIGVTALRM` handler writes them. A
     program printing "phase 2" and then computing for an hour has
     written that line 10 ms into the hour.

3. **stderr is never buffered.** An `eprint` line is one `write`, after
   stdout's waiting lines. std.log already writes each event as one line
   (ADR 0063). Production logging, which is what std.log is for, stays
   immediate. `print` to a supervisor's pipe or socket has the 10 ms
   bound of point 2 and is written before every wait.

4. `eprint(…)` takes what `print` takes (any number of `Show` values,
   separated by spaces) and writes the line to stderr. It's a builtin like
   `print` and `panic`: a function or import can't take its name.
   `stderr_print`, Preview since 2026-12-18 (experimental before).

5. **There is no `flush()`.** Nothing waits longer than 10 ms of running
   time, or past the program's next wait or its exit, so there is nothing
   for a programmer to flush. A program that needs each line at once sets
   `FASTC_STDOUT=line`.

6. **No allocation, no copy of the line, no stdio.** `print("…{x}…")`
   formats the interpolation's pieces straight into one stack buffer
   (its 48 inline bytes from the start, so a short line never reaches the
   growing path). The buffer is then copied once into the output buffer.
   `print(n)` for an int formats straight into a 21-byte stack array.
   Integers are formatted two digits at a time into place
   (`fc_fmt_u64`), not by `printf`. A line of 64 KiB or more is written
   directly.

7. **C's stdout is unbuffered** (`fc_out_init`, the generated `main`'s
   first line). Text a C function prints is written when printed, so the
   timer can never write Fastc's lines ahead of it. No std module prints
   through C's stdout.

The browser build (ADR 0076) collects output and hands it over when a run
returns. Its `print` writes into that collection directly, with no buffer
and no timer.

### Guarantees and limits

- **Order.** Lines from `print`, `eprint`, std.log, a panic and C code,
  sent to one file or pipe, are in the order the program produced them.
- **Whole lines.** A write never holds part of a line. In a pipe, each
  write of a line under 4 KiB is whole even among other writers. A longer
  line is written alone, and the pipe can't promise to keep it whole: the
  same holds in every language.
- **Errors.** Interrupted and partial writes are retried. A non-blocking
  stdout waits (`poll`) until it can take more. A closed pipe or a full
  disk drops the rest, as C's stdio does: `print` doesn't fail. Writing to
  a closed pipe still raises `SIGPIPE`, as before.
- **Killed programs.** A program killed by a signal (`SIGKILL`, or an
  unhandled `SIGTERM`) loses lines it printed in its last 10 ms of running
  time. That is the cost of any buffering, and `FASTC_STDOUT=line` avoids
  it. Exit, panic and error exits write everything first.
- **Threads and signals.** A Fastc program runs one thread, and forked
  workers have their own copy, so the buffer has no lock. The timer's
  handler and the program coordinate through two `sig_atomic_t` flags.
  While the program is changing the buffer, the handler leaves the write
  to it. The handler calls only `write`, `poll` and `setitimer`, which are
  async-signal-safe, and it keeps `errno`. The timer is armed only while
  lines wait. It is disarmed before every call into C, so C code never
  runs with it armed. It counts the program's own CPU time, which only
  advances while Fastc code computes. A C library that uses
  `ITIMER_VIRTUAL` itself (rare: profilers use `ITIMER_PROF`) would
  conflict, and `FASTC_STDOUT=line` turns the timer off.
- **Memory.** 64 KiB of static buffer. Nothing is allocated.

## Measurements

The development container: 4 vCPU Intel Xeon @ 2.10 GHz, Linux 6.18,
glibc 2.39, GCC 13.3, Clang 18. The program prints 2,000,000 lines
(1,000,000 interpolated strings, then 1,000,000 ints, 32 MB). Each cell
is the median of 30 runs after one warm-up, with the 95th percentile
after the slash. The output is byte-identical across all builds.
`bench/output/run.sh` reproduces every number here.

**Wall time, GCC builds** (seconds, median / p95; CPU time is user +
system, median):

| Implementation | File | Pipe to `cat` | `/dev/null` | CPU, file |
|---|---:|---:|---:|---:|
| Fastc 0.2.1 (C stdio, block-buffered) | 0.122 / 0.142 | 0.184 / 0.198 | 0.101 / 0.110 | 0.117 |
| Fastc, line-buffered (first decision) | 0.724 / 0.829 | 2.294 / 2.514 | 0.335 / 0.386 | 0.703 |
| **Fastc, this decision** | **0.045 / 0.055** | **0.068 / 0.085** | **0.034 / 0.053** | **0.044** |
| Fastc, this decision, `FASTC_STDOUT=line` | 0.648 / 0.771 | 2.230 / 2.544 | | 0.637 |
| C `printf`, default buffering | 0.108 / 0.137 | 0.176 / 0.212 | 0.095 / 0.125 | 0.104 |
| C `printf`, `_IOLBF` | 0.744 / 0.913 | 2.361 / 2.648 | 0.358 / 0.438 | 0.727 |
| C, own 64 KiB buffer and `write` | 0.049 / 0.060 | 0.054 / 0.067 | 0.041 / 0.051 | 0.045 |
| Rust `println!` | 0.766 / 0.878 | 2.440 / 2.737 | 0.352 / 0.412 | 0.757 |
| Rust `BufWriter` (64 KiB) | 0.071 / 0.076 | 0.074 / 0.092 | 0.041 / 0.056 | 0.070 |
| Go `fmt.Println` | 1.048 / 1.239 | 2.685 / 2.951 | 0.636 / 0.767 | 1.058 |
| Go `bufio.Writer` (64 KiB) | 0.189 / 0.230 | 0.173 / 0.220 | 0.155 / 0.188 | 0.193 |

**Clang builds:**

| Implementation | File | Pipe to `cat` | `/dev/null` |
|---|---:|---:|---:|
| Fastc 0.2.1 | 0.146 / 0.174 | 0.207 / 0.234 | 0.128 / 0.151 |
| Fastc, line-buffered | 0.932 / 1.049 | 2.512 / 2.786 | 0.381 / 0.435 |
| **Fastc, this decision** | **0.049 / 0.054** | **0.062 / 0.067** | **0.036 / 0.048** |
| C `printf`, default buffering | 0.125 / 0.158 | 0.174 / 0.246 | 0.104 / 0.142 |
| C, own 64 KiB buffer and `write` | 0.033 / 0.040 | 0.036 / 0.040 | 0.023 / 0.029 |

To a file and to a pipe, `print` is now 2.7 times faster than 0.2.1's,
with GCC and with Clang. It is faster than C's `printf`, Rust's
`BufWriter` and Go's `bufio`, and within 10 to 25% of a hand-written C
loop. That C loop gives none of the guarantees above.

**A terminal** (200,000 lines into a pseudo-terminal read by the harness;
every implementation writes each line when printed): Fastc 0.2.1
0.347 / 0.533 s, line-buffered 0.332 / 0.429, this decision
0.277 / 0.312, C 0.318 / 0.435, Rust `println!` 0.343 / 0.436, Go
`fmt.Println` 0.419 / 0.492.

**stderr redirected to a file** (2,000,000 lines with `eprint`, one
`write` each, by decision): 0.608 / 0.672 s, against the line-buffered
build's 0.739 / 0.859 s. Bulk data belongs on stdout.

**Syscalls, allocations, memory and shared pipes** (GCC builds; syscalls
by `strace -c -f`, allocations by valgrind, peak RSS of the program
alone; torn lines are lines broken by another writer when four copies
print 8,000,000 lines into one pipe):

| Implementation | Syscalls, file | `write`s, pipe | Heap allocations | Peak RSS | Torn lines |
|---|---:|---:|---:|---:|---:|
| Fastc 0.2.1 | 8,045 | 8,003 | 1,000,001 (66 MB) | 1,920 KiB | 21,359 |
| Fastc, line-buffered | 2,000,042 | 2,000,000 | 1,000,001 (66 MB) | 1,896 KiB | 0 |
| **Fastc, this decision** | **549** (502 `write`, 5 `setitimer`) | **8,505** | **0** | **1,872 KiB** | **0** |
| C `printf`, default | | 8,003 | 1 | 1,560 KiB | 21,489 |
| C, own buffer | | 501 | 0 | 1,380 KiB | 20,755 |
| Rust `println!` | | 2,000,000 | 10 | 2,220 KiB | 0 |
| Rust `BufWriter` | | 716 | 11 | 2,056 KiB | 20,401 |
| Go `fmt.Println` | | 2,000,000 | (garbage-collected) | 6,780 KiB | 0 |
| Go `bufio.Writer` | | 501 | (garbage-collected) | 6,652 KiB | 21,550 |

Every block-buffered writer tears lines in a shared pipe: C's, the
hand-written one, Rust's `BufWriter` and Go's `bufio`. Those written one
at a time don't, but they pay 2,000,000 writes. Cutting each write at a
line end within `PIPE_BUF` gets both.

**Instructions** (valgrind callgrind, 200,000 lines to `/dev/null`; perf
counters aren't available in the container): 0.2.1 147.8 M (739 a line),
line-buffered 189.1 M (945), this decision 44.4 M (222). 0.2.1's profile:
about 45% `printf` machinery (`fprintf("%lld\n")` for `print(int)`),
about 15% `malloc` and `free` (an interpolated line was built in one
buffer, finished into a heap string, then copied into a second buffer),
and about 10% copies. Now: integer formatting 28%, appending to the output
buffer 23%, and the one copy of a formatted line 9%.

**Visibility**, measured by reading a pipe: three lines printed together
and then 1.9 s of computation with no print reached the reader 32 ms after
the program started, of which about 20 ms is starting the process. Under
0.2.1 they arrived at exit. `crates/cli/tests/print_output.rs` checks this
case for a release and a debug build, along with a file read while the
program waits on stdin.

**Size**: the output code costs file size. Hello World built by the
published v0.2.2 compiler is 22,568 bytes, against 17,520 from v0.2.1
(release footprint reports, runs 49351494428 and 49285459961; GCC 13.3).
Machine code grows by about 2.4 KB and the imports by 12 functions
(`isatty`, `fstat`, `poll`, `setitimer`, `sigaction` and others); the
code no longer fits one 4 KiB page, which accounts for the rest. The
64 KiB buffer is uninitialized data, so it adds nothing to the file and
only the pages written are resident (peak RSS above).

## Alternatives measured or rejected

- **Line buffering everywhere** (the first decision): one `write` a line,
  6 times slower to a file and 13 times slower to a pipe, where each line
  also wakes the reader. Java, Go and Rust programs pay this for their
  `print`. Fastc needn't, because the runtime knows when a line can
  matter.
- **0.2.1's block buffering plus a flush before waiting:** a line printed
  before a long computation still waits for the computation, and C's 4 KiB
  blocks tear lines in a shared pipe.
- **A clock check at each print** (flush when 10 ms have passed since the
  last write): it needs a next print to notice the time, so a burst
  followed by computation still waits. The timer replaced it.
- **A helper thread flushing every few milliseconds:** a thread in every
  program that prints, and a lock on every line.
- **`SIGALRM` / `ITIMER_REAL`:** shares its timer with `alarm()` and
  `sleep()` in C libraries, and can interrupt blocking calls. `timer_create`
  isn't on macOS. `ITIMER_VIRTUAL` only advances while Fastc code computes.
  A program waiting in C has already written its lines.
- **`writev`:** the output buffer is already contiguous, so `writev` would
  only save the copy of a line into it. That copy is 9% of the work, and
  without it the pipe's whole-line writes could not be cut.
- **Compiler fusion of consecutive prints** (one buffer for a loop's
  lines): the runtime buffer already gathers them with one copy each. The
  remaining step is formatting straight into the output buffer, which
  would save that copy. It is left for when it measures.

## History

The first version of this ADR (never released) made stdout line-buffered
in every program: the generated `main` called
`setvbuf(stdout, NULL, _IOLBF, 0)`. Best of 5 runs, 2,000,000 lines took
0.79 s to a file (from 0.17 s) and 2.35 s to a pipe (from 0.18 s), with
one `write` a line. The 0.2.2 release was held until this decision
replaced it.

## Tests

- `crates/cli/tests/print_output.rs`:
  - a release and a debug build print with stdout and stderr redirected
    to files, and the test reads the lines while the program is still
    blocked on stdin; with one file for both, they are in the order
    printed;
  - a burst of lines followed by a long computation reaches a pipe while
    the program computes (release and debug);
  - 200,000 lines with `eprint` lines between them keep their order in
    one file and in one pipe;
  - four programs printing into one pipe tear no line.
- `runtime/tests/test_main.c` `test_int_digits`: integer formatting
  against `snprintf` at every digit count's edges and at the ends of the
  range.
- `tests/golden/eprint.fc`: `eprint` with each kind of value, and
  `.stderr` holding its lines.
- `tests/golden/err_eprint.fc`: a function named `eprint` and a value
  that isn't `Show` are refused.
- Every golden program runs with stdout read through a pipe, so all of
  them run the buffered path with its whole-line writes.

## Exit checks for `eprint` (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its Tests section and
points 3, 4 and 6, each is met for `stderr_print`:

- **Each kind of value, separated by spaces, one line on stderr**
  (`tests/golden/eprint.fc` with `.stderr`), and with no arguments an
  empty line, in debug and release (`crates/cli/tests/print_output.rs`
  `no_arguments_write_an_empty_line`).
- **Order and whole lines:** stdout and stderr redirected to files and
  to one file, read while the program waits on stdin; 200,000 lines with
  `eprint` lines between them keep their order in one file and in one
  pipe, in debug and release (`crates/cli/tests/print_output.rs`).
- **Refusals:** a function named `eprint` and a value that isn't `Show`
  (`tests/golden/err_eprint.fc`), and a module import taking the name
  (`tests/golden/err_import_eprint.fc`, with
  `tests/golden/modlib/eprint.fc`).
- **No allocation** (point 6): `eprint` is emitted through `print`'s
  formatting into a stack buffer; the golden's debug run finds nothing
  leaked. No allocation count is recorded for `eprint` alone, so none
  is claimed beyond `print`'s.
- No formatter test: a builtin call has no syntax of its own.
