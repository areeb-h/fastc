# ADR 0111: Grouped module imports, `import std.{http, json}`

- **Status:** Accepted 2026-12-16; implemented; Preview since ADR 0070
  batch 4 (2026-12-18), with ADR 0113's module contract
- **Date:** 2026-12-16
- **Builds on:** ADR 0043 (std modules), ADR 0051 (packages), ADR 0091
  (the module loader and its Fastc port)
- **Plan:** `docs/grouped-imports-implementation-plan.md` (branch
  `language/grouped-imports`)

## Context

An import names one module, `import std.fs`, or names exported by one
module, `import std.http.{serve, Request}`. A program using several std
modules writes one line for each. `import std.{http, json}` parses
today, as names imported from a module called `std`, and fails: `std`
is not a module.

## Decision

### 1. The rule

`import P.{a, b, …}` keeps its meaning, names exported by module `P`,
whenever `P` can be a module. When `P` is a *namespace*, a prefix that
can't be a module, the braces list modules instead: the import is the
imports `import P.a`, `import P.b`, …, in the order written.

`P` is a namespace when:

- it is `std` alone (std modules have one-level names, ADR 0043, so
  `std` is never a module); or
- the importing module is not a std module, `P`'s first segment is not
  a dependency the importing module may use (a package's root is a
  module, ADR 0051), there is no file `P.fc` (on disk or as an editor
  overlay) and there is a folder `P`, both from the folder module
  paths start from: the project's, or the package's for a module inside
  a package.

Nothing else is a namespace. In particular a missing `P` with no folder
keeps today's "no module `P`" error, so a misspelt module doesn't turn
into a misleading "no module `P.a`".

### 2. No ambiguity, by construction

A name in braces is an export when `P` is a module and a module when it
isn't, never both: a namespace has no exports. When `P` is a module and
the folder `P` also holds a module named like one of the braces' names,
the import still means the export, exactly as before; the old program
keeps its meaning and its diagnostics. So the loader needs no
ambiguity error, and none of the plan's resolution-dependent cases
arise.

### 3. Zero cost: expanded by the loader

The parser, the syntax tree, the formatter and their Fastc ports are
unchanged: the form already parses. The loader expands a group before
following the module's imports, into ordinary whole-module imports,
each spanning its own name. Everything downstream (symbol tables, the
checker, generated C, the build cache's graph snapshot) sees exactly
what one import per line gives, so a program's checked symbols,
diagnostics after loading, generated code and binary are the same
either way. Each module is loaded once, as before; duplicate names are
the duplicate imports they were (`json` imported twice is refused the
same way).

The bounds are the existing ones: the graph's edge budget counts the
expanded imports, and each expanded path is checked by `ModulePath`
(4096 bytes, 64 segments).

View expansion (ui/mod.rs) adds `import std.html` unless the file
imports it; `import std.{html, …}` counts as importing it.

### 4. One level only; no aliases

Nested groups, `std.{json.{encode, decode}, time}`, and a root group,
`import { … }`, are rejected, not deferred:

- A name's meaning would depend on its depth: module at one level,
  export at the next. A reader can't tell which without walking the
  tree, and a root group must resolve each name against std, the
  project and every package at once.
- Every tool would pay again: a recursive grammar in both parsers,
  nested line breaking and comments in both formatters, completion and
  rename at each depth in the LSP, and a pattern-based VS Code grammar
  that handles nested braces poorly.
- `grep "import std.json"` stops finding a module's users, one long
  statement becomes a merge-conflict point, and the same import gains
  several spellings.
- What it saves is a line per module: `import std.json.{encode,
  decode}` already exists.

Aliases are out of this batch. (ADR 0116 adds them, experimentally:
`import std.{math as m, json}` gives each member its own alias.)

### 5. Parity

The Fastc loader (`compiler/syntax/loader.fc`) expands groups by the
same rule, and `scripts/self-host-loader.sh` compares the two loaders'
graphs and errors over the repository and its fixtures.

## Consequences

- `import std.{http, json, time}` and `import geo.{shapes, units}` (a
  project folder) work; old imports keep their exact meaning.
- Tools that read a loaded graph (symbols, the LSP, `fastc check`) see
  the expanded imports, each with its name's span, so hover and
  go-to-definition work on each name.
- A file read without the loader (the parser dump, `fastc fmt`) shows
  the group as written.

## Exit checks (added 2026-12-18, ADR 0113)

This ADR had none. Written from its decision, each is met:

- Section 1, groups under a namespace: `std` in
  `tests/golden/imports_grouped.fc`, a project folder with no std module
  in `imports_grouped_local.fc` (on one line, and over several with a
  trailing comma), and the loader's unit test
  `groups_under_a_namespace_list_modules`.
- Section 2, an export list after a module keeps its meaning:
  `imports_grouped_local.fc`'s `import modlib.shapes.{Shape}` and the
  unit test `groups_after_a_module_keep_their_meaning`.
- Section 3, each expanded name located as its own import:
  `err_import_group_missing.fc`.
- Section 4, one level only: `err_import_group_nested.fc` and
  `err_import_group_root.fc`, each refused where it starts.
- Section 5, parity: `scripts/self-host-loader.sh`.
- Formatting keeps a group as written: `crates/syntax/tests/fmt_constructs.rs`
  `imports_and_exports`.

With these and ADR 0113, `grouped_imports` is Preview. Aliases stay out.
