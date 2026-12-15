# ADR 0074: std.fs and std.process — files and program arguments

- **Status:** Accepted 2026-12-14; implemented, experimental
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

## Not decided here

- Streaming (open, read some, seek), directories, metadata, removing and
  renaming files, environment variables, and the exit status. Each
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
