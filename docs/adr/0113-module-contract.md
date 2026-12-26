# ADR 0113: The module contract

- **Status:** Accepted 2026-12-18. It records the module behaviour
  implemented since ADR 0041 and ADR 0111 and changes none of it. It is
  the module contract audit that the language spec, ADR 0065 and
  ADR 0070 section 5 asked for. With it, `local_modules`,
  `grouped_imports`, `sealed_and_opaque`, `literal_types` and
  `methods_from_type_module` are Preview (ADR 0070, batch 4).
- **Date:** 2026-12-18
- **Builds on:** `docs/design.md` section 10 (file mapping, private by
  default, definitions only), ADR 0041 (finishing modules), ADR 0043
  (std modules), ADR 0051 (packages), ADR 0055 section 4 (methods from
  a type's module), ADR 0058 section 4a (shared names), ADR 0062
  sections 1 and 3 (sealed, opaque, literal), ADR 0065 (levels),
  ADR 0070 (promotion), ADR 0091 (the loader's Fastc port), ADR 0111
  (grouped imports).

## Context

The language spec said that modules need "a dedicated contract audit
before certification", and named no scope for it. ADR 0070 section 5
gave the only scope: "It needs its own ADR: a module section in the
spec, negative fixtures named, and JSON output for `check-modules` or
ADR 0065's claim removed." Five language features waited on it, along
with parts of two Preview ones and the four explicit module commands.

The audit read the loader (`crates/syntax/src/module_loader.rs`,
`module_graph.rs`, `module_path.rs`), the checker's module pass
(`crates/check/src/module_check.rs`), the CLI
(`crates/cli/src/module_cli.rs`), the existing goldens and
`docs/design.md`. It found:

- **No written semantics** for what a module may hold, name
  resolution, another module's `main`, `extern` privacy, a module's
  function used as a value, defaults across modules, evaluation order,
  the loader's limits or its failures. Each is decided below, as the
  compiler already behaves.
- **No fixture without an experimental std module** for grouped
  imports (`imports_grouped.fc` imports std.json and std.process),
  sealed and opaque types (`sealed.fc`, `err_sealed.fc` and
  `modlib/money.fc` import std.json, std.http), or literal types
  (`literal.fc`, `err_literal.fc` use std.sqlite and std.sql). Under
  ADR 0070's rule that no Preview item depends on an experimental one,
  none of them could be promoted.
- **No golden** for a qualified call with named arguments, a module's
  function as a value, another module's `main`, `extern` privacy, a
  module name hidden by a local, nested or root import groups, two
  modules bound to one name, or ADR 0058's two providers. No formatter
  test for `import` and `export`. No CLI test at the loader's limits.
- **ADR 0065's JSON claim was already removed** by ADR 0070 (As
  implemented, item 9): `check --json-v1` covers module programs
  (`crates/cli/tests/module_run.rs`,
  `json_diagnostics_identify_imported_source`).
- **`check-modules` and `explain-modules` had no tests**, and none of
  the four commands had an argument test.

## Decision

The rules below are written into the language spec's "Modules"
section, which is their normative text. This section records them with
their reasons.

### 1. What a module is

- A module is one `.fc` file. `import a.b.c` names `a/b/c.fc`, from the
  folder module paths start from: the project's (the nearest folder at
  or above the entry with `fastc.toml`), else the entry file's. Inside a
  package, they start from the package's folder (ADR 0051). The entry
  file is a module too.
- On Unix a `fastc.toml` found that way decides which files a build
  reads, so it is used only if another user couldn't have put it there
  (`packages::project_root_checked`, like git's `safe.directory`): it,
  the `fastc.lock` beside it and their folder belong to the user running
  fastc (the effective user ID) or to root, neither file is writable by
  everyone, and the folder isn't writable by everyone without the sticky
  bit (`/tmp` is fine, a manifest a stranger left there is not).
  Otherwise `check`, `run`, `build`, `test` and the other commands
  reading the project stop with an error naming the reason. Every reader
  of a project's manifest or lock (packages, databases, `[log]`, `sync`,
  `verify`, the editor tools, `fastc test DIR`) asks the same rule
  (`packages::project_trusted`) where it reads it, however it found the
  folder, so a refused manifest is never read by a fallback. As with git, who owns the
  file being built doesn't count: your project may build a file another
  user wrote, and their project can't take over a file of yours. A
  manifest in the current folder that neither its group nor everyone can
  write to is used whoever owns it: running fastc there says that project
  is the one meant. The files' own modes still count there: a manifest or
  lock its group or everyone can write is refused (amended 2026-12-25). std has no `geteuid`, and the compiler has no dependencies
  or `unsafe` code, so the effective user ID is read as the owner the
  kernel gives a new socket pair (`packages::effective_uid`); if it
  can't be read, only root's manifests are used (amended 2026-12-24:
  the first version compared with the entry file's owner).
  `crates/cli/tests/packages.rs` (`a_manifest_others_can_change_is_not_used`,
  `a_manifest_is_trusted_by_the_user_running_fastc`, which runs fastc as
  `nobody` when the tests run as root) checks it.
- A module path is identifier segments joined by dots, at most 4096
  bytes and 64 segments (`ModulePath`). It can't name `..` or an
  absolute path.
- `std.NAME` is a std module shipped inside the compiler (ADR 0043). A
  project's own `std/NAME.fc` can't be imported.
- A module holds declarations only: functions, types, interfaces,
  `extern` blocks, tests, views, and `database` and `predicate` lines.
  Top-level statements and bindings are refused. (ADR 0116 adds
  constants, computed when compiling, experimentally.)

### 2. What a module exports

- Everything is private unless written `export`: `export fn`,
  `export type`, `export interface`.
- An exported type exports its constructors. Its variants come with it
  and can't be imported alone (ADR 0041, decision 3).
- A module's `extern` declarations are its own. They can't be exported
  (`export extern` is refused), reached as `m.f` or imported by name.
  The module exports a Fastc function that calls the C one.
- Functions sharing a name are exported together or not at all
  (ADR 0058 section 4a). An import or a qualified name reaches all of
  them, and each call picks one by its first argument's type.
- `export predicate` is refused (ADR 0083 DB4): a predicate belongs to
  its module's database.

### 3. Import forms

- `import a.b` binds the module's last segment, `b`, in the importing
  module. `b.x` then reaches any export `x`: a function, type,
  constructor, variant without fields, or interface (ADR 0041,
  decision 2).
- `import a.b.{x, y}` binds the exported names `x` and `y`, and not the
  module. Importing a type by name brings its variants.
- `import P.{a, b}`, when `P` is a namespace (`std`, or a folder with no
  `P.fc` that names no dependency), is the imports `import P.a` and
  `import P.b`, in order (ADR 0111). A group is one level deep: a group
  inside a group, and `import { … }`, are refused where they start.
- Aliases don't exist. (ADR 0116 adds `import a.b as c` and
  `import a.b.{x as y}`, experimentally.)

### 4. Qualified calls, named arguments and defaults

- `m.f(…)` takes arguments by position, by name in any order, or both,
  positional ones first, exactly as a call of a function declared in
  the same file (ADR 0055 section 3). The checks are the same too: an
  unknown name, a name given twice, a missing required parameter and
  too many arguments are refused, naming `m.f`.
- A default is evaluated at each call that leaves it out, in the
  declaring module, where it may call that module's private functions
  (ADR 0055: a default is a hidden function of its module). The written
  arguments are evaluated left to right first, then the defaults.

### 5. Name resolution and conflicts

- **One scope per module** holds its definitions, the names it imports
  and the modules it imports whole. A name defined there can't also be
  imported, and two imports can't bind one name: each is a compile
  error at the import, saying which modules bind it. That includes two
  modules imported whole whose last segments are equal
  (`modlib.boxes` and `modlib.inner.boxes`) and a function named like a
  module imported whole.
- **Builtins can't be redefined** (`print`, `eprint`, `panic`), in any
  file, so no import can hide one (ADR 0041, decision 4).
- **A local or parameter hides** a name of the module's scope in its
  own scope, as it would hide a function of the same file. A parameter
  named `boxes` is the value inside its function, and `boxes.label(…)`
  there is a method call on it. The module is reached as before
  outside that scope. A module name is reached only through a dot, so
  refusing such locals would break programs for no gain in safety:
  every misuse is a type error.
- **Methods** follow the order of ADR 0055 section 4: a builtin method,
  a function-valued field, an exported function of the module declaring
  the receiver's type (or a type inside it, such as `[Route]`,
  `Route?` or `(Route, int)`), imported or not, then a function visible
  here. Steps 3 and 4 finding different functions is an error naming
  both. A private function of the type's module is no method outside
  it. ADR 0055's other clash, "two modules both offering `f` for one
  type" such as `(A, B)`, can't arise while cycles are refused: the
  module declaring `A` would have to import the one declaring `B`, and
  that one would have to import it back.

### 6. Another module's `main`

Only the entry module's `main` starts a program. Another module's
`main` is an ordinary function: importing the module doesn't run it, an
exported one runs only when called as `m.main()`, and importing it by
name into a module with its own `main` is the conflict of section 5.
It is kept, not refused, because a module can then be a program and a
library at once (run alone, or imported by a test or a larger
program), and refusing it would break nothing while gaining nothing.

### 7. A module's function as a value

*Revised by ADR 0133 (2026-12-26): `m.f` is a value wherever a local
function's name is.*

`m.f` written without a call is refused, with a help suggesting
`x => m.f(x)` (ADR 0008 slice 1, ADR 0054 section 4). A function
imported by name belongs to the importing module's scope and is a value
as a function declared there is. Function values themselves are
experimental (`function_values`), so that part follows their level.
(Preview since 2026-12-19, ADR 0119.)

### 8. Sealed, opaque and literal types across modules

"Its own module" in ADR 0062 means the file declaring the type. Outside
it, every row of ADR 0062 section 1's table applies through a module
imported whole (`seal.Amount(…)`) or by name alike, and a `sealed
literal` type is made from a string literal without holes in any module
(section 3). The rows about JSON (decoding, encoding, `json(check:)`)
act through std.json and follow its level, as std.sql's `Sql` and
`trusted` follow std.sql's.

### 9. The loader's limits

`fastc run`, `check`, `build`, `test` and the module commands load a
graph within these limits (`crates/cli/src/module_cli.rs`, `LIMITS`):

| Limit | Value | What counts |
|---|---|---|
| modules | 256 | every module loaded, the entry and std modules included |
| imports | 4096 | every import line of every module, after groups are expanded |
| depth | 64 | the longest import chain, the entry counted: 63 imports deep loads |
| source | 8 MiB | the bytes of every module, the entry and std modules included |
| module path | 4096 bytes, 64 segments | each path, as written or expanded |

Exceeding one is a compile error, never a crash: "too many modules or
too much source to load", with the help "split the program into fewer,
larger modules". A module or source limit is reported at the import
that crossed it. The import and depth limits are found once the whole
graph is read, and the error has no location (a deviation, below).
The experimental language server has limits of its own: its workspace
allows 32 MiB of source, and its diagnostics for one document load at
most 8 modules (`protocol_lifecycle.rs`, `lsp_diagnostics.rs`).

### 10. Paths, links and files

- Each module path is resolved to its canonical path. A symbolic link
  that stays inside the project folder is followed. One that leads
  outside is refused at the import: "`m` leads outside the project
  folder". This is containment for a stable project, not a sandbox
  against a folder changed while it is read (the loader's own comment).
- A missing module names the file looked for. A module that isn't a
  file, or isn't UTF-8, is refused at the import.
- A syntax error in a module is reported in that module's file.

### 11. Cycles

Imports that lead back to a module already being loaded are refused,
listing each import on the loop with its file and line, located at the
first (ADR 0041, decision 5). Cycles are never broken or allowed.

### 12. Evaluation, initialization and failure

- There is no module initialization. A module has no top-level
  statements and no global values (ADR 0116's constants are computed
  when compiling and used as literals), so importing runs nothing, and
  import order can't change what a program does. The program starts at
  the entry's `main`. A default argument is evaluated at each call that
  needs it (section 4), never at import.
- Every module rule is checked when compiling. A program that compiles
  has no module failure left for run time. A panic in an imported
  module's function names that module's file and line
  (`module_run.rs`, `runtime_failure_names_dependency_source`).
- Modules have no resource effect at run time: no per-module state, no
  loading, no lookup. A program is one C translation unit (the research
  `build-modules --partitioned` splits it, ADR 0104), whose names
  are made unique by each module's path (ADR 0041, decision 1), so two
  modules may each declare `Box`. A project module's path in C names is
  its path from the project's folder (the entry file's folder for a file
  with no project), after `./`; std and package modules keep their own
  `<std>/…` and `<pkg>/…` paths, which no project path can equal. The
  names don't depend on where the project is (ADR 0105 stage S2).

### 13. Determinism

A graph is loaded breadth first, each module's imports in the order
written. Each module is loaded once, however many import it, and the
dependency order is fixed by the graph alone. The same files at the same
paths give the same diagnostics and the same C. The build cache's key
is the paths, sources and edges of the graph (`graph_identity`), so a
change to any module's source or imports builds the program again. C names hold
the absolute path, so moving a project changes its C but not its
behaviour (ADR 0041's rejected alternative explains why).

### 14. The module commands

`check-modules`, `run-modules`, `explain-modules` and `build-modules`
**stay experimental, with no promotion planned.** The Preview path for
module programs is `check`, `run`, `build` and `test`, which load a
module graph whenever the entry imports or exports.

- What they add is an explicit root, `fastc check-modules ROOT ENTRY`,
  in place of the nearest `fastc.toml` or the entry's folder. A
  `fastc.toml` at that root gives `check`, `run` and `build` the same
  graph: `crates/cli/tests/module_contract.rs` checks that
  `explain-modules` and `explain-c` then write the same C.
- They don't read packages (`load`, not `load_project`), so they can't
  replace the Preview commands for a project with dependencies.
- `explain-modules` prints generated C, which no level covers, as
  `explain-c` doesn't (ADR 0070 section 4).
- `build-modules --partitioned` is research (ADR 0104), and
  `bench/partition-cache.py` drives `check-modules` and `build-modules`.
  That is reason enough not to retire them: retiring would cost the
  benchmark and the partitioned-build tests for no user's gain.
- Their text diagnostics are the Preview commands'. There is no JSON
  form: `check --json-v1` is the machine-readable check (ADR 0065's
  claim was removed by ADR 0070).
- Their contract while experimental: exit 0 on success, 1 for a graph
  that fails to load or check (diagnostics on stderr, nothing on
  stdout), 2 for wrong arguments with a usage line; `run-modules` exits
  with the program's status.

### 15. `fastc symbols`

ADR 0070 section 4 tied `symbols`' promotion to "module support
(decided with the module contract)". This contract doesn't require
`symbols` to read module programs: it refuses them with
`FC_SYMBOLS_MODULES_UNSUPPORTED`, which is a scope, not a module rule.
`symbols` stays experimental for its own reasons (its two error codes
untested, standalone files only); reading module programs is its own
decision.

Update 2026-12-19 (docs/next-batches.md 6.9): `symbols` now reads a
module file (its own declarations, checked with its imports) and a whole
project (a folder or its `fastc.toml`, every module); only `--calls` and
`--related-types` still answer `FC_SYMBOLS_MODULES_UNSUPPORTED`. It stays
experimental.

## Exit checks

Each is met, with its fixtures. Goldens are in `tests/golden/` and run
in debug and release unless they are error goldens; library modules are
in `tests/golden/modlib/`. None of the new fixtures imports a std
module.

- **`local_modules`:**
  - met: ADR 0041's round trip, every running golden rebuilt with its
    definitions moved to an imported module
    (`crates/cli/tests/golden_modules.rs`);
  - met: qualified types, constructors, variants without fields, and two
    modules each declaring `Box` (`modules_qualified.fc`);
  - met: a qualified call with named arguments in any order, defaults
    from the other module evaluated after the written arguments, and a
    default calling a private function (`modules_named_args.fc`); an
    unknown, repeated or missing named argument, too many arguments and
    a private function, each refused (`err_modules_named_args.fc`);
  - met: another module's `main` not run on import, an exported one run
    when called (`modules_main.fc`); imported by name beside the
    entry's, refused (`err_module_main.fc`);
  - met: `extern` declarations private: the module's Fastc function
    runs (`modules_extern.fc`); `m.strlen` and
    `import m.{strlen}` refused (`err_module_extern.fc`,
    `err_module_extern_import.fc`); `export extern` refused (the parser
    unit test in `crates/syntax/src/parser/extern_decl.rs`);
  - met: `m.f` as a value refused, a lambda accepted
    (`err_module_value.fc`);
  - met: name conflicts: two imports of one name
    (`err_import_conflict.fc`), two modules with one last segment
    (`err_import_module_twice.fc`), an imported name or a module also
    defined (`err_import_local.fc`, `err_import_local_module.fc`), a
    builtin hidden (`err_import_builtin.fc`, `err_modules.fc`); a
    parameter and a local hiding a module in their scope
    (`modules_shadowing.fc`);
  - met: private names, misspelt types, constructors out of scope,
    unknown modules, imported variants, missing modules, cycles and std
    names, each located (`err_modules.fc`, `err_import_private.fc`,
    `err_import_variant.fc`, `err_import_missing.fc`,
    `err_import_cycle.fc`, `err_import_std.fc`);
  - met: limits at their boundaries: 63 imports deep loads and 64 is
    refused, 256 modules load and the 257th is refused at its import,
    8 MiB of source in all loads and one byte more is refused at its
    import (`crates/cli/tests/module_contract.rs`,
    `graph_limits_hold_at_their_boundaries`,
    `source_limit_counts_every_module`; and the loader's unit test
    `source_and_node_limits_fail_closed`, `module_graph.rs`'s budget
    tests, `module_path.rs`'s `reject_invalid_and_unbounded_paths`);
  - met: a link leading outside refused and one inside followed
    (`a_module_reached_through_a_link_stays_in_the_project`, and the
    unit test `rejects_symlink_escape`); a module that isn't UTF-8
    refused at its import
    (`a_module_that_is_not_utf8_is_refused_at_its_import`);
  - met: the same graph gives the same C and the same diagnostics, and
    a module imported twice is loaded once
    (`the_same_graph_gives_the_same_output`, the unit test
    `diamond_loads_shared_source_once`, and the snapshot tests
    `encoded_snapshot_is_stable_and_sensitive_to_changes` and
    `source_identity_survives_relocation_and_reordering`);
  - met: a panic names the imported module's file, and JSON
    diagnostics name it (`module_run.rs`);
  - met: a formatter test for `import`, grouped imports and `export`
    (`crates/syntax/tests/fmt_constructs.rs`, `imports_and_exports`);
  - met: the Rust and Fastc loaders agree over every repository source
    and the loader's fixture trees (`scripts/self-host-loader.sh`), as
    do the module graph and symbol table ports
    (`scripts/self-host-modules.sh`, `scripts/self-host-symbols.sh`).
  - deviation: the import and depth limits are reported without a
    location, since they are found after the whole graph is read.
    Locating them needs the same change in the Fastc loader and adds
    nothing to what the message says; it is left for a revision.
- **`grouped_imports`** (ADR 0111 had no exit checks; these are its):
  - met: a group of local modules, on one line and over several with a
    trailing comma, and an export list after a module keeping its
    meaning (`imports_grouped_local.fc`; `imports_grouped.fc` adds
    std's namespace);
  - met: a missing module in a group reported at its name
    (`err_import_group_missing.fc`); a nested group and a root group
    refused (`err_import_group_nested.fc`, `err_import_group_root.fc`);
  - met: the loader's unit tests `groups_under_a_namespace_list_modules`
    and `groups_after_a_module_keep_their_meaning`, and parity with the
    Fastc loader (`scripts/self-host-loader.sh`);
  - met: the formatter keeps groups as written (`imports_and_exports`).
- **`methods_from_type_module`** (ADR 0055 section 4):
  - met: methods from an unimported type module, through `[Route]`,
    `Route?` and `(Route, int)`, with a named argument
    (`methods_from_module.fc`);
  - met: steps 3 and 4 finding different functions refused
    (`err_ceremony_bounds.fc`); a private function of the type's module
    is no method (`err_methods_from_module.fc`).
- **`sealed_and_opaque`** (ADR 0062 slice 1's checks, without std):
  - met: the allowed side outside the module: reading, matching,
    comparing, printing, holding in a record, an opaque value printed as
    `T(…)` and passed back (`sealed_module.fc`);
  - met: each refusal at its line: named, positional, qualified and
    spread construction, `with`, a changed field, reading, matching and
    spreading an opaque type, building a sealed opaque one
    (`err_sealed_module.fc`);
  - met: its boundaries: a record of the importer holding sealed and
    opaque values spread and rebuilt, a `mut` sealed value replaced
    whole, opaque values compared, a zero amount
    (`sealed_module_bounds.fc`);
  - follows std.json: decoding, encoding and `json(check:)`
    (`sealed.fc`, `err_sealed.fc`).
- **`literal_types`** (ADR 0062 slice 3's checks, without std):
  - met: a literal as an argument, a declared local, an array element,
    a result and both branches of an `if`, its other fields defaulted,
    and through the qualified type (`literal_module.fc`);
  - met: its boundaries: the empty literal, doubled braces and a raw
    string (`literal_module.fc`);
  - met: refused: a declaration not sealed or without its `str` field
    first, a literal with holes, a `str` value, the constructor and
    `with` (`err_literal_module.fc`);
  - follows std.sql and function values: `Sql`, `trusted` and a `str`
    through a function value of a literal parameter type (`literal.fc`,
    `err_literal.fc`).
- **`shared_function_names`, the export rule:** met: exported together
  and reached by one imported or qualified name (`shared_names_module.fc`);
  an export of only some refused (`err_overload_export.fc`).
- **`defaults_and_named_arguments` through a module:** met by
  `modules_named_args.fc` and `err_modules_named_args.fc` above.
- **The module commands:** met as experimental commands: wrong
  arguments exit 2 with a usage line, `check-modules` succeeds silently
  and fails with the module's location, `explain-modules` prints the
  C `explain-c` prints and nothing when the graph fails
  (`module_contract.rs`, `module_commands_refuse_wrong_arguments`,
  `check_and_explain_modules_read_a_graph_from_its_root`);
  `run-modules` and `build-modules` run and build
  (`module_run.rs`, `crates/cli/tests/sc1_syntax.rs`).
- **ADR 0058's two providers** (for `interfaces`, which stays
  experimental for its measurement): met: a type with `area` in its own
  module and in the interface's refused where it must satisfy it
  (`err_interface_providers.fc`, with `modlib/wheel.fc` and
  `modlib/surface.fc`).

## Consequences

- Module programs have a contract. A change to any rule above needs a
  revision of this ADR, with migration notes.
- The language spec's Compatibility sentence no longer lists modules
  among the audits still owed.
- Self-host parity is unaffected: no compiler output changed.

## Rejected alternatives

- **Retiring the four module commands.** Automatic module mode covers
  every user's need, but the commands feed a benchmark and the
  partitioned-build research, cost nothing to keep and are labelled
  experimental. Removing them is an ADR away if that changes.
- **Promoting the module commands.** They duplicate Preview commands
  and print generated C; a second Preview surface for the same
  behaviour would double what a change has to keep compatible.
- **Refusing a local named like an imported module.** A module is used
  only through a dot, and inside the local's scope that dot is checked
  against the local's type, so a mistake is a compile error already. A
  refusal would make adding an import break code far from it.
- **Refusing another module's `main`.** It would stop a file from being
  both a runnable program and a library, a pattern tests use.
- **Locating the limit errors before promotion.** The message is the
  same with or without a location, the Fastc loader would have to
  change with it, and no limit can be crossed by accident at 64 levels
  or 4096 imports.
