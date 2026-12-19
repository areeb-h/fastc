# ADR 0119: Preview batch 5: generics, interfaces and function values

- **Status:** Accepted 2026-12-19; implemented.
- **Date:** 2026-12-19
- **Builds on:** ADR 0065 (the levels, promotion), ADR 0070 (Preview item
  by item, amended 2026-12-18), ADR 0008 (function values), ADR 0054
  (failing function values), ADR 0058 (generics and interfaces), ADR 0083
  DB2 (explicit type arguments), ADR 0113 (the module contract).
- **Numbering:** 0117 and 0118 are reserved for other batches.

## Context

Batch 3 of ADR 0070 promoted 16 items and batch 4 (ADR 0113) 6. At
`947ddd3`, `docs/capabilities-v1.json` marks 62 entries `experimental`:
16 commands, 29 language features and 17 std modules.

A later batch, operators for user types, needs interfaces at Preview:
an operator would be a function an interface names. Interfaces need
`generic_functions` (constraints act only in generic functions, ADR 0070
batch 4), which waited on ADR 0058's compile-time measurement of 200
instantiations. `function_values` had met its exit benchmark on
2026-12-18 and waited only for a promotion batch (ADR 0070, amendment
of that date).

The bar is ADR 0070's, read as strictly as in batches 1, 3 and 4:

1. the ADR's exit checks met, or each unmet one replaced by a revision
   saying why;
2. semantics written down, with evaluation order, failure behaviour and
   resource effects;
3. positive, negative and boundary fixtures named by path in the feature
   matrix, and a formatter test for any syntax;
4. a guide entry, and a recipe or example;
5. no known soundness bug and no pending security issue;
6. the tooling that shows the item handles it (formatter, editor
   grammar, symbols, diagnostics);
7. no document contradicting the item's level;
8. an item's core uses no experimental feature; parts that arise only
   with one follow that feature's level.

## The audit

Each of the 62 entries was read against its ADR's exit checks, the
language spec, the feature matrix, the fixtures, the guide and the other
documents at `947ddd3`, and the candidates were probed with the
compiler: programs at the edges of each rule, in debug builds (ASan,
UBSan, the leak tracker) and release builds.

### Promoted: 7 items

| Item | Exit checks | Spec | Fixtures (matrix row) | Formatter | Guide, example |
|---|---|---|---|---|---|
| `generic_functions` | ADR 0058 by feature: all met; the 200-instantiation measurement met in this batch (Decision 2) | "Generics, interfaces and function values" | `generics.fc`, `generic_module.fc`, `generic_defaults.fc`, `generic_lambda_order.fc`; `err_generics.fc`, `err_generic_recursion.fc`, `err_unit_generics.fc`; `bench/generics` | `generic_declarations_and_interfaces` | "Generic functions"; recipe `generic_interfaces` |
| `generic_types` | met; explicit `Page[int](…)` replaced by a deviation (constructors take no type arguments, ADR 0083 DB2), recorded in ADR 0058; the measurement covers `Box[T]` | same | `generic_types.fc`, `generic_module.fc`; `err_generic_types.fc`, `err_type_args_core.fc` | `generic_types_type_arguments_and_error_sets` (new) | "Generic types" |
| `explicit_type_arguments` | ADR 0058's "explicit arguments": met (`f[int](…)`, `x.f[int](…)`) | same | new `type_args.fc` and `err_type_args_core.fc`, with no std module (`err_type_args.fc` imports std.sqlite) | same, new | "Generic functions" |
| `interfaces` | met: satisfied in the type's and the interface's module, a missing function, a wrong signature, two providers (`err_interface_providers.fc`, ADR 0113) | same | `interfaces.fc`, `interface_module.fc`; `err_interfaces.fc`, `err_interface_providers.fc` | `generic_declarations_and_interfaces` | "Interfaces and shared function names"; recipe `generic_interfaces` |
| `error_set_parameters` | met; the empty set stays a deviation (ADR 0058) | same | `error_sets.fc`; `err_error_sets.fc`, new `err_error_set_args.fc` | `generic_types_type_arguments_and_error_sets` | "Error sets as type parameters" |
| `function_values` | ADR 0008's benchmark met (revision of 2026-12-18); slices 2 and 3 replaced by that revision's deferral, their refusals settled | same, and "Evaluation order" | `fn_values.fc`, new `fn_values_captures.fc` and `fn_values_order.fc`, `fn_values_entries.fc`; `err_fn_values.fc`, `err_fn_self.fc`; `function_dispatch.rs`, `function_entries.rs` | `function_types_with_and_without_fails` | "Function values"; `fastc examples handlers` (embedded in this batch) |
| `failing_function_values` | ADR 0054: all met, recorded there in this batch | same | `failing_fn_values.fc`, `failing_field.fc`; `err_failing_fn_values.fc`, `err_failing_fn_type.fc`; `todo_server.fc` | `function_types_with_and_without_fails` | "Function values" |

Tooling, for all seven: the VS Code grammar highlights `interface`,
brackets after a called name and `fails` in function types
(`editors/vscode/test/generics.test.js`); the self-hosted parser and
declaration checker read type parameters and type arguments
(`tests/self-host/parser/type_args.frag`, `scripts/self-host-decls.sh`);
diagnostics are JSON like any other; `fastc docs` prints a std module's
generic signatures (`fn decode[T: Decode](text: str) -> T fails
JsonError`). `fastc symbols --json` listed a generic function with no
parameters, a result of nothing and line 0, and each of its copies
(`zero__t1`) as a function of its own; fixed in the same batch, it lists
the function as declared with its `type_parameters`, and a generic type
once (`docs/formats.md`). Both commands stay experimental for their own
checklists, and what they print follows them.

Dependencies: each item's core uses only Preview language. The parts
that follow another item's level: the `Data`, `Encode` and `Decode`
constraints (std.json), `Log` (std.log), std.http's `Route[S, E]`,
`mount` and `through`, std.sqlite's `rows[T]` and `transaction`, and
typed lambda parameters (ADR 0116), which make a function value without
an expected type.

### Two defects found by the probes, fixed in this batch

- **A capture of a `mut` parameter.** A lambda reading a `mut` parameter
  (ADR 0073), kept as a function value, now reads the value it captured
  when it was made, as it does for any other variable (`d6ae888`,
  `tests/golden/fn_values_captures.fc`, which reads every kind of
  variable through stored, returned, failing and collected values).
- **Type arguments for a set of errors.** A type parameter standing for
  errors took any type when the argument was written out
  (`Step[int, int]`, `run_all[int, float](…)`), where a `fails` clause
  refuses one; now it takes records, sums and sets only, in types,
  through other generic types and in calls (`5f1d077`,
  `tests/golden/err_error_set_args.fc`; the self-hosted declarations
  port changed with it). It breaks experimental `std.http` route tables
  written `[Route[S, str]]` for handlers that can't fail; three
  fixtures did and now name an error record.

With both fixed, no soundness issue is known in the seven items.

### Deferred: 55 entries

Each keeps its level, with the missing piece below and in
`docs/stability.md`.

| Entries | Missing |
|---|---|
| `module_constants`, `import_aliases`, `typed_lambda_parameters` | ADR 0116's own exit checks: one release of use without a syntax change (first released in v0.2.10, the day of this audit), constants in the self-hosted checker slices, and a recipe or benchmark across three modules. Its exit list is one for the three; dividing it, as ADR 0070 did for ADR 0058, is for its batch |
| `wrapping_arithmetic` | ADR 0115: used by a benchmark or recipe and measured against the masked arithmetic it replaces |
| `routes`, `views`, `guards`, `field_rules`, `static_api_model` | ADR 0070 section 5: they promote with std.http and std.json; ADR 0057's sized path parameters, fuzzing through a table and its `bench/http` comparison; ADR 0060's OpenAPI validated against the 3.1 schema |
| `checked_logging` | ADR 0063's access-log cost, within 5%, on a controlled machine; JSON records |
| `sql_blocks`, `sql_schemas`, `sql_predicates`, `sql_transactions`, `sql_table_records`, `sql_postgres`, `uuids` | their engines' modules (std.sql, std.sqlite, std.postgres, std.uuid) are experimental; ADR 0083 and ADR 0084 record acceptance criteria per slice, not exit checks recorded as met with fixture paths; ADR 0100 has no exit checks |
| `owned_blocks`, `record_layouts`, `byte_order` | ADR 0069's read benchmark (4.0× against 2×); `std.memory` holds both (ADR 0070 section 5) |
| `std_builtin_declarations` | std-only: promotes with the first std module that uses it |
| `packages` and the commands `new`, `add`, `sync`, `verify` | ADR 0053, still proposed, would change `fastc.lock` |
| `check-modules`, `run-modules`, `explain-modules`, `build-modules`, `explain-c`, `export-classifier`, `lsp` | no promotion planned (ADR 0113 section 14, ADR 0070 section 4) |
| `symbols` | its own checklist: its two error codes tested, and reading module programs decided (ADR 0113 section 15) |
| `docs` | signatures for every receiver; `--openapi` and `--logs` follow their features |
| `explain` | one entry for `resources`, `layout` and `sql`: layouts wait on ADR 0069, `sql` on the databases |
| `db` | ADR 0083 DB3's checklist; `schema_policy = "compatible"` and PostgreSQL migrations not yet |
| `ui` and std.action, std.html | the view grammar and the client build (ADR 0076) are experimental; std.html's region-backed rendering is unmeasured |
| std.http, std.json, std.auth, std.crypto, std.secret, std.log | ADR 0070 section 5: std.crypto's independent review, ADR 0063's measurement, std.http's and std.json's slices above |
| std.process | imports std.json and std.secret, both experimental |
| std.time | ADR 0106 has no exit checks; its `sleep` rests on ADR 0107's resumable frames |
| std.math | ADR 0115: an independent numerical oracle and the wrapping benchmark above; its second-target check may be met by the goldens CI runs on AArch64 since 2026-12-18, which is to be checked and recorded with the rest |
| std.io | no ADR, and error names with a doubled prefix |
| std.memory | with `owned_blocks` and `record_layouts` |
| std.sql, std.sqlite, std.postgres, std.uuid | ADR 0045 and ADR 0100 have no exit checks; ADR 0084 PG1 has acceptance criteria not recorded as met; std.postgres has no transactions, pools or `table` records yet |

## Decision

### 1. Seven items are Preview

`generic_functions`, `generic_types`, `explicit_type_arguments`,
`interfaces`, `error_set_parameters`, `function_values` and
`failing_function_values` change to `supported` in
`docs/capabilities-v1.json`, Preview in `docs/stability.md`, with their
feature-matrix rows naming positive, negative and boundary fixtures. A
change to any of them now needs an ADR revision and migration notes
(ADR 0065). `fastc --help` lists commands only, so it doesn't change.

### 2. ADR 0058's compile-time measurement, with a bound fixed first

ADR 0058 asked for the compile time of a program with 200 instantiations
"measured against the same program written out by hand", without a
bound. A measurement with no bound decides nothing, and a bound chosen
after seeing the numbers would be fitted to them. So the bound was
fixed before measuring: **the generic program takes at most 1.5× the
time of the program written by hand**, for `fastc check`, for
`fastc explain-c` (the front end, the copies, lowering and the C
emitter) and for `fastc build` with an empty cache under GCC and under
Clang, met when the 95th percentile of the per-round ratios is at most
1.5 (as ADR 0008's check reads its 1.2×).

`bench/generics/gen.py` writes both programs: 200 record types, each
used with the generic type `Box[T]` and the generic functions `boxed`,
`count_of` (constraint `Eq`) and `total` (a user interface, `Sized`, so
200 types share one function name, section 4a): 800 copies. The second
program writes every copy out by hand. `bench/generics/run.py` checks
that both print the same total, then times the rounds. Results are in
ADR 0058's revision of 2026-12-19 and
`docs/performance/2026-12-19-generic-instantiations.md`.

### 3. The language spec states the items

A section "Generics, interfaces and function values" gives type
parameters and their constraints, inference and written type arguments,
checking once and compiling a copy per set of type arguments (with the
budget of 1000), nothing as a type argument, interfaces and how a type
satisfies one, sets of errors, function values, what a lambda captures
and when, how a value is called and fails, what is refused, and what a
value holds and releases. "Evaluation order" gains calls through
function values: the arguments left to right, then the function; a
value computed among the arguments once, in its place; a lambda's body
only when called (`tests/golden/fn_values_order.fc`).

### 4. Revisions made here

- ADR 0058: the measurement and its result; `generic_types`' deviation
  (constructors take no type arguments); the type arguments of a set of
  errors; every exit check by feature recorded as met, or as a
  deviation.
- ADR 0054: its exit checks recorded as met, with paths; its stale
  "neither can graduate" sentence marked superseded.
- ADR 0008: its status names the promotion.
- ADR 0070: an amendment for batch 5, pointing here.

## Exit checks

- The seven items are `supported` in `docs/capabilities-v1.json` and
  Preview in `docs/stability.md`; `scripts/check-status.py` agrees with
  `fastc --help`.
- Each has a feature-matrix row with positive, negative and boundary
  fixtures by path, and a formatter test for its syntax.
- New goldens pass in debug and release builds: `type_args.fc`,
  `err_type_args_core.fc`, `err_error_set_args.fc`,
  `fn_values_captures.fc`, `fn_values_order.fc`.
- `bench/generics` meets the bound of Decision 2 under GCC and Clang.
- The guide's sections for the seven say Preview, and
  `fastc examples handlers` is embedded and run by
  `crates/cli/tests/embedded_examples.rs`.
- A repository-wide search finds no document claiming another level for
  them (CHANGELOG sections of past releases and dated history excepted).
- The clean-checkout gate (ADR 0065 section 1) is recorded in
  `docs/roadmap.md` once run on a fresh checkout of this batch's last
  commit, as for batches 3 and 4.

## Consequences

- Interfaces are Preview, so the batch on operators for user types can
  build on them.
- Generic code and function values in programs and libraries keep their
  meaning across commits; their std uses (std.http's routes, std.json's
  `Data`, std.sqlite's `rows[T]`) still follow those modules.
- The two fixes refuse programs that compiled before only where a set of
  errors was given a type that isn't an error; programs whose lambdas
  captured a `mut` parameter now read the value captured.

## Rejected alternatives

- **Promoting typed lambda parameters with function values:** they make
  a function value without an expected type, so they would have been
  natural here, but ADR 0116's own exit checks (a release of use, the
  self-hosted checker, a recipe across modules) are unmet.
- **Promoting interfaces alone:** constraints act only in generic
  functions, so interfaces at Preview over experimental generic
  functions would break the dependency rule.
- **Recording the measurement without a bound,** as ADR 0058 wrote it:
  it would show a number, not decide anything.
- **Promoting `symbols` and `docs` with the generics** because they print
  generic signatures: each has its own checklist, unmet.
