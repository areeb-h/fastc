---
title: Files and the environment
description: Read and write whole files, ask what is at a path, handle file errors, and read environment variables and secrets.
status: std:fs, std:process
---
## Files

@example std/fs.fc run

[std.fs](../std/fs.html) (Preview, Linux) reads and writes whole files:

- `read(path) -> [byte]`, `read_text(path) -> str`, `write(path, bytes)`, `write_text(path, text)`. `write` creates or empties the file.
- Errors are `FsError`, carrying the path: `NotFound` (ENOENT), `NotDirectory`, `Denied` (EACCES), `IsDirectory`, `NotUtf8`, or `Other(path, code)` for any other errno. `fs.code(e)` is the errno and `fs.describe(e)` the system's text.
- `entry(path)` says what is there (`RegularFile`, `Directory`, `SymbolicLink`, `Special`), following links; `link_entry` doesn't follow the last one. `exists(path)` is false on any failure. `canonical(path)` resolves links, `.` and `..`.
- Not yet: listing or making folders, metadata, streaming.

`import std.fs.{FsError}` brings the variants for a `match`. Two modules with an error case of one name are told apart by qualifying: `fs.Denied(path:) => …`.

## Environment variables

@example guides/env.fc run

- `env(name)` gives `str?`: `none` when unset, `""` when set to nothing.
- `env_secret(name)` gives a `Secret[str]?` for a password, token or key, so it can't be printed or logged by mistake.
- A bad name (empty, or holding `=` or NUL) fails with `EnvError.InvalidName`; a value that isn't UTF-8 with `ValueNotUtf8`.
- Don't declare `getenv` in an `extern` block, and don't pass secrets on the command line, where other users can see them.
