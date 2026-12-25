# ADR 0052 — `fastc test`

- **Status:** Accepted 2026-12-12. Implemented 2026-12-12 (experimental); see
  Implementation status.
- **Date:** 2026-12-12
- **Builds on:** ADR 0041 (modules), ADR 0051 (packages), the Helix
  lessons in `docs/helix-lessons.md` §2 and §3.

## Context

fastc tests itself with goldens: a program and the output it must print.
That works for the compiler and is awkward for a program's own code: a
check needs a `main`, a print and an expected file, and one failure stops
the rest. Packages (ADR 0051) make this urgent: a library is trusted by
its tests.

Helix had a test runner and three of its bugs were in the runner itself
(`docs/helix-lessons.md`): it ran only the first file, counted a linked
file 41 times, and skipped tests nothing called. A runner that can pass
while running nothing is worse than none.

## Decision

### 1. Tests sit beside the code

```fastc
fn parse_price(s: str) -> int fails BadPrice { … }

test "reads whole euros" {
    assert parse_price("12")? == 1200
}

test "reads cents" {
    price = parse_price("12.50")?
    assert price == 1250, "cents are kept"
}

test "rejects two dots" {
    assert parse_price("1.2.3") fails BadPrice
}

test "reading past the end panics" panics "out of bounds" {
    xs = [1, 2, 3]
    print(xs[xs.count()])
}
```

- `test "name" { … }` is a top-level declaration in any `.fc` file. It
  sees the module's private definitions, so a function is tested without
  exporting it. Names are unique within a file.
- `panics "text"` after the name expects the test to panic with a message
  containing `text`; finishing normally then fails it.
- **Tests are never part of a program.** `run` and `build` leave them
  out, so they cost nothing at run time. `check` checks the file's tests.
- A file of only tests needs no `main`.

### 2. `assert` shows the values

- `assert cond` and `assert cond, "message"` are statements. When `cond`
  is false, the failure shows the source text and, for a comparison
  (`==`, `!=`, `<`, `<=`, `>`, `>=`), both sides' values, printed the way
  `print` prints them:

```
FAIL prices.fc:4 reads whole euros
  panic at prices.fc:5: assert parse_price("12")? == 1200
    left:  120
    right: 1200
```

- `assert` works outside tests too, as a check that panics with the same
  report. It is never compiled out: fastc keeps its checks in release
  builds, and a check that vanishes in release is a different program.

### 3. The runner

```
fastc test                  every test in the project (or this folder)
fastc test prices.fc        one file and the modules it imports
fastc test --filter cents   tests whose name contains "cents"
fastc test --release        optimized, without the sanitizers
fastc test --json           results for tools and agents
```

```
fastc test
FAIL prices.fc:4 reads whole euros
  …
14 passed, 1 failed, in 3 files (0.21 s)
```

- **Every test runs in its own process,** started from one built binary
  per file. A panic, a crash or an infinite loop (stopped after
  `--timeout`, default 10 s) fails that test and no other, and each test
  starts from the same state.
- **Tests run in debug mode by default:** AddressSanitizer, UBSan and the
  leak tracker. A test that leaks or reads past an array fails, with the
  report. With GCC on AArch64, debug builds start with ASan's stack
  use-after-return check off, which made them hundreds of times slower
  there; `ASAN_OPTIONS=detect_stack_use_after_return=1` turns it on. `--release` runs them optimized.
- Tests run in parallel, one process per core; the report is in file and
  line order, the same every run.
- Exit code 0 when all pass, 1 when any fails, 2 for a usage error.

### 4. The runner can't pass by running nothing

- `fastc test` finds every `.fc` file under the project folder, skipping
  `.git` and packages' folders. Files are identified by canonical path,
  so a link to a file is one file, and a link leading out of the project
  is an error.
- **No tests found is a failure,** not a pass: `error: no tests in …`.
  So is a `--filter` that matches nothing.
- The count printed is the count run. `--json` lists each test with its
  file, line, name, result and time.
- Package tests aren't run: a package is trusted by its hash, and its
  own repository runs its tests.

### 5. Syntax and names

- `test` is a keyword only at the start of a top-level declaration
  followed by a string; elsewhere it stays a name, so `test = 1` still
  works. `assert` becomes a keyword. No program in the repository uses
  either as a name.
- Tooling: the formatter formats both, `fastc symbols --json` lists
  tests, the language server reports errors in them, and `fastc agent`
  documents them.

## Consequences

- A library is tested where it is written, with no `main` and no
  expected-output files. Goldens stay for the compiler.
- Every test checks for leaks and undefined behavior unless asked not to,
  which no test runner of npm, Cargo or Go does by default.
- Starting a process per test costs about a millisecond each; it works the
  same on any system with processes, unlike forking.

Exit checks:

- goldens for `assert` output (each comparison, a message, records and
  arrays as values) and for errors: duplicate names, `assert` on a
  non-bool, a test called like a function;
- runner tests: a passing and failing file, a panic, a `panics` test that
  doesn't panic, a crash (segfault through C), a leak, an infinite loop
  under `--timeout`, `--filter`, `--json`, a linked file counted once, no
  tests found, a filter matching nothing;
- `run` and `build` output is byte-identical with and without tests in
  the file;
- `examples/` gains a tested module, checked by `examples/check.sh`.

## Implementation status

Implemented 2026-12-12, experimental:

- The parser reads `test "name" [panics "text"] { … }` at the top level
  (`test` and `panics` stay ordinary names elsewhere) and `assert`, now a
  keyword. `assert` becomes `if cond {} else { panic(report) }`; a side of
  a comparison with a call in it is bound once to `_assert.left` or
  `_assert.right`, names no program can write, in a scope of its own, and a side without one is used
  directly, so literals keep their types. The message may be any value
  `print` prints.
- `fastc_syntax::testing::include` adds a file's tests as functions no
  source can name, with inferred `fails`, and an empty `main` to a file of
  only tests; a test has no name a program can write, so it can't be
  called. `test` and `check` (and the language server, for the open
  file) include them; `run` and `build` don't. With `tests` set, the
  emitter's `main` runs the test its argument names.
- `fastc test` (`crates/cli/src/test_cli.rs`) builds each file's binary
  in parallel and runs each test as `binary <index>`. Exit 0 passes, 101
  is a panic (passing a `panics` test whose text it contains), 70 or
  LeakSanitizer is a leak, AddressSanitizer and UBSan reports are named,
  a signal is a crash. Only the failures are printed, then the counts.
- Tests found: `crates/cli/tests/testing.rs` (5 tests), goldens `assert`,
  `panic_assert`, `err_assert` and `err_test_names`, and
  `examples/testing/prices.fc` checked by `examples/check.sh`.

Exit checks not met at first: no test produced a leak or an
AddressSanitizer report on purpose. `fastc check` checks the entry
file's tests, not those of the modules it imports; `fastc test` checks
those.

**Revised by ADR 0070 (2026-12-15):**

- **A leak:** met. `a_leak_fails_its_test_in_debug_mode` in
  `crates/cli/tests/testing.rs` has a test whose `extern` handle's drop
  (`strlen`) doesn't free what `strdup` allocated.
  - In debug mode the test fails with "leaked memory" and
    LeakSanitizer's report, and the next test still runs.
  - In `--release`, which has no sanitizer, it passes.
  - The reason first given ("no fastc program can cause" a leak) was
    wrong: an `extern` block can.
- **An out-of-bounds write:** replaced. A buffer reaches C only as a
  `[byte]` with its true length, and run and build compare each
  declaration with its header. So no correct declaration lets C write
  past a buffer, and a wrong one (`memset` declared with the length as
  its fill) is refused as not matching `string.h`. A double free
  through `free` on a handle is refused the same way. Every
  AddressSanitizer report a test could produce would need a C library
  with a bug in it. LeakSanitizer is part of AddressSanitizer, and the
  leak test shows its reports reach the runner.
- **A crash through C:** the test calls `abort` (signal 6), not a
  segfault; the runner treats any signal alike.

**Amended (2026-12-15): a file named is tested with the modules it imports.**
§3 said `fastc test prices.fc` tests "one file and the modules it
imports", but the runner tested the file alone, so `fastc test main.fc`
passed without running a module's failing test. Now every file named or
found brings the files of the project modules it imports, directly or
not, each counted once and tested as its own file. std modules and
packages' modules stay out (§4). `--filter` applies to them as to any
file. Test: `a_file_is_tested_with_the_modules_it_imports` in
`crates/cli/tests/testing.rs`.

**Revised by ADR 0093 (2026-12-15):** §1's example didn't compile. Its
first two tests called `parse_price` without `?`, and a call that can
fail must be handled; they now use `?`. §2's report now shows the
runner's real format. The
"rejects two dots" test was written as `e = parse_price("1.2.3") catch e => e` and
`assert e == BadPrice`, which never compiled. A `catch` arm gives the
value the call would have had, and a record compares only with a whole
record. It now uses ADR 0093's T2, `assert … fails`, and
`crates/cli/tests/testing.rs` runs this section's example.

## Not decided here

- **Benchmarks** (`bench "name" { … }`), with the measuring rules
  `bench/` already follows.
- **Snapshot tests**, comparing output with a file, like the goldens.
- **Property tests** (generated inputs).
- **Test fixtures** shared between tests; a plain function does it now.

## Rejected alternatives

- **Tests in separate `_test.fc` files only,** as Go. They can't see
  private definitions without exporting them, and the code and its
  tests drift apart. A separate file still works: it's a module that
  imports what it tests.
- **`assert_eq(a, b)` and friends,** as Rust. Showing both sides of any
  comparison makes one `assert` enough.
- **Running tests in threads of one process.** One crash, leak or global
  takes every test with it, and output interleaves.
- **Release mode by default.** Faster, but the sanitizers are what turn
  a silent bug into a failing test.
