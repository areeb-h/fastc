# ADR 0158: Embedding a file's text when compiling

- **Status:** Accepted 2027-01-02 by the owner, with the recommended answer
  to each question at the end. Nothing here is implemented; nothing is
  built before 0.4.0 is on `main`.
- **Builds on:** ADR 0116 (module constants), ADR 0113 (the module contract
  and who may choose what a build reads), ADR 0051 (packages), ADR 0112
  section 3 (what the compiler needs before it can leave Rust).
- **Numbering:** 0150 to 0157 are taken by the 0.4.0 work.

## Context

`fastc` is one file. It carries std's sources, the C runtime, the guide and
the examples: 115 files, 1.1 MB, all of them text. Rust puts them in with
`include_str!`. Fastc has no way to.

Programs want the same: a page template, an SQL schema, a word list, a
license, without a folder that must travel beside the program.

## Decision

```fastc
const GUIDE = embed("docs/guide.md")
export const SCHEMA = embed("sql/schema.sql")

fn main() {
    print(GUIDE)
}
```

`embed` gives the text of a file as it is when the program is compiled. It
is written in one place only, as the whole value of a module constant, with
the path as a plain text in quotes. The constant is a `str` like any other
(ADR 0116).

- **No new word.** A constant's value has no function calls today, so
  `embed(…)` there can't mean anything else. A function may still be named
  `embed`.
- **The path starts at the project's folder**, as an import does: the
  nearest `fastc.toml`'s, or the file's own folder without one. In a
  package it starts at the package's. It uses `/` on every system.
- **The bytes are the file's.** Line ends, a byte order mark and a missing
  last newline stay. A file that isn't UTF-8 is refused.
- **Limits.** 8 MiB a file, as for a source, and 32 MiB in one program. A
  file embedded twice is read and held once.
- **When the file changes, the program is built again**: its text is in the
  generated C, which the cache's key is made from.

### What it may read

Compiling a program must not be a way to read the machine it is compiled
on. A package that could embed `~/.ssh/id_ed25519` would put the key in the
program you publish.

- The file must lie in the project's folder after every link is resolved,
  and be a regular file. This is the check imports already pass.
- A package reads only its own folder, whatever its `fastc.toml` says.
- The project being built may name more folders, in its own `fastc.toml`:

  ```toml
  [package]
  name = "fastc_compiler"
  embed = ["../std", "../runtime", "../docs", "../examples"]
  ```

  `embed("../std/http.fc")` is then allowed. ADR 0113 already refuses a
  `fastc.toml` that another user could have written.
- No pattern, no folder, no environment variable and no web address. What a
  program embeds can be read off its source.

The file is opened without blocking, and checked and read through that one
open file, so a pipe can't hold up the build and a link swapped after the
check changes nothing. (Added 2027-01-02 after a security review, as is the
next paragraph.)

**What this doesn't cover: building a project you don't trust.** Its own
`fastc.toml` may name any folder, and after `git clone` the file is yours,
so ADR 0113's check passes. That matters where such code is compiled but
not run as you: a service that compiles, a CI job that keeps the program,
an editor that opens the folder. See "Open" at the end.

An embedded file is in the program for anyone to read. Secrets belong in
the environment (ADR 0074).

### Errors

Each points at the path in the source, and none quotes the file:

```text
error: there is no file `docs/gide.md` in the project's folder
error: `../notes.md` is outside the project's folder
help: name its folder in fastc.toml: `embed = [".."]` under [package]
error: `logo.png` isn't UTF-8 text; `embed` reads text only
error: `embed` is the whole value of a constant, like `const PAGE = embed("page.html")`
error: `embed` takes a path written in quotes, without `{…}`
```

### In the tools

- `check`, `check-buffer` and the editor read the file too, so its errors
  appear while writing. The editor's stored results depend on it.
- `fastc symbols` and `fastc docs` show `embed("docs/guide.md")` and the
  size, not the text.
- The formatter leaves it alone. Go to definition on the path opens it.
- The browser build works: the text is in the program.

## How it is built

The module loader reads the files, as it reads modules, and hands their
text on. The checker and the generator still open nothing, and a constant's
text already becomes one static in C. So the change is in the loader, in
the evaluation of constants and in `fastc.toml`, in Rust and in the Fastc
ports, with the self-hosting scripts comparing the two.

Module loading is a section 8 path of the
[security guidelines](../security-guidelines.md): an independent review
before `main`. It should try to read outside the folder by `..`, by links
(in the project, in a package, swapped during the build), by absolute
paths, by a package's own `embed` list, and through a pipe or a device.

Experimental at first. Slices: the constant and its checks; the
`fastc.toml` list; the tools. Recipe: a server with its page in a file of
its own.

## What the compiler does with it

One module lists the files, one line each, as
`crates/syntax/src/std_library.rs` and `RUNTIME` in `crates/cli/src/main.rs`
do. The `fastc.toml` above serves while `compiler/` and `crates/` stand
side by side.

SQLite, which the Rust build compiles in as an object, isn't text to embed.
How the Fastc compiler links it belongs to porting `db`.

## Evidence so far (2027-01-02)

The feature isn't built, but its cost can be measured, as the result is a
constant. 105 of the files Rust embeds (884 KB) as text constants in one
module, with today's compiler:

| | check | build, cold | program |
|---|---|---|---|
| 105 files, 884 KB, all used | 0.03 s | 0.3 s | 0.98 MB |
| the same, `--debug` | | 0.8 s | 3.0 MB |
| one text of 7.2 MB | 0.10 s | 0.6 s | 7.3 MB |

Text that the program doesn't use is left out of it by the C compiler. The
runtime was built already; single runs on this container.

## Alternatives

- **A script that writes a module of constants.** Needs no language change,
  and the table shows that it works. But 1 MB of copies would sit in git,
  or every build would need a step before it, and a copy can be older than
  its original. Each program that wants a template would write the script
  again.
- **Raw strings in the source** (`"""…"""`). Fine for a short text. Six of
  the compiler's files contain `"""` themselves, the guide among them.
- **`embed` anywhere, as a function.** It would need a name taken from
  every program, and a rule for paths that are computed.

## Not decided here

- Bytes that aren't text, such as images. They need constants of type
  `[byte]`, which ADR 0116 doesn't have. Nothing in the compiler needs
  them; `embed` can give them once such constants exist.
- Whole folders, and embedding compressed.

## Decided by the owner (2027-01-02)

Each as recommended:

1. **`embed` in the language** (recommended), or the script above.
2. **The `embed` list in `fastc.toml`** (recommended), or only files inside
   the project's folder. The second is simpler, and the compiler's
   `fastc.toml` would then have to move to the top of the repository, which
   changes every import in `compiler/`.

## Open: folders outside the project (2027-01-02)

Raised by a security review after the approval, for the owner to decide
before the `embed` list is built. Recommended: the list in `fastc.toml`
only asks. A folder outside the project is read when the command line
allows it too, as `fastc build --embed-from ../std`; without that, `build`,
`check` and the editor refuse it and name the option. Files inside the
project need nothing. The other way is to keep the list as approved and
say in the guide that a project you don't trust is built in a container.
