# ADR 0041 — Finishing modules

Status: implemented 2026-12-11; experimental since ADR 0065 (see
Consequences). Builds on design §10 and roadmap phase 3,
which settle the file mapping (`import a.b` is `a/b.fc`), private by default,
`export` to expose, definitions only, and refused cycles.

## Context

The module graph, `export`, `import a.b` and `import a.b.{x, y}` are
implemented, and `fastc run`, `build` and `check` follow imports. Trying
them on 2026-12-11 found:

- A type from a module printed as its internal C name, which encodes the
  module's absolute path: `FCModuleVariantFCModuleType2f746d70…_Circle(r: 1.0)`.
- `shapes.Shape` is not accepted as a type, and `shapes.Circle(r: 1.0)` does
  not parse.
- A variant can't be named in an import, and using one that isn't in scope
  reports "`Circle` takes its arguments by position".
- `fn print(x: int)` silently replaces the builtin, in any file.
- A cycle prints `module load failed: Graph(Cycle([1, 2, 1]))`, and a missing
  module prints a Rust `Io { … }` value.
- No golden test runs through a module, so the roadmap's exit check is unmet.

## Decision

1. **A name in the source is the name users see.** Types and variants keep
   their source names for printing and diagnostics. A separate C identifier
   makes them unique across modules, so two modules may each declare `Box`.
2. **A dot after a module name reaches into it, for every kind of
   definition:** `shapes.area(s)`, `x: shapes.Shape`,
   `shapes.Circle(r: 1.0)`, and a variant without fields as `shapes.Dot`.
3. **An exported type exports its constructors.** `import geo.shapes.{Shape}`
   brings `Shape`'s variants into scope unqualified. Naming a variant in an
   import is an error whose help names its type. Using a constructor that is
   not in scope is an error whose help gives both ways to reach it.
4. **Builtins can't be redefined.** A function named `print` or `panic` is
   an error in every file, so no import can shadow one either.
5. **Import errors point at the import.** A missing module names the file it
   looked for. A cycle lists each import on the loop, file and line. A name
   that exists but isn't exported says so and suggests `export`. Two imports
   binding one name name both.
6. **The exit check:** the golden harness runs every golden test a second
   time with its functions and types moved into an imported module, and
   the output must match.

## Rejected alternatives

- **Constructors imported by name** (`import geo.shapes.{Circle}`). A
  variant belongs to its type; importing the type keeps the type and its
  cases together, and matches on it stay exhaustive in one place.
- **Allowing a local `fn print`.** Helix let modules redefine `pi`
  silently. A program that wants its own printer names it differently.
- **Shorter C names from a dense module index.** Indices change when
  unrelated imports change, which defeats per-module caching. The C name
  keeps its path encoding; only users stop seeing it.

## Consequences

- Error goldens cover cycles, missing modules, private names, imported
  variants, constructors out of scope, and builtin redefinition.
- Packages (`fastc.toml`) and `std` modules stay out of scope until after
  the web service, as the roadmap says.
- `local_modules` in `docs/capabilities-v1.json` moved from experimental
  to supported for `fastc run`, `check` and `build`, and back to
  experimental under ADR 0065: the module contract audit the language
  spec requires hasn't been done. The explicit
  `run-modules`, `check-modules`, `explain-modules` and `build-modules`
  commands and per-module compilation stay experimental.
- Formatting, the VS Code grammar (`import`/`export` were already
  keywords) and snippets (`import`, `export`) cover the syntax; the
  language spec has no module grammar section to update.
