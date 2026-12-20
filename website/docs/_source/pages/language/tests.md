---
title: Tests
description: Test blocks, assert, testing that a call fails, testing panics, test cases, and running tests with fastc test.
status: tests_and_assert, assert_fails, test_cases, cmd:test
---
Tests live in the same file as the code, or in a file of their own, and see its private functions.

@example tests/prices.fc test

## test and assert

- `test "name" { … }` sits at the top level of any file. `run` and `build` leave tests out; `check` checks them.
- `assert cond` or `assert cond, "message"` panics when false. For `==`, `!=`, `<`, `<=`, `>`, `>=`, the report shows both sides' values.
- `?` works in a test: an error fails it.
- `assert` is a keyword; `test`, `panics` and `fails` are not.

A failing assertion shows both sides:

@example tests/failing.fc test exit=1

## Testing that a call fails

`assert parse_price("1.2.3") fails BadPrice`, `assert reserve(9) fails Busy(9)`, or a bare `fails` for any error, with an optional `, message` (Preview). The pattern is a `match` pattern for the error that binds nothing; the call must be one that can fail, written without `?`. When it doesn't fail, the report says what happened instead: `returned: 120`, `returned: nothing`, or `failed with: Gone(…)`. `assert … fails` also works outside tests.

## Testing a panic

`test "name" panics "text" { … }` passes when the body panics with a message containing the text.

## Test cases

`test "adds" for (a, b, want) in [(1, 2, 3), (2, 2, 4)] { … }` runs each element as a test of its own, in its own process, named `adds [2]` and located at its row (Preview). Its failure ends with `case: (2, 2, 4)`, and `--filter "adds [2]"` runs one. The cases are an array literal written there, at least one, bound as a `for` binds; `panics "text"` may follow.

## Running tests

- `fastc test` runs every `.fc` file under the folder; `fastc test app.fc` that file and the project modules it imports; `fastc test geo.shapes` a module by name.
- Each test runs in its own process, in a debug build (AddressSanitizer, UBSan, leak tracker) unless `--release`.
- `--filter text`, `--timeout seconds` (default 10), `--verbose` (each test with its time, then the three slowest) and `--json`.
- Finding no tests is a failure.
- Tests may live in their own file: `books_test.fc` importing `books.{routes, errors, Book}`, with no `main`.

## Testing HTTP routes

Call `handle(routes(), state, errors, Request(…))` in a test: one request through the route table, no socket or server. Decode the body into the record it should be and compare with `==`. See [HTTP servers and route tests](../guides/http.html#route-tests).
