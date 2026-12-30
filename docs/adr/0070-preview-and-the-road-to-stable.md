# ADR 0070: Preview, item by item, and the road to Stable

- **Status:** Accepted 2026-12-15, amended as below (batches 3 and 4,
  2026-12-18; batch 5, 2026-12-19, ADR 0119; at the end). Implementation
  in progress.
- **Date:** 2026-12-14
- **Builds on:** ADR 0065 (the three levels, promotion), ADR 0043
  section 6 (std modules experimental until the first release), and
  the ADR of each item named below.

## Context

59 items are below Preview: 32 language features, 18 commands and 9 std
modules (`docs/capabilities-v1.json`). The request is to move them to
Stable. ADR 0065 decides what that takes:

- **Stable** needs a release (a tagged version with its `CHANGELOG.md`
  section). It also needs qualification on Linux x86_64 with GCC and
  Clang, plus one more target for anything with C in std or the
  runtime, and recorded, matched measurements for every performance
  claim. There has been no release, and there is no second target.
  **Nothing can be Stable today,** and until the first release
  Preview is the highest level (ADR 0065 section 4).
- **Preview** needs:
  - the ADR's exit checks met, or each unmet one replaced by a revision
    saying why;
  - semantics written down, with evaluation order, failure behaviour
    and resource effects;
  - positive, negative and boundary fixtures named by path in the
    feature matrix, and a formatter test for any syntax;
  - a full gate from a clean checkout, recorded;
  - no document contradicting the item's level.

Each of the 59 items was audited against Preview on 2026-12-14, at
`6bf8bbb`. The audit read each ADR's exit checks, the spec, the feature
matrix, the fixtures and the docs, and ran the compiler on probes.
**None meets Preview as it stands.** About half fail only on checks
that every item fails; the rest each need a measurement, an
implementation or a decision. The gaps shared by many items:

1. **The feature matrix names fixtures by stem** (`err_region`,
   `blocks`, "runtime test_regions"), not by path. It has no positive,
   negative or boundary split, and it has no row for `borrow_parameters`
   or for most commands.
2. **Formatter tests exist for four constructs** (positional calls,
   type arguments with `|`, `json(…)` clauses, `sealed opaque`). The
   gate's `fmt --check` over the goldens only shows that formatted files
   stay formatted.
3. **The language spec states no general evaluation order.** It is 21
   lines. Line 12 says positional construction was "observed working",
   and line 18 contradicts ADR 0008 on storing function values.
4. **Some ADRs have no exit checks at all.**
   - ADR 0062 (sealed, opaque, `without`, `literal`, `builtin`, the API
     model) has none.
   - ADR 0063 has none for `without(Log, Show)`.
   - ADR 0058 has one list for five features, so a gap in explicit type
     arguments blocks `shared_function_names` too.
   - Eight commands have no ADR: `symbols`, `docs`, `explain-c`,
     `export-classifier`, `check-buffer`, `lsp`, `capabilities` and
     `version`.
5. **ADR 0043 section 6** labels every std module experimental "until
   the first release", whatever its evidence.
6. **Three JSON formats are written down only in code:**
   `fastc.symbols.v1`, `fastc.docs.v1` and `fastc.layout.v1`. ADR 0065's
   compatibility promise has nothing to bind to.
7. **Stale or wrong documents:**
   - `docs/roadmap.md` (the S0–S9 row: "the rest not: … borrowing,
     layouts, … regions, … linear owned blocks").
   - ADR 0065 lines 110 and 202: `check-modules` has no JSON output.
   - `docs/stability.md` line 47: "O4 and later", though O1–O6 are
     done.
   - `docs/engineering-roadmap.md` line 21.
   - `docs/agent-quickstart.md` lines 110 and 116 (repeated in
     `fastc agent`): type parameters "must appear in a parameter", and
     "not yet: interfaces you declare".
   - `docs/language/http-application.md` lines 3–9 and 41.
   - ADR 0052 lines 175–178: "no fastc program can cause" a leak, but
     `extern_blocks.rs` makes one.
   - README's `fastc test` section: claims a test fails on a leak or an
     ASan report, with no test behind it.
   - ADR 0055 lines 159–161.
   - ADR 0058 lines 264–265: `Data` listed as "not yet".
   - ADR 0062 line 226.
   - `docs/design.md` line 473.
   - `docs/agent-native-semantic-engine.md` line 93.
   - `examples/applications/todo_server.fc` line 6.

## Amendments at acceptance (2026-12-15)

Between the proposal and its acceptance, 239 commits landed on `main`.

- **Releases now exist.** `v0.2.0` to `v0.2.4` are tagged, each with
  its `CHANGELOG.md` section. The amendment of 2026-12-14 at the end of
  this ADR covers this: `v0.2.0` is the first release, and Stable still
  needs both targets, item by item. Section 6 is read with that
  amendment.
- **The items added since the audit stay outside batch 1.** These are
  the features from ADRs 0073 to 0089 (`mut_parameters`,
  `match_block_values`, `sql_blocks` and the rest) and the modules
  `std.fs`, `std.io`, `std.process` and `std.html`. Each follows its
  own ADR's path to graduation.
- **Each batch-1 item is checked again against `main` before it is
  promoted.** The audit was made at `6bf8bbb`, and later ADRs, for
  example 0082's syntax, may have changed an item since.

- **Batch 1 as promoted: 15 items, not 23.** Section 3's dependency
  rule ("a Preview item never relies on an experimental one") is read
  strictly. An item's core has to work without any experimental
  feature. Parts that arise only with one, such as named arguments
  through a module, or `without(Encode)` acting on std.json's
  `encode`, follow that feature's level. Checked again against `main`:
  - **Promoted:**
    - 10 features: `positional_records`, `borrow_parameters`,
      `regions`, `array_slices`, `string_views`, `tests_and_assert`,
      `defaults_and_named_arguments`, `record_with`,
      `shared_function_names`, `without_constraints`;
    - 4 commands: `test`, `version`, `capabilities`, `check-buffer`;
    - 1 module: `std.net`.
  - **`positional_patterns`:** its exit check fails. Patterns in `for`
    and in destructuring aren't implemented (ADR 0055, as revised).
  - **`error_set_parameters`:** it needs generic functions and function
    values, both experimental.
  - **`static_api_model`:** its API, `openapi(…)`, is in `std.http`.
  - **`owned_blocks`:** its API is `std.memory`, which also exports ADR
    0069's experimental `size`, and a module has one level. It promotes
    with record layouts, or when `size` moves out.
  - **`sealed_and_opaque`, `literal_types`,
    `methods_from_type_module`:** each acts across modules (inside one
    file `sealed` refuses nothing), and local modules and every std
    module are experimental. They promote with the module contract
    audit.
  - **`std_builtin_declarations`:** only std may use it. It promotes
    with the first std module that does.

  Each of these keeps its fixtures and ADR revisions from this batch.
- **Dependencies are recorded here, not in the matrix rows** (the exit
  check below names the rows). Each promoted item relies only on
  Preview language and on itself. `regions` and `borrow_parameters`
  rest on ADR 0067's O1 facts, which aren't a user-facing item.
  `std.net` imports no other module.

## Decision

### 1. No item becomes Stable in this ADR

Stable comes item by item, each in its own batch, as section 6
describes. This ADR takes items to Preview.

### 2. The shared work, first and in one batch

Every promotion below depends on this.

- **The feature matrix** gets Positive, Negative and Boundary columns
  holding repository paths (`tests/golden/region.fc`,
  `crates/cli/tests/regions.rs`, `runtime/tests/test_main.c`
  `test_regions`). Every item audited gets a row, commands included.
- **Formatter tests:** one `format(src) == expected` unit test for each
  construct with syntax:
  - function types, with and without `fails`;
  - generic declarations with constraints, and `interface`;
  - `without(…)`, `literal`, `builtin`, `layout(…)`;
  - `visible:` and `writable:`;
  - `borrow`, `region`;
  - `test` and `assert`;
  - defaults, named arguments, `with`, positional patterns;
  - slices.

  Each test is written by hand.
- **An evaluation-order rule in the language spec,** with a golden,
  `evaluation_order.fc`, that checks it in debug and release builds.
  It covers arguments, named and positional fields, spreads, `with`,
  binary operands, the bounds of slices, and a guard before its
  handler. The rule proposed is left to right as written; the audit
  confirmed it only for construction. Where the golden disagrees, the spec gets the exception
  written down, not a changed compiler.
- **ADR revisions, made here:**
  - **ADR 0043 section 6:** a std module's level is its entry in
    `capabilities-v1.json`, promoted like any item. What happens at the
    first release (names frozen, deprecation) is unchanged.
  - **ADR 0062:** exit checks for each slice, written from its
    decisions (the section 1 table of refusals, and so on), and recorded
    as met or not.
  - **ADR 0058:** its exit list divided by feature. Explicit type
    arguments and the 200-instantiation compile-time measurement stay
    with `generic_functions` and `generic_types`.
  - **ADR 0063:** exit checks for `without(Log, Show)`.
  - **Section 4 below** owns the commands that have no ADR.
- **The formats** `fastc.symbols.v1`, `fastc.docs.v1` and
  `fastc.layout.v1` get a page, `docs/formats.md`, with each key, its
  type and what it means. They also get entries under `formats` in
  `capabilities-v1.json`.
- **The stale documents listed above** are corrected, and
  `docs/stability.md`'s "none audited yet" becomes a pointer to this ADR.

### 3. Batch 1: to Preview after small fixes

Each row is what remains once section 2 is done. An item goes to
Preview only with everything it depends on: a Preview item never
relies on an experimental one.

| Item | What remains |
|---|---|
| `positional_records` | It has no ADR of its own: a revision of ADR 0055 accepts it, with its exit checks (arity, no mixing named and positional fields, declaration order, defaults). An error golden pins the three messages that `positional_records.rs` checks only by exit status. A boundary golden covers a variant with no fields and defaults. The spec sentence is replaced. |
| `borrow_parameters` | The exit check "an invalidating function-value call": a fixture, or a deviation saying that defunctionalization makes the call direct, as O5 says. `borrow` used as a local name. |
| `regions` | A golden that grows a region past one chunk, and one request of more than a quarter of a chunk. |
| `owned_blocks` (with `borrow_parameters`) | A panic golden for `memory.alloc(byte, -1)`. `std.memory`'s `size` stays experimental (ADR 0069), labelled as such in the module. |
| `array_slices` | Panic goldens for a start past the end on `[int]`, `[byte]`, `[str]` and an array of records. The exit check "`bench/http` no slower" was measured within WSL2's noise, which supports no claim: it is replaced by RI0 counts, deterministic, for the request path that uses slices. |
| `string_views` | The negative fixtures named (`panic_slice_range`, `panic_slice_char`). |
| `tests_and_assert` and the `test` command | Runner tests in which an `extern` block leaks, and in which one writes out of bounds, each failing under the sanitizers. Then ADR 0052's unmet exit check is met, and README's claim holds. |
| `defaults_and_named_arguments`, `record_with`, `positional_patterns`, `methods_from_type_module` | Goldens for: defaults evaluated per call; a default using a parameter, refused; `with` in a `match` arm; positional patterns in `for` and in `(a, b) =`; a method found twice, refused. ADR 0055's joint check, `todo_server.fc` using all five, is met by changing the example. |
| `shared_function_names`, `error_set_parameters` | Their checks, once ADR 0058's list is divided. The empty error set stays unsupported, recorded as a deviation. |
| `sealed_and_opaque`, `without_constraints`, `literal_types` | ADR 0062's and 0063's new exit checks. `with` on an opaque type that isn't sealed. Separate `.err` lines for positional and spread refusals. A literal that is empty or has escaped braces. |
| `std_builtin_declarations`, `static_api_model` | ADR 0062's checks. `builtin` as an ordinary name named in the matrix. An API-model golden for the root route and for a table with no routes. |
| `version` | Extra arguments refused with exit 2, where today they are ignored with exit 0. The output written down (`fastc X.Y.Z`, `--version`, `-V`), and a test. |
| `capabilities` | Its contract is that the output equals `docs/capabilities-v1.json`, checked by `check-status.py` and the editor tests; named in the matrix. |
| `check-buffer` | Its contract written down (section 4) from `editor_cli.rs`: input on stdin, at most 8 MiB, UTF-8, no `main` needed, its error codes, exits 0 to 3. |
| `std.net` | After the ADR 0043 revision: exit checks for ADR 0044 recorded as met. Panic goldens for `read` with `max` below 1 and `wait` with a timeout below -1. `std_net.fc` named. |

That is 23 items. Each promotion changes `capabilities-v1.json`,
`docs/stability.md` and the matrix row in the same batch (ADR 0065
section 5). Each is backed by the clean-checkout gate recorded in
`docs/roadmap.md` at or after the item's last change.

### 4. The commands without an ADR

Their contracts are recorded here, so they have exit checks:

- **`fastc version`** (also `--version` and `-V`) prints
  `fastc X.Y.Z` and a newline on stdout and exits 0. With any argument
  it prints `usage: fastc version` on stderr and exits 2
  (`crates/cli/tests/version.rs`).
- **`fastc capabilities --json`** prints `docs/capabilities-v1.json`,
  the `fastc.capabilities.v1` document embedded when compiled, and
  exits 0. `--help` prints its usage. Anything else exits 2 with an
  error on stderr (`info_cli.rs`'s `capabilities_argument_contract`).
  A single section or entry comes from `fastc agent query`, which is
  experimental.
- **`fastc check-buffer PATH`**:
  - reads the entry source from stdin: at most 8 MiB, UTF-8. `PATH`
    names it in diagnostics and locates its modules, and isn't read.
  - Like `check --json-v1`, it prints one `json-v1` object with
    `"schema_version":1` and exits:
    - 0, `ok`;
    - 1, `source_error`;
    - 2, `invocation_error` with `FC_INVALID_CHECK_ARGUMENTS`, when
      there isn't exactly one argument;
    - 3, `io_error` with `FC_SOURCE_READ_FAILED`, for input over 8 MiB,
      invalid UTF-8 or a failed read.
  - A file without `main` is checked as a module, not refused
    (`crates/cli/tests/editor_buffer.rs`, and `editor_cli.rs`'s
    `buffer_input_is_bounded_and_utf8`).
- **`symbols`** (`fastc.symbols.v1`): standalone files. Promotion
  waits for module support (decided with the module contract,
  section 5) and for its two error codes to be tested. (Corrected
  2026-12-18: ADR 0113 section 15 decides that the module contract
  doesn't require `symbols` to read module programs; doing so is the
  command's own decision.)
- **`docs`** (`fastc.docs.v1`): promotion waits for signatures of every
  receiver, which `--signatures` covers only partly. `--openapi` and
  `--logs` wait for their features.
- **`explain`:** `explain resources` rests on ADR 0067, all of which is
  implemented. `explain layout` rests on ADR 0069. The command is one
  entry, so it waits for both. The blocker in `docs/stability.md` is
  corrected to say so.
- **`explain-c`, `export-classifier` and `lsp`** stay experimental with
  no promotion planned. `explain-c` prints generated C, which no level
  covers (ADR 0065 section 4). `lsp` is a protocol foundation, not a
  server.

### 5. Batch 2: each needs a measurement, an implementation or a decision

These stay experimental. Each starts when its blocker is resolved,
with its own revision.

| Items | Blocker |
|---|---|
| `function_values`, then `failing_function_values` | ADR 0008's exit check: a router of 20 handlers and a kernel calling a stored function, each within 1.2× of direct calls, measured under GCC and Clang on a named machine. The informal 1.28× doesn't meet it. (Met 2026-12-18, amendment below; both Preview since batch 5, ADR 0119.) |
| `generic_functions`, `generic_types`, `interfaces` | The 200-instantiation compile-time measurement. For `generic_types`, a revision recording that constructors refuse type arguments (ADR 0083 DB2). For `interfaces`, a golden for two providers. (Explicit type arguments, listed here first, landed in `2829cd4`: `id[int](3)` works; corrected 2026-12-18, ADR 0058.) (Resolved 2026-12-19 by ADR 0119, batch 5: the measurement is met against a bound fixed first, the constructor decision is recorded in ADR 0058, and the three are Preview with `explicit_type_arguments`.) |
| `routes`, `views`, `guards`, `field_rules`, `std.http`, `std.json`, `std.auth`, `std.crypto`, `std.secret` | `std.http` and `std.json` are being changed on another branch. ADR 0057's sized path parameters, fuzzing through a table, and the `bench/http` comparison. ADR 0060's OpenAPI validated against the 3.1 schema. The independent review of `std.crypto` (ADR 0061). These promote together with their modules, so no feature is Preview inside an experimental module. |
| `checked_logging`, `std.log` | ADR 0063's access-log cost target, within 5%, measured on a controlled machine. Three WSL2 runs gave 5.6%, 8.9% and 5.1%, and the gate's stage is often inconclusive. Records written as JSON objects. |
| `record_layouts`, `byte_order`, `std.memory` (with `size`) | ADR 0069's read benchmark (4.0× against 2×), which needs ADR 0064's work on checked sums or a revision comparing with C that also checks for overflow. A second target, which these require for Preview by their own ADR. A golden for `layout` written twice, and a formatter test. |
| `local_modules` and the four module commands | The module contract audit, which has no defined scope. It needs its own ADR: a module section in the spec, negative fixtures named, and JSON output for `check-modules` or ADR 0065's claim removed. (Resolved 2026-12-18 by ADR 0113 and batch 4 below: `local_modules` is Preview; the commands stay experimental with no promotion planned.) |
| `packages`, `new`, `add`, `sync`, `verify` | A decision on ADR 0053, still Proposed, which would change `fastc.lock`. |
| `std.sqlite` | It takes `Sql`, a `literal` type (batch 1). ADR 0045 needs exit checks. |

### 6. The road to Stable

1. **A second target: Linux aarch64,** built with a cross GCC and run
   under `qemu-aarch64` user emulation. (Done instead on native ARM
   runners, 2026-12-18: `.github/workflows/aarch64.yml` runs the
   runtime with GCC and Clang under ASan and UBSan, the scheduler
   components, Clippy, the compiler crates and the generated-program
   suites on every pull request and every commit to `main`.)
   - The machine already has qemu and its binfmt registration. It has
     no aarch64 C library or cross compiler. Installing the packages
     `gcc-aarch64-linux-gnu` and `libc6-dev-arm64-cross` needs root;
     alternatively the packages can be downloaded and unpacked under
     `target/tools/` without it.
   - A gate stage builds the runtime and its tests, the goldens and the
     std C for aarch64, and runs them under qemu. ADR 0069's static
     assertions and byte-order goldens are the first real test of the
     claim that every target is little-endian with C's alignment.
   - Emulated runs support no performance claim. Performance claims
     stay x86_64-only until a native aarch64 machine is available.
2. **Releases:** see the amendment of 2026-12-14 below. `v0.2.0` is
   the first release. A Preview item counts as released once a tagged
   release lists it in its `CHANGELOG.md` section. Every tag is a
   public act, and its timing is the owner's decision.
3. **Stable, item by item.** A released Preview item is proposed for
   Stable in its own batch once it passes on both targets, with its
   measurements recorded on a named machine.

### 7. Also in this batch: widening conversions

`.to()` from an integer type to one that holds every value of it (`u32`
to `int`, `i8` to `i16`, `byte` to `u64`) is now a plain C conversion,
because it can't fail. The checked call is still used for every
conversion that can fail.

- It changes no behaviour. The golden `widening.fc` converts each
  type's extremes through each wider type, in debug and release.
- It has **no measured effect** on ADR 0069's read benchmark: 1.300
  billion instructions and about 201 million cycles both before and
  after. GCC had already removed the check by proving it couldn't fail.
  It is recorded in the semantic optimization ledger as a
  simplification of the generated C.

## Exit checks

- Section 2's shared work is done.
- Each batch-1 item meets ADR 0065's Preview checklist, with its paths
  in the matrix. A clean-checkout gate is recorded in `docs/roadmap.md`
  at or after its last change. `scripts/check-status.py` agrees.
- No Preview item depends on an experimental one: each item's
  dependencies are listed in its matrix row.
- A repository-wide search finds no document claiming a level other
  than the item's.

## Consequences

- 23 items go to Preview: their behaviour changes only through an
  ADR revision, with migration notes.
- Batch 2 is a list of measured or decided blockers, each with an owner
  ADR, not a list of "pending" notes.
- Stable remains a release decision, and the release is the owner's to
  make.

## Rejected alternatives

- **Marking everything Stable now:** ADR 0065 forbids it. Without a
  release and a second target, "Stable" would promise compatibility
  across releases that don't exist, on a target never tested.
- **Promoting everything to Preview with its gaps listed:** Preview
  means the semantics are settled and checked. An item whose exit
  check was missed, or never written, isn't settled.
- **Promoting language features ahead of their std modules** (routes
  before `std.http`): such a feature could still change in any commit
  through its module.

## Amendment, 2026-12-14: the first release is 0.2.0

The owner chose `v0.2.0` as the first release this ADR's section 6.2
describes. `0.1.0` was published only as `v0.1.0-preview.1`; no final
`v0.1.0` exists. The release's `CHANGELOG.md` section lists the Preview
items `docs/capabilities-v1.json` marks `supported` at that commit,
with migration notes.

`.github/workflows/distribution.yml` now publishes a `vX.Y.Z` tag as a
release (marked latest) and a `vX.Y.Z-preview.N` tag as a prerelease,
as before. Section 6.1's second target is still missing, so nothing
becomes Stable with this release: Stable still needs both targets, item
by item, in its own batch. Since 2026-12-26 it publishes only a commit of
`main` that passed every required check, the full gate among them,
and it is run by hand on `main` with a version and expected commit, then
requires owner approval before the release App creates the tag and publishes.
See [release setup](../release-approval.md). Pushing a tag publishes nothing by itself.

## Amendment, 2026-12-18: batch 3

Section 5's table, called batch 2, lists items each waiting on a
measurement, an implementation or a decision; they are still waiting.
This third batch promotes items added since batch 1 that needed only
the small fixes two audits of 2026-12-18 listed (at `8b77193`). Each
was checked again against the code; the read is as strict as batch 1's:
an item's core uses no experimental feature, and parts that arise only
with one follow that feature's level.

- **Promoted to Preview: 16 items.**
  - Syntax: `byte_literals`, `raw_strings`, `catch_blocks`,
    `match_arm_jumps`, `match_block_values`, `tuple_assignment`,
    `mut_parameters`, `assert_fails`, `test_cases`.
  - Methods and builtins: `array_truncate`, `array_contains`,
    `array_ends`, `array_sort`, `number_min_max`, `stderr_print`.
  - One module: `std.fs`, on Linux.
- **Evidence, as section 2 and ADR 0065 section 1 ask:**
  - each item's ADR has exit checks recorded as met, with the fixtures'
    paths, or a deviation saying why (ADRs 0073, 0074, 0075, 0081, 0082,
    0090, 0092, 0093, 0094, 0102, 0108, 0110). Raw strings had no ADR;
    ADR 0114 records them as implemented, CRLF included;
  - each has a feature-matrix row naming its positive, negative and
    boundary fixtures by path, and each item with syntax a formatter
    test in `crates/syntax/tests/fmt_constructs.rs`;
  - the language spec states raw strings, `assert … fails`, test cases
    and an array's ends, and the evaluation order of a method's receiver
    (before its arguments) and of `x in c` (`c` first), checked by
    `tests/golden/evaluation_order.fc`;
  - new boundary fixtures: `nan in [nan]` and the order of `contains`, a
    NaN in a one-element sort range, `0.0.min(-0.0)`,
    `panic_tuple_assign.fc`, `err_import_eprint.fc`, `eprint()` with no
    arguments, `catch_blocks_core.fc` (block handlers with no std module
    and no `eprint`), `raw_strings.fc` and `err_raw_string.fc`, an
    `async fn` with a `mut` parameter refused, and std.fs's empty
    files, NUL paths, folders and descriptors.
- **`tuple_assignment`'s own condition,** "until it has been used outside
  the compiler" (ADR 0102), is met by use: `examples/basics/tuples.fc`
  (`fastc examples tuples`) assigns to existing `mut` names and places.
- **Dependencies:** each relies on Preview language and on itself.
  `catch_blocks` and `match_arm_jumps` rest on `match_block_values`'
  value and leave rules, promoted with them. Parts that follow another
  item's level: the `std.memory` arm of `match_block_values.fc` (owned
  blocks), the std.json errors in `catch_blocks.fc`, the generic cases
  in `array_contains.fc`, `array_sort.fc` and `mut_params.fc`
  (generics), sorting `Uuid` (std.uuid), and `fastc symbols`' `mut` and
  `cases` keys (the `symbols` command). std.fs imports no module.
- **Stay experimental,** with their blockers in `docs/stability.md`:
  `generic_functions`, `generic_types`, `explicit_type_arguments` and
  `interfaces` (the 200-instantiation measurement; DB2's constructor
  decision; a two-provider golden), and every other std module:
  `std.process` imports std.json and std.secret; `std.time`'s `Instant`
  is `sealed opaque`, which waits on the module contract audit;
  `std.json`, `std.secret` and `std.uuid` need generics, sealed and
  opaque types or builtin declarations; `std.io` has no ADR and
  error names with a doubled prefix.
- **Documents corrected in the same batch:** the "a second target"
  blockers of std modules now say they are for Stable (ADR 0065 asks for
  one only there; ADR 0069's items are the exception, by their own
  ADR); `export-classifier` and `lsp` say no promotion is planned
  (section 4); ADR 0058's record of explicit type arguments and section
  5 above; the spec's "Experimental" for the Preview `borrow` and
  `region`; `docs/design.md`'s level for `fastc test`; std modules'
  "experimental until the first release" comments (ADR 0043 section 6
  was revised by section 2).
- **The clean-checkout gate** (ADR 0065 section 1) is recorded in
  `docs/roadmap.md` once run on a fresh checkout of this batch's last
  commit, as batch 1's was (`e36d129`).

## Amendment, 2026-12-18: batch 4, the module contract

Section 5's audit is ADR 0113, the module contract. It writes the
module rules into the language spec's new "Modules" section, decides
what was unwritten (another module's `main`, `extern` privacy, a
module's function as a value, name resolution and hiding, the loader's
limits, links and failures, evaluation order, determinism), and adds
the fixtures each item lacked, none importing a std module. No compiler
behaviour changed, so no self-hosted port changed.

- **Promoted to Preview: 6 items.**
  - `local_modules` (ADR 0041, ADR 0113);
  - `grouped_imports` (ADR 0111, which gains exit checks);
  - `sealed_and_opaque` and `literal_types` (ADR 0062 slices 1 and 3);
  - `methods_from_type_module` (ADR 0055 section 4);
  - `positional_patterns` (ADR 0055 as revised 2026-12-18), added to
    the batch once its `for` and `=` positions were implemented: its
    exit checks are recorded in that revision, its fixtures in the
    feature matrix, and its formatter test is
    `record_patterns_in_for_and_assignment`.

  The module parts of two Preview items are now covered and no longer
  listed as following `local_modules`: the export rule of
  `shared_function_names` (`shared_names_module.fc`,
  `err_overload_export.fc`) and named arguments through a module in
  `defaults_and_named_arguments` (`modules_named_args.fc`,
  `err_modules_named_args.fc`).
- **Evidence, as section 2 and ADR 0065 section 1 ask:** each item's
  exit checks are recorded as met in ADR 0113, with fixture paths, and
  in ADR 0041, 0055, 0058, 0062 and 0111; each has a feature-matrix
  row naming its positive, negative and boundary fixtures; the
  formatter test `imports_and_exports` covers `import`, grouped imports
  and `export`; `crates/cli/tests/module_contract.rs` checks the
  loader's limits at their boundaries, links leaving the project, a
  module that isn't UTF-8, determinism, and the module commands. One
  deviation: the import and depth limits are reported without a
  location (ADR 0113, Exit checks).
- **Dependencies:** each item's core uses only Preview language. Parts
  that follow another item's level: importing a std module follows that
  module (std.fs and std.net are Preview, the rest experimental), and a
  package follows `packages`; decoding, encoding and `json(check:)` of
  sealed and opaque types follow std.json; `Sql` and `trusted` follow
  std.sql; a module's function as a value, and a `str` through a
  function value of a literal type, follow `function_values`; generic
  functions and types across modules follow the generics.
- **Stay experimental:**
  - `check-modules`, `run-modules`, `explain-modules` and
    `build-modules`, with no promotion planned: `check`, `run`, `build`
    and `test` cover module programs; what the commands add is an
    explicit root (a `fastc.toml` there gives the Preview commands the
    same graph), generated C (`explain-modules`, like `explain-c`) and
    the partitioned-build research that `bench/partition-cache.py`
    drives (ADR 0113 section 14). They now have tests for their
    arguments, output and failures.
  - `symbols`, for its own checklist (ADR 0113 section 15).
  - `interfaces`, whose two-provider golden is now met
    (`err_interface_providers.fc`), still waits for `generic_functions`
    and the 200-instantiation measurement; `function_values`, the
    generics and every std module are other streams' and unchanged.
    std.time's `Instant` is `sealed opaque`, no longer a blocker; the
    module's own Preview checklist still is.
- **Documents corrected in the same batch:** the spec's Compatibility
  sentence (modules removed from the audits owed), section 4's
  `symbols` entry and section 5's row above, ADR 0065 section 6 item 3,
  ADR 0041's Consequences, the quickstart's module and sealed/literal
  labels, `docs/design.md` section 10, the roadmap's M4 row, and the
  VS Code tests that assert these levels.
- **The clean-checkout gate** (ADR 0065 section 1) is recorded in
  `docs/roadmap.md` once run on a fresh checkout of this batch's last
  commit, as for batch 3.

## Amendment, 2026-12-18: function values' exit check

Section 5's blocker for `function_values` is resolved: ADR 0008's exit
check, now `bench/function_values/run.py`, is met under GCC 13.3 and
Clang 18.1 on a named machine (ADR 0008, revision of 2026-12-18;
`docs/performance/2026-12-18-function-values.md`), with the router
measured against the plain `match`. The 1.28× above was informal and
predates the change that met it. `function_values` is eligible for
Preview and `failing_function_values` follows it; both promote in their
own batch.

## Amendment, 2026-12-19: batch 5, generics, interfaces and function values

ADR 0119 audits the 62 entries still experimental at `947ddd3` against
this ADR's bar and promotes 7 to Preview: `generic_functions`,
`generic_types`, `explicit_type_arguments`, `interfaces`,
`error_set_parameters`, `function_values` and `failing_function_values`.

- Section 5's row for the generics is resolved: ADR 0058's measurement
  of 200 instantiations is `bench/generics`, met against a bound of 1.5×
  fixed before measuring (ADR 0119 Decision 2); `generic_types`' check
  of `Page[int](…)` is replaced by a deviation recorded in ADR 0058
  (constructors take no type arguments, ADR 0083 DB2); the two-provider
  golden was met in batch 4.
- The amendment "function values' exit check" above is carried out:
  `function_values` and `failing_function_values` promote here.
  `error_set_parameters`, which waited on both (batch 1), promotes with
  them.
- The audit's probes found two defects, fixed in this batch with
  goldens (ADR 0119, "Two defects found by the probes").
- The 55 other entries stay experimental, each with its missing piece
  in ADR 0119 and `docs/stability.md`.
- The clean-checkout gate (ADR 0065 section 1) is recorded in
  `docs/roadmap.md` once run on a fresh checkout of this batch's last
  commit, as for batches 3 and 4.

