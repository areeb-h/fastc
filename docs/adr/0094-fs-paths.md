# ADR 0094: std.fs paths — what is at a path, its canonical form, and errors

- **Status:** Accepted 2026-12-15; implemented; Preview since 2026-12-18
  with std.fs (ADR 0070 batch 3; exit checks at the end)
- **Date:** 2026-12-15
- **Builds on:** ADR 0074 (std.fs whole files, which left metadata
  undecided), ADR 0091 section 7 (the self-hosted module loader, which
  found the gap)

## Context

The module loader (`crates/syntax/src/module_loader.rs`) asks three
things of the file system before it reads a module: whether a path is a
file, a folder or a symbolic link, and the path's canonical form, so a
module reached two ways is loaded once and a link out of the project root
is refused. ADR 0074 gave Fastc whole files only, so the self-hosted
loader (SH3c) couldn't be written without an `extern` declaration of
`stat` in the compiler's own sources. The owner's direction is to close
such gaps in the language.

## Decision

`std.fs` gains a type and four functions.

```fastc
export type Entry = RegularFile | Directory | SymbolicLink | Special
export fn entry(path: str) -> Entry fails FsError
export fn link_entry(path: str) -> Entry fails FsError
export fn exists(path: str) -> bool
export fn canonical(path: str) -> str fails FsError
```

```fastc
import std.fs
import std.fs.{Entry}

match fs.entry("src") catch Special {
    Directory => print("a folder")
    _ => print("not a folder")
}
print(fs.canonical("./src/../src/app.fc") catch "")   # /home/me/project/src/app.fc
```

- **`entry` follows symbolic links** (`stat`), so it never gives
  `SymbolicLink`; a link to nothing is `NotFound`. **`link_entry`** looks
  at the path itself (`lstat`): `SymbolicLink` for any link, wherever it
  leads. `Special` is anything else: a device, a pipe, a socket.
- **`exists`** is `entry` succeeding. It answers `false` for any failure,
  a denied search included, so a program that must tell those apart calls
  `entry`.
- **`canonical`** is `realpath`: absolute, with every link, `.` and `..`
  resolved. The path must exist. The result is read into 4096 bytes
  (`PATH_MAX` on Linux); a longer one is `Other(path, code)` with
  `ENAMETOOLONG`, and one that isn't UTF-8 is `NotUtf8(path)`.
- **Errors are `FsError`,** from `errno` with the path given (see
  "Errors, one errno each" below).
- **A variant per answer, not booleans.** `is_file`, `is_dir` and
  `is_symlink` would each repeat the system call and invite asking two
  questions of a path that changed in between; one `match` on `Entry`
  asks once.
- **POSIX only,** as ADR 0074: two shim functions in `std/fs.c`
  (`fastc_fs_entry`, `fastc_fs_canonical`), added to std.fs's existing
  extern block.

## Errors, one errno each

Porting the loader showed a second gap: its messages are Rust's
`io::Error` text, "can't read a/b.fc: Not a directory (os error 20)",
and ADR 0074's `FsError` folded several errnos into one variant
(`ENOENT` and `ENOTDIR` into `NotFound`; `EACCES`, `EPERM` and `EROFS`
into `Denied`), so a program could not say what had happened. Now:

```fastc
export type FsError =
    NotFound(path: str) | NotDirectory(path: str) | Denied(path: str)
    | IsDirectory(path: str) | NotUtf8(path: str) | Other(path: str, code: int)
export fn code(e: FsError) -> int
export fn describe(e: FsError) -> str
```

- **Each variant but `NotUtf8` and `Other` is one errno:** `NotFound`
  `ENOENT`, `NotDirectory` `ENOTDIR` (a part of the path before the last
  is a file), `Denied` `EACCES`, `IsDirectory` `EISDIR`. `EPERM`, `EROFS`
  and everything else are `Other` with their number. A path through a
  file was `NotFound`; it is `NotDirectory`, as POSIX and Rust's
  `ErrorKind::NotADirectory` say.
- **`code(e)`** is the errno (0 for `NotUtf8`, which is no system
  error); **`describe(e)`** is the system's text (`strerror_r`), "not
  UTF-8" for `NotUtf8`. Rust's `io::Error` prints the same text with
  " (os error N)" after it.
- **Adding a variant breaks an exhaustive `match`** without `_`;
  `examples/io/line_count.fc` gains its `NotDirectory` arm and prints
  `Other` with `describe`. std.fs was experimental then, so this was
  allowed without a migration note.

## Found along the way

Writing the rejection cases showed `x catch e { … }` on an expression
that had already failed to check (an unknown module or function) also
reported each use of `e` as undefined: the checker refused to name an
error it couldn't see. It now names it with the error type, so only the
real mistake is reported (`tests/golden/err_catch_unknown_value.fc`).

Testing `describe` found a second: `f() catch e { print("{e}") }` as a
statement was refused when `f` gives a value, "expected str, found
nothing", though nothing reads the value and `f()?` may be a statement.
A `catch` that is a statement now has a block of plain statements, like
one on a call that gives nothing; the value is dropped
(`tests/golden/catch_statement_block.fc`).

## Not decided here

- Size, times, permissions and owners; listing, making and removing
  folders; removing and renaming files; reading a link's target without
  following it. Each comes when a program needs it.
- A path type. A path is still a `str`; a canonical path that isn't
  UTF-8 is an error, not a value.

## Validation

- `crates/cli/tests/std_files.rs`
  (`entries_and_canonical_paths_match_the_file_system`): a folder, a
  file, links to each, a path through a linked folder, a path with `.` and
  `..`, and `/dev/null` give the same entry, link entry and canonical path
  as Rust's `fs::metadata`, `fs::symlink_metadata` and `fs::canonicalize`;
  a missing path and a dangling link are `NotFound` and a path
  through a file is `NotDirectory`, and a dangling link is a `SymbolicLink` to `link_entry`
  while `exists` is `false`.
- `std_files.rs` (`each_error_is_one_errno_with_the_systems_text`): a
  missing path, a path through a file, a folder and a link loop give the
  variant, `code` and `describe` that match Rust's `raw_os_error` and
  `io::Error` text; a non-UTF-8 file is `NotUtf8` with code 0.
- `fastc docs std.fs --json` lists the new signatures.

## Consequences

- The self-hosted loader (ADR 0091 section 7) is ported on these
  functions, without an `extern` in the compiler's own sources, and
  matches Rust's messages through `fs.code` and `fs.describe`.
- `std.fs` was experimental when this was written; since ADR 0070 batch
  3 it is Preview, and these functions change only through an ADR
  revision.

## Exit checks (ADR 0070 batch 3, 2026-12-18)

This ADR had no exit-check section. Written from its decision and
Validation section, each is met:

- **`entry`, `link_entry`, `exists` and `canonical` agree with the
  system:** a folder, a file, links to each, a path through a linked
  folder, `.` and `..`, and `/dev/null`, against Rust's
  `fs::metadata`, `fs::symlink_metadata` and `fs::canonicalize`; a
  dangling link is `SymbolicLink` to `link_entry`, `NotFound` to
  `entry` and `false` to `exists` (`crates/cli/tests/std_files.rs`
  `entries_and_canonical_paths_match_the_file_system`).
- **One errno per variant, and the system's text:** a missing path, a
  path through a file, a folder and a link loop against Rust's
  `raw_os_error` and `io::Error` text; `NotUtf8` with code 0
  (`each_error_is_one_errno_with_the_systems_text`).
- **A path holding NUL** is `Other` with EINVAL for `entry`,
  `link_entry` and `canonical`, and `exists` is `false`
  (`empty_files_nul_paths_and_folders_are_boundaries_of_their_own`).
- **Deviation:** a canonical path over 4096 bytes (`ENAMETOOLONG`) has
  no test; making one needs a folder chain deeper than `PATH_MAX`, and
  `realpath` refuses it before Fastc sees a result. `Denied` is
  untested, as ADR 0074's exit checks record.
- The signatures in `fastc docs std.fs --json`.
