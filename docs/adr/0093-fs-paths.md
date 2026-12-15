# ADR 0093: std.fs paths — what is at a path, and its canonical form

- **Status:** Accepted 2026-12-15; implemented, experimental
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
- **Errors are ADR 0074's `FsError`,** from `errno` with the path given:
  `NotFound` (also for a path through a file, `ENOTDIR`), `Denied`,
  `Other`.
- **A variant per answer, not booleans.** `is_file`, `is_dir` and
  `is_symlink` would each repeat the system call and invite asking two
  questions of a path that changed in between; one `match` on `Entry`
  asks once.
- **POSIX only,** as ADR 0074: two shim functions in `std/fs.c`
  (`fastc_fs_entry`, `fastc_fs_canonical`), added to std.fs's existing
  extern block.

## Found along the way

Writing the rejection cases showed `x catch e { … }` on an expression
that had already failed to check (an unknown module or function) also
reported each use of `e` as undefined: the checker refused to name an
error it couldn't see. It now names it with the error type, so only the
real mistake is reported (`tests/golden/err_catch_unknown_value.fc`).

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
  a missing path, a path through a file and a dangling link are
  `NotFound`, and a dangling link is a `SymbolicLink` to `link_entry`
  while `exists` is `false`.
- `fastc docs std.fs --json` lists the new signatures.

## Consequences

- The self-hosted loader (ADR 0091 section 7) can be ported without an
  `extern` in the compiler's own sources.
- `std.fs` is still experimental; these four functions may change with it.
