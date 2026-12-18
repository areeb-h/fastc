# ADR 0074: std.fs and std.process — files and program arguments

- **Status:** Accepted 2026-12-14; implemented. Amended 2026-12-15:
  environment variables (`env`, `env_secret`). `std.fs` is Preview since
  2026-12-18, qualified on Linux (ADR 0070 batch 3; exit checks at the
  end); `std.process` stays experimental.
- **Date:** 2026-12-14
- **Builds on:** ADR 0043 (std modules, each with its own ADR), ADR 0042
  (C interop and std shims), ADR 0044 (std.net's shape: a handle type
  closed when dropped, typed errors from `errno`), ADR 0071 section 4
  (gaps 1 and 2, found by the self-hosted lexer), and
  `research/selfhost-abi/` (a bounded file ABI that no Fastc program
  could call).

## Context

A Fastc program couldn't be given a path or read a file. `main` takes
no arguments, and the only way to read was an `extern` declaration of
`read` on stdin (the self-hosting drivers did this). A compiler, a
formatter or any command-line tool needs both. ADR 0071 recorded them as
gaps 1 and 2.

## Decision

Two std modules, each a C shim beside its Fastc source, like std.net.

**`std.process`**

```fastc
export type ArgError = NotUtf8(index: int)
export fn args() -> [str] fails ArgError
```

- `args()` gives the arguments after the program's name:
  `./app in.fc out.c` gives `["in.fc", "out.c"]`. An argument that isn't
  UTF-8 fails with its index; there is no lossy conversion.
- A program that imports std.process gets
  `int main(int argc, char **argv)`, which hands the arguments to the
  shim before anything runs. Other programs keep `int main(void)`, so
  their generated C doesn't change.
- Under `fastc test`, `args()` is empty: the runner's own argument (the
  test's index) isn't the program's.

**`std.fs`**

```fastc
export type FsError =
    NotFound(path: str) | Denied(path: str) | IsDirectory(path: str)
    | NotUtf8(path: str) | Other(path: str, code: int)
export fn read(path: str) -> [byte] fails FsError
export fn read_text(path: str) -> str fails FsError
export fn write(path: str, data: [byte]) fails FsError
export fn write_text(path: str, text: str) fails FsError
```

- Whole files only. `read` asks `fstat` for a regular file's size and
  reads it in one call into storage of that size; a pipe or terminal
  (`"/dev/stdin"`) is read to its end in 64 KiB pieces. A directory is
  `IsDirectory`.
- `write` creates the file or empties it, then writes every byte
  (partial writes and `EINTR` are retried in C). It doesn't sync, keep
  permissions of a file it replaces beyond what `open` does, or write
  atomically.
- Each error carries the path. `ENOENT` and `ENOTDIR` are `NotFound`;
  `EACCES`, `EPERM` and `EROFS` are `Denied`; anything else is
  `Other` with its `errno`. (Superseded by [ADR 0094](0094-fs-paths.md):
  each variant is now one `errno`, with `NotDirectory` for `ENOTDIR`,
  and `fs.code` and `fs.describe` give the number and the system's
  text.)
- The descriptor is a handle type (`c_int drop close`): it is closed
  when the function returns by any path, failures included.

## Validation (2026-12-14)

- `crates/cli/tests/std_files.rs`: `examples/io/line_count.fc` run with
  real arguments (a file, a file that isn't UTF-8, a missing file, a
  directory); files written and rewritten and read back by Rust byte
  for byte; an argument that isn't UTF-8, an empty one and one with a
  space.
- `fastc examples line-count`, checked and run by
  `tests/embedded_examples.rs` (with no arguments).
- A debug build (GCC, ASan and UBSan) of a program using every function,
  clean.
- The self-hosting drivers (`compiler/io.fc`) read their source with
  `fs.read_text` from the path in `args()`, or `"/dev/stdin"`; their
  `extern` declaration of `read` is gone. Lexer parity holds (356
  files).

## Amendment (2026-12-15): environment variables

Programs read settings such as `PORT` and secrets such as a database URL
from the environment, and four files in the repository declared C's
`getenv` in an `extern` block of their own to do it (the `todo_server`
example and three benchmarks). std.process gains:

```
export type EnvError = InvalidName(name: str) | ValueNotUtf8(name: str)
export fn env(name: str) -> str? fails EnvError
export fn env_secret(name: str) -> Secret[str]? fails EnvError
```

- `env(name)` is `none` when the variable isn't set and `""` when it is set
  to nothing; the two are different answers, as they are to every POSIX
  program.
- A name the system can't look up is refused before C sees it: empty,
  holding `=`, or holding a NUL byte (which C would stop at, reading a
  different name). A value that isn't UTF-8 is `ValueNotUtf8`, not `none`
  or replaced characters, so a program never reads text that wasn't
  there. (`NotUtf8` is `ArgError`'s case; a module's case names are
  unique.) Neither error quotes the value.
- (Amended 2026-12-16.) A path holding a NUL byte is refused the same way
  by every `std.fs` function: `Other(path, 22)` (EINVAL), where it
  panicked before, so a path from input can't end the program.
- `env_secret(name)` is the same value as a std.secret `Secret[str]`: not
  printed, logged or compared with `==`, read with `.reveal()` where it is
  used. Secrets belong in the environment or a file, not on the command
  line (ADR 0099), and this keeps them out of output on the way in.
- Under `fastc test`, `env` reads the environment the test runs in; unlike
  `args()`, the runner's environment is the program's.
- Setting and removing variables isn't offered: `setenv` isn't safe beside
  the C library's own readers, and a program's settings are read at start.

The lookup is one function in std.process's existing shim, so no extern
block is added; the four `getenv` blocks are gone (ADR 0042's count).
Evidence: `crates/cli/tests/std_files.rs`
(`environment_variables_are_read_with_typed_errors_and_secrets_stay_hidden`:
set, empty and missing variables, each refused name, a value that isn't
UTF-8, and a secret token that appears nowhere in stdout or stderr); the
benchmarks print the same results as before.

## Not decided here

- Streaming (open, read some, seek), directories, metadata, removing and
  renaming files, and the exit status. (Environment variables came with
  the amendment below.) Each
  comes when a program needs it, with its own decision. (What is at a
  path and its canonical form came with
  [ADR 0094](0094-fs-paths.md).)
- Windows. The shims are POSIX; nothing has been tried elsewhere.
- Paths as their own type. A path is a `str`, so a file name that isn't
  UTF-8 can't be named.

## Consequences

- Command-line tools, the self-hosted compiler among them, can be
  written without C.
- Two more extern blocks in the repository, both in std (ADR 0042
  counts them).

## Exit checks for std.fs (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its std.fs decision,
the NUL-path amendment of 2026-12-16 and ADR 0094, each is met for the
`fs` module; `std.process` is not promoted (it imports std.json and
std.secret, both experimental, and its exit status is undecided).

- **Whole files, byte for byte:** files written, rewritten shorter and
  read back by Rust (`crates/cli/tests/std_files.rs`
  `written_files_hold_exactly_the_bytes_given`); text that isn't UTF-8
  is `NotUtf8`, a missing file `NotFound`, a folder `IsDirectory`
  (`line_count_reads_arguments_and_reports_typed_errors`, with
  `examples/io/line_count.fc`).
- **Boundaries:** an empty file written and read as bytes and as text,
  `/dev/null` (no size) read to its end, a folder read and written as a
  file, and a path holding NUL refused by every function as `Other`
  with EINVAL (22) before any system call, creating nothing
  (`empty_files_nul_paths_and_folders_are_boundaries_of_their_own`).
- **Resources:** the whole file is held in memory, in storage of its
  size for a regular file. The descriptor is closed on every path,
  failures included: 2,000 rounds of writes, reads and failed reads
  under a limit of 64 descriptors
  (`every_descriptor_is_closed_on_every_path`). Its tests are Rust
  tests rather than goldens because they need real files and folders.
- **Errors, one errno each:** ADR 0094's checks below.
- **Deviation: `Denied`** (EACCES) has no test. The test suite runs as
  root here, where permission checks pass, and a test that skips as
  root would prove nothing on this machine. The mapping is one line of
  `std/fs.c` (`fastc_fs_reason`), shared with the variants that are
  tested.
- **Not covered: a second target.** The shims are POSIX and have run
  on Linux only; ADR 0065 asks for a second target for Stable, not
  Preview.
- No formatter test: a std module adds no syntax.
