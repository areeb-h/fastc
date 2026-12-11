# M1: module implementation contract

Status: historical proposal. The local module slice is implemented; see
[ADR 0041](../adr/0041-finishing-modules.md) for the rules as built (2026-12-11). Builds on design section 10 and
roadmap phase 3. No new syntax beyond the existing design is accepted here.

## First vertical slice

Support an entry file importing a local module with exported functions and
types. Preserve single-file programs and single-C-file emission. No package
resolution, implicit discovery, network access or module initialization.

Example (proposed):

    # geometry.fc
    export type Point(x: int, y: int)
    export fn sum(p: Point) -> int = p.x + p.y

    # main.fc
    import geometry.{Point, sum}
    fn main() {
        print(sum(Point(x: 2, y: 3)))
    }

## Implementation boundaries

1. Syntax: parse imports and export markers, retaining spans. Audit formatter
   token preservation and keyword compatibility. Do not silently accept imports
   before the loader and checker support them.
2. Loader: explicit entry-root-relative identifier paths; canonicalize and
   reject paths outside the root, including symlink escapes. Read each module
   once, detect cycles, report the import chain. Bound graph size, depth and
   source bytes with documented limits; no recursive unbounded traversal.
3. Resolution: separate per-module scopes and explicit export tables. Reject
   missing/private names, duplicate bindings, builtin shadowing and ambiguous
   imports. Imports are not transitive exports. Resolve names to definitions,
   never rewrite source text.
4. Identity: distinguish module path, declaration kind and local name from
   ephemeral dense checker indices. Keep nominal type identities distinct
   across modules. C names must be injective for distinct definitions; do not
   rely on a truncated hash alone. Entry main is special only in the entry
   module. Imported main is not an entry point.
5. Source locations: associate diagnostics and generated C locations with the
   owning source file. Never interpret another module's byte span in the entry
   source. Preserve existing single-file JSON compatibility.
6. Lowering: keep the current typed HIR and C backend where possible. No new
   runtime dispatch, module initialization or mandatory runtime allocation.
   Defer separate compilation until correctness and build measurements.

## Acceptance cases

- Existing single-file goldens unchanged; equivalent split-module goldens.
- Same private function/type name in two modules, nominal type distinction.
- Imported records, sum types, typed errors, named arguments, receiver calls,
  interpolation and specialized lambdas resolve correctly.
- Missing module/name, private access, duplicate imports, builtin collision,
  direct and indirect cycles, diamond graph, path escape and symlink escape.
- Diagnostics and runtime panics identify the correct source file.
- Deterministic resolution and emission across repeated clean builds.
- No user code execution during check; no implicit external fetch.

## Agent and incremental development

Expose stable module-qualified identities only after resolution works.
Dependency queries derive from resolved references, not textual search.
Separate interface changes from implementation changes; measure clean and
incremental builds before selecting a persistent cache format.

Testing is temporarily deferred at the user's request. Do not mark M1 complete
or promote experiments until the acceptance cases and full gate run.
