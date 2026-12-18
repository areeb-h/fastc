# ADR 0093: Tests that expect a failure, tests with cases, and the runner's output (T1–T3)

- **Status:** Accepted 2026-12-15. T1, T2 and T3 implemented 2026-12-15
  (see Implementation status). T2 (`assert_fails`) and T3 (`test_cases`)
  are Preview since 2026-12-18 (ADR 0070 batch 3; see the record at the
  end).
- **Revises:** [ADR 0052](0052-tests.md) (`fastc test`), whose
  `tests_and_assert` and `test` entries are Preview since
  [ADR 0070](0070-preview-and-the-road-to-stable.md). Every change here is
  an addition: no program or test that works today changes meaning, and
  the runner's default output and its `--json` format (version 1) only
  gain lines and keys.
- **Scope:** the first three of the testing slices in "Later slices"
  below. Each slice is accepted, implemented and promoted on its own.

## Context

ADR 0052 gave Fastc tests beside the code: `test "name" { … }`, `assert`
showing both sides of a comparison, `panics "text"` tests, and a runner
that runs each test in its own process, under the sanitizers and the leak
tracker, and can't pass by running nothing. Two outside proposals
(2026-12-15) asked for more: `expect` statements, parameterized cases,
failure and panic expectations, UI and database testing, property tests,
contracts, and a `fastc verify` command. They were checked against the
compiler, which was run on scratch programs. What they found:

- **Already done:** `assert a == b` prints `left:` and `right:` for
  every comparison, each side evaluated once (ADR 0052 §2, verified). A
  test's `?` fails it with the error. A fresh SQLite database per test,
  built from the project's migrations, works today with
  `open(":memory:")` and `migrate(db)`.
- **Gap 1: no way to say "this call must fail".** ADR 0052 §1's own
  example doesn't compile, and verifying that today gives:

  ```fastc
  test "rejects two dots" {
      e = parse_price("1.2.3") catch e => e   # error: expected int, found BadPrice
      assert e == BadPrice                    # error: `BadPrice` needs its fields
  }
  ```

  A `catch` arm must give the value the call would have, so a test of a
  failure has to invent a sentinel value or write a `match` inside a
  `catch` block.
- **Gap 2: table tests stop at the first failing row.** A `for` over
  cases inside one test works, but the first failing `assert` panics
  and ends the process, so the other cases never run, and the failure
  names the test, not the case.
- **Gap 3: the text output shows only failures and a total time.**
  Each test's time is only in `--json`. Finding the slow test needs a
  JSON tool.

## Decision

### T1. The runner's output and arguments

- **`--verbose` (or `-v`) lists every test** in file and line order,
  then the three slowest:

  ```
  ok    prices.fc:4 reads whole euros (0.6 ms)
  FAIL  prices.fc:8 reads cents (0.7 ms)
    …
  slowest: prices.fc:31 big table (184 ms), …
  14 passed, 1 failed, in 3 files (0.21 s)
  ```

  Without it the output is exactly what it is today.
- **A module name selects its file,** as `import` resolves it:
  `fastc test geo.shapes` runs `geo/shapes.fc` and the modules it
  imports, like `fastc test geo/shapes.fc`. An argument that names
  neither a file nor a module is a usage error (exit 2).
- **ADR 0052 §1's example is replaced** by one that compiles (T2's
  form), and that document gets a revision note pointing here.

### T2. `assert … fails`

```fastc
test "rejects two dots" {
    assert parse_price("1.2.3") fails BadPrice
}

test "a full queue says who is waiting" {
    assert reserve(9) fails Busy(9)
    assert reserve(-1) fails, "negative counts are refused"
}
```

- `assert EXPR fails` passes when `EXPR` fails with any error;
  `assert EXPR fails PATTERN` passes when the error matches `PATTERN`,
  which is any pattern `match` accepts for that error: a type of the
  error set (`BadPrice`, `Busy(_)`), with fields (`Busy(9)`), or
  several (`Busy(_) | Gone(_)`). A message may follow, as for any
  `assert`.
- `EXPR` must be able to fail: a call whose function `fails`, with no
  `?` or `catch`. Anything else is an error ("`f()` can't fail, so
  `assert … fails` would never pass"). A pattern no error of the set can
  match is an error as well, like an impossible `match` arm.
- `EXPR` is evaluated once. Nothing after the `assert` could see a name
  the pattern binds, so one is refused as never used (write `_`); a test
  that inspects an error's fields further uses `catch`.
- **When it doesn't fail as expected,** the report says what happened,
  shown the way `print` shows it: `nothing` for a call that returns
  nothing, and the type's name for a value that can't be shown or isn't
  `Log` (a panic's report is an operational diagnostic, ADR 0063):

  ```
  FAIL prices.fc:11 rejects two dots
    panic at prices.fc:12: assert parse_price("1.2.3") fails BadPrice
      returned: 123
  ```

  or `failed with: Busy(waiting: 3)` for an error that doesn't match.
- It is a statement, like `assert`, and works outside tests as a check
  that panics with the same report. It never catches a panic: a panic
  ends the process (ADR 0052 §3), and `panics "text"` remains the way to
  test one.
- `fails` is already a contextual word. After an `assert`'s expression it
  starts this clause; nowhere else changes.

### T3. Cases

```fastc
test "adds" for (a, b, want) in [
    (1, 2, 3),
    (2, 2, 4),
    (-1, 1, 0),
] {
    assert add(a, b) == want
}
```

- `for PATTERN in [ … ]` after the name gives a test its cases: each
  element of the array literal is one case, bound to `PATTERN` as a
  `for` would bind it. The elements are checked like that `for`'s array.
  `panics "text"` may follow and applies to every case.
- **The cases are an array literal written there,** so the runner
  knows how many there are without running anything, and each element is
  evaluated only in its own case's process. An empty list is an error ("a
  test needs at least one case").
- **Each case is a test of its own:** its own process, timeout and
  result. It is named by the test's name and its position from 1,
  `adds [3]`, and located at its element's line, so a failure points at
  the row:

  ```
  FAIL math.fc:3 adds [2]
    panic at math.fc:7: assert add(a, b) == want
      left:  4
      right: 5
    case: (2, 2, 5)
  ```

  The `case:` line shows the element as written (see Implementation
  status).
- `--filter` matches against the full name: `--filter adds` runs every
  case, `--filter "adds [3]"` runs one. The counts count cases.
- `--json` lists each case as one entry with an added `"case"` key (its
  position); a test without cases has no `"case"` key, as today. The
  format stays version 1.

### Levels and tooling

- `assert … fails` and test cases enter `docs/capabilities-v1.json` as
  their own **experimental** features (`assert_fails`, `test_cases`;
  Preview since ADR 0070 batch 3);
  `tests_and_assert` and `test` stay Preview and unchanged. T1's flag and
  module argument are part of `test`, so they are Preview additions,
  recorded here as this ADR requires.
- Each syntax slice updates, in the same change: the formatter, the
  editor grammar, `fastc symbols` (a test's case count), `fastc agent
  topic tests`, the self-hosted parser (`compiler/syntax/parser.fc`,
  with fragments under `tests/self-host/`, AGENTS.md), and
  `docs/language-spec.md`.

## Exit checks

**T1:**
- `crates/cli/tests/testing.rs`: the default output is unchanged
  byte for byte; `--verbose` lists passing and failing tests in order
  with times and names the slowest; a module name runs its file; an
  unknown name exits 2.
- ADR 0052 §1 compiles as written (a golden containing it).

**T2:**
- Goldens:
  - passes with a type, a pattern with fields and a bare `fails`;
  - fails, with the report, when the call returns (a printable and an
    unprintable value) and when it fails with a different error;
  - outside a test, it panics with the same report.
- Rejections (`err_*.fc`): a call that can't fail, a call with `?`, a
  `T?`, a pattern no error can match, a name the pattern binds.
- The operand is evaluated once (a golden counting calls).
- The formatter, the self-hosted parser (identical trees on new
  fragments), the agent topic.

**T3:**
- `crates/cli/tests/testing.rs`:
  - each case runs in its own process: a panicking case fails alone;
  - names and lines point at each row;
  - `--filter` selects a test's cases and a single case;
  - `--json` has a `"case"` key only on cases;
  - the counts count cases;
  - a `panics` test with cases.
- Rejections: an empty list, an element of the wrong type, a list that
  isn't an array literal.
- The formatter, the self-hosted parser, `fastc symbols`, the agent
  topic.

## Implementation status

**T1, implemented 2026-12-15:**
- `--verbose` or `-v` prints `ok    FILE:LINE name (time)` or
  `FAIL  FILE:LINE name (time)` for each test in file and line order, then
  `slowest:` with up to three tests, slowest first, when more than one
  ran. A time is shown in tenths of a millisecond below 10 ms, whole
  milliseconds below a second, then seconds. `--json` ignores it.
- An argument that isn't an existing path and doesn't end in `.fc` is
  read as a module name with the same rule as `import`
  (`ModulePath::parse`, `relative_file`), from the current folder. A name
  with no file is a usage error: "`geo.shape` is not a file, a folder or
  a module (no geo/shape.fc)", exit 2.
- ADR 0052 §1 is corrected, and its example is run by
  `crates/cli/tests/testing.rs`'s `the_adr_example_passes_as_written`,
  which reads it from the document. It uses today's form, `catch -1`;
  T2 replaces it with `assert … fails`. The test found two more errors
  the ADR had: two calls without `?`.
- Tests: `verbose_lists_every_test_with_its_time_and_the_slowest` and
  `a_module_name_selects_its_file` in `crates/cli/tests/testing.rs`; the
  default output is pinned by `failures_are_reported_in_file_and_line_order`,
  which is unchanged.

**T2, implemented 2026-12-15:**
- The parser rewrites `assert value fails [pattern] [, message]`, as it
  rewrites `assert`, into a loop run once:
  `for _ in 0..1 { panic("assert …\n  returned: {value catch …}") }`.
  The `catch` leaves the loop on an error; with a pattern it first
  matches it, `pattern if true => {}` then `_ =>` a `panic` reporting
  `failed with:` (the guard keeps that arm reachable when the pattern
  covers every error). One expression kind is new, `Shown`, for what
  only the checker knows: whether the value can fail, and how a value
  that is nothing, can't be shown or isn't `Log` is reported.
- A call that can't fail, one passed on with `?`, and a `T?` are refused
  with their own help ("`find(1)` is a `T?`, and `none` isn't an
  error"). A pattern of a type outside the error set is refused as in a
  `match`.
- The self-hosted parser keeps the `assert` as written;
  `compiler/parse_dump.fc` prints the rewriting and its budget walk visits
  the rewriting's nodes, checked by fragments and three generated budget
  cases in `scripts/self-host-parser.sh`. The formatter needed no
  change: it keeps the spacing between words as written.
- Found and fixed on the way: a valued `match` whose arms are all `_`
  left its scrutinee unused in the C, and every `fastc test` failed under
  `FASTC_STRICT=1` on an unused, empty field table; a `panic` message's
  holes were checked twice, so their errors were reported twice; and the
  checker now reports identical diagnostics once (a pure side of an
  `assert` is checked once per copy in its report).
- ADR 0052 §1's "rejects two dots" now reads
  `assert parse_price("1.2.3") fails BadPrice`.
- Tests: goldens `assert_fails`, `panic_assert_fails`,
  `panic_assert_fails_error`, `err_assert_fails`;
  `assert_fails_reports_what_happened_instead` in
  `crates/cli/tests/testing.rs`; `tests/self-host/parser/assert_fails.frag`.

**T2, revised 2026-12-18 (errors of several types, opaque errors):**
- When the call can fail with several error types, the `failed with:`
  report shows the error the call failed with if its own type is `Show`
  and `Log`, and otherwise names that type. A caught error of several
  types is checked type by type wherever a lone one is, in a log or
  panic message's holes too (goldens `panic_assert_fails_unlogged`,
  `err_log_error_set`).
- An opaque error type from another module is matched by its name alone
  (`fails Bad`); `Bad(_)` is refused, as in any `match`, with help
  naming `Bad`. Test: `assert_fails_with_opaque_errors_and_error_sets`
  in `crates/cli/tests/testing.rs`.
- A test whose `?` fails it reports the error by the same rule:
  written out when its type is `Show` and `Log`, otherwise
  `error: a value of type T, which can't be shown`, each member of a
  set on its own; so does an error leaving `main` (ADR 0063, revision
  2026-12-18). Test:
  `an_error_leaving_a_test_or_main_is_named_when_it_cant_be_shown`.

**T3, implemented 2026-12-15:**
- `TestDecl` holds its cases (the pattern and the array literal's
  elements). `fastc_syntax::testing::runs` lists what runs as one process
  each, a test or one case, and both the runner and the test functions
  follow it, so their numbering can't disagree. A case's function binds
  the pattern to its element (a name or `_` as `name = value`, a tuple as
  a destructuring), then runs the body. The element is a `CaseRow`, which
  the checker types with every row, as the array they were written as,
  and evaluates alone: an empty `[]` in one row takes its type from
  another (revised after v0.2.6, which typed each row by itself), and an
  element's error is reported once (T2's rule).
- The `case:` line shows the element **as written**, its whitespace
  collapsed, after the failure's output, rather than its value: the
  runner knows the text without running the case, and the row is what
  the reader edits. A value printed by the case's process would add a
  protocol for a line the source already gives.
- The pattern is refused where a `for` refuses it: only names, `_` and
  tuples of them ("this pattern might not match"). (Since ADR 0055's
  revision of 2026-12-18 a `for` also takes record patterns,
  `Point(x, y)`, and so do cases.)
- `fastc symbols --json` gives each test a `cases` count, or `null`
  (`docs/formats.md`).
- Tests: `each_case_is_a_test_of_its_own` and
  `cases_are_an_array_literal_of_one_type`,
  `an_empty_array_in_a_case_takes_its_type_from_the_other_rows` in
  `crates/cli/tests/testing.rs`; `tests/self-host/parser/test_cases.frag`.

## Later slices (not decided here)

Each needs its own ADR, in roughly this order:

- **T4: property tests.** Generated inputs, a seed (`--seed N`) and
  shrinking to a smallest failing input, with every part written in this
  repository (a random-number generator and generators in std).
- **T5: a database fixture.** Sugar over the SQLite pattern above;
  PostgreSQL with ADR 0084.
- **T6: a UI test harness.** Rendering, firing events and reading
  elements of a view, built on view requests, once the view grammar
  (ADR 0076, experimental) settles.
- **T7: `--watch`, `--changed` and coverage.** Coverage needs source
  locations in the generated C first.
- **T8: contracts.** `requires` and `ensures` checked at run time,
  never compiled out (ADR 0052 §2). Type invariants, automatic test
  generation, mutation testing and symbolic execution are research,
  each with its own ADR.

## Rejected alternatives

- **An `expect` statement.** It would do what `assert` does, and ADR 0052
  already rejected a second spelling (`assert_eq`). `expect` is also a
  function name the self-hosted parser uses 58 times.
- **A `cases(a, b) { rows }` clause.** New grammar for what a `for`
  pattern over an array literal already says.
- **`expect x panics` inside an expression.** A panic ends the process;
  catching one would need unwinding, which the runtime doesn't have and
  won't add for tests.
- **A `fastc verify` command for generated tests.** `fastc verify`
  already checks packages against `fastc.lock` (ADR 0051).
- **Cases from any expression** (`for x in load_cases()`). The runner
  couldn't count them without running code, and every case would build
  the whole list in its own process.

## Exit checks recorded (ADR 0070 batch 3, 2026-12-18)

T1 was recorded met above, as part of the Preview `test` command. For
T2 and T3, each check of "Exit checks" is met:

**T2 (`assert_fails`):**

- Goldens: passes with a type, a pattern with fields, several patterns
  and a bare `fails` (`tests/golden/assert_fails.fc`); fails with the
  report when the call returns a printable value
  (`tests/golden/panic_assert_fails.fc`) and when it fails with another
  error (`panic_assert_fails_error.fc`); an unprintable value
  (`crates/cli/tests/testing.rs`
  `assert_fails_reports_what_happened_instead`,
  `assert_fails_with_nested_opaque_records`); outside a test, a panic
  with the same report (`panic_assert_fails.fc`).
- Rejections: a call that can't fail, `?`, a `T?`, an impossible
  pattern, a bound name (`tests/golden/err_assert_fails.fc`).
- Evaluated once (`assert_fails.fc` prints each `reserve(n)` call).
- Formatter: `crates/syntax/tests/fmt_constructs.rs`
  `assert_fails_and_test_cases`. The self-hosted parser:
  `tests/self-host/parser/assert_fails.frag`. The agent topic: `fastc
  agent topic tests`.
- The language spec, which this ADR requires each syntax slice to
  update, now states `assert … fails` (Failure), with what happens to
  the value: a returned value is shown in the report and the panic ends
  the process; a matching error is released when the statement ends.

**T3 (`test_cases`):**

- `crates/cli/tests/testing.rs` `each_case_is_a_test_of_its_own`: a
  process per case with a panicking case failing alone, names and lines
  at each row, `--filter` selecting a test's cases and one case, the
  `"case"` key only on cases, the counts, a `panics` test with cases,
  `_` and nested tuples as patterns.
- Rejections: an empty list, an element of the wrong type, a list that
  isn't an array literal (`cases_are_an_array_literal_of_one_type`); an
  empty array in one row typed by the others
  (`an_empty_array_in_a_case_takes_its_type_from_the_other_rows`).
- Formatter: `fmt_constructs.rs` `assert_fails_and_test_cases` (a case
  list over several lines). The self-hosted parser:
  `tests/self-host/parser/test_cases.frag`. `fastc symbols`' `cases`
  count is that command's part and follows its level. The agent topic:
  `fastc agent topic tests`.
- The language spec now states test cases (Failure).
