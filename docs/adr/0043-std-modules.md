# ADR 0043 — `std` modules: names, shipping and stability

- **Status:** Accepted 2026-12-11. Loading is implemented: `std.*` imports
  are served from `STD_SOURCES` in `crates/syntax/src/std_library.rs`, the
  project's `std/` folder is refused, and std modules are keyed by `<std>/`
  paths. `std.sqlite` (ADR 0045), `std.net` (ADR 0044) and `std.http`
  (ADR 0046) ship, listed
  in the `std_modules` manifest entry and by `fastc agent`;
  `fastc docs std.sqlite --json` prints a module's exports.
- **Date:** 2026-12-11

## Context

Helix changed `std` after its release, and programs that had worked stopped
compiling (design §13, `helix-lessons.md`). The roadmap therefore requires
`std` names to be settled in an ADR before the first release, and ADR 0042
(C interop) can't be implemented until this one is accepted, because its
exit check is the `std.sqlite` and `std.net` wrappers.

Modules exist (ADR 0041): `import a.b` loads `a/b.fc` from the entry file's
folder. Packages (`fastc.toml`) wait until after the web service. The
standard library roadmap lists candidate modules (`std.fs`, `std.json`,
`std.time`, …). It says those names are candidates, not promises. It also
puts SQLite in packages, which conflicts with the phase 4 exit check.

## Decision

1. **`std` is modules shipped inside the compiler.** `import std.net`
   loads `std/net.fc` from the compiler binary, never from disk. The
   sources live in the repository's top-level `std/` directory and are
   embedded at build time, as the runtime is. A project can't replace or
   shadow them. A project file reached as `std/…` is refused: "`std` is
   reserved for the standard library".
2. **One level of names:** `std.net`, `std.sqlite`, `std.fs`. Each is a
   short lowercase noun, the name people already use for the area. There
   is no `std.net.tcp`: a module that grows too big is a sign the boundary
   is wrong, not a reason to nest.
3. **std modules are ordinary modules.**
   - They follow ADR 0041: private by default, `export`, definitions only,
     no cycles, the same qualified names.
   - They may import each other. They can't import a project's modules.
   - A std module's C names are made from its `std/` path with a std
     marker, so they can't collide with a project file of the same name.
4. **What goes in `std` and what stays built in.**
   - Methods on built-in types (`s.split`, `xs.sum`, `m.get`) and
     `print`/`panic` stay built in.
   - Anything that reaches the system or a C library is a std module:
     files, sockets, time, processes, SQLite. That way, the code that
     reaches C (ADR 0042) is always in `std/`, and every `extern` block in
     the repository is counted in one place.
5. **`std.sqlite` is in `std`.** The conflict with the standard library
   roadmap is resolved this way:
   - The web service, the language's reason to exist, needs it before
     packages exist.
   - SQLite's C API has been stable for two decades and is public domain.
   - It costs nothing unless imported: `-lsqlite3` is linked only for a
     program that imports `std.sqlite`.

   PostgreSQL and other integrations go in packages, as the standard
   library roadmap says. That roadmap's SL11 line is corrected to match.
6. **Stability.**
   - Amended by ADR 0070 (2026-12-15): a std module's level is its entry
     in `docs/capabilities-v1.json`, and it is promoted like any other
     item (ADR 0065). It is labelled everywhere: the capability manifest,
     `fastc agent` and the docs. The text this replaces kept every module
     experimental "until the first release", whatever its evidence.
   - From the first release in which a module is Preview, its exported
     names and signatures are frozen. A name never changes meaning after
     that. Removing one takes a deprecation that lasts a full release,
     with a diagnostic naming the replacement. Releases `v0.2.0` to
     `v0.2.4` shipped every module as experimental; `v0.2.5` made
     `std.net` Preview (on Linux), so its names are frozen from that
     release and the other modules' are not yet. `v0.2.6` added std.sql,
     std.postgres and std.uuid, all experimental, and moved `SqlError` and
     the other engine-neutral names from std.sqlite to std.sql, which the
     rule allows because std.sqlite was experimental. `v0.2.7` added
     std.time ([ADR 0106](0106-std-time.md)), experimental.
   - std has no version of its own; it is the compiler's.
7. **Each std module gets its own ADR before code**, listing its exported
   types, functions and failures. This ADR settles only the rules. The
   names in the standard library roadmap stay candidates until their
   module's ADR accepts them.
8. **Diagnostics and tools.**
   - `import std.nope` → "no std module `nope`", with help listing the
     ones that exist, or naming the closest one.
   - The capability manifest gains a `std_modules` list with each
     module's status.
   - `fastc agent` lists the std modules.
   - `fastc docs std.net` prints a module's exports, from the same
     compiler data as `check`.

## Rejected alternatives

- **std on disk** (next to the compiler, or a configurable path). The
  compiler and its std could then drift apart, and a project could
  shadow `std/`, which is the hijack the roadmap names.
- **Nested names** (`std.net.http.server`). Every level is another name
  to freeze at release, and other languages' deep std trees are hard to
  discover.
- **SQLite as a first-party module outside `std`** (`ext.sqlite`). This
  would add a third namespace before packages exist and still need
  freezing, only under another name.
- **Moving built-in methods into std modules** (`import std.text` for
  `split`). This would break every existing program and every golden,
  for no gain.

## Consequences

- The module loader gains an embedded source set alongside the project
  root, and the native cache keys std sources by compiler identity.
- ADR 0042 can be implemented once this is accepted, starting with the
  `std.net` and `std.sqlite` module ADRs.
- Packages, when they come, can't use the name `std`.
