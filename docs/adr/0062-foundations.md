# ADR 0062: Foundations before libraries

- **Status:** Proposed 2026-12-13.
- **Date:** 2026-12-13

## Context

ADRs 0056 to 0061 built a web stack quickly, and each step taught the
compiler about one library by name:

- `Secret` is recognised by name in the checker
  (`crates/check/src/extern_fn.rs` `is_secret_type`, `record.rs`), so
  another type that mustn't be sent or printed needs another exception.
- `viewer:` calls are redirected by function name (`viewer.rs`'s
  `WRITERS`), and route handlers, guards and `allow` are found through
  std.http's names (`http_fn`, eleven call sites).
- `fastc docs --openapi` builds the program and runs it with
  `FASTC_OPENAPI=1` so that `serve` prints the document: anything before
  `serve` runs too, opening databases, reading secrets, migrating.
- OpenAPI's version is the literal `"3.1.0"` in `std/http.fc`, and the
  other formats fastc speaks have their versions in comments or nowhere.
- A check that std.sqlite's SQL is constant text, written after ADR 0061
  and set aside, named `exec`, `run` and `query`. It worked: it caught
  interpolated SQL, SQL built and passed through helpers, and SQL
  functions passed as values. But `std.postgres`, process commands or
  templates would each need it again.
- Anyone can construct any type, so a handler taking a `Viewer` proves a
  guard ran only by convention (ADR 0061, Hardening).

Each of these works and is tested. Together they mean every new library
costs compiler changes, and every security rule lives in one module's
special case. PostgreSQL, field encryption, masking and secret providers,
all proposed in reviews, would multiply that.

## Decision

Before another library or security feature, five general mechanisms,
each replacing special cases that exist today. Libraries are then
written on them, in fastc, and the compiler stops knowing their names.

### 1. Construction kept to the defining module

A type can be exported with its constructor, its fields or both kept to
its module. Outside, it can be named, passed, and read through the
functions the module exports, but not built or taken apart. This is
what makes a `Viewer` mean a guard ran, an `Email` mean it was checked,
a `Money` mean its currency was, and a `SigningKey` mean it has 32
bytes. Syntax and the exact rules (spreading, `with`, patterns, JSON
decoding) are this ADR's first slice to settle.

### 2. What a type may do, declared on the type

A type declares what it refuses: being data (sent, decoded, stored),
printed, compared with `==` or hashed. `Secret[T]` becomes ordinary
std.auth code declaring that it refuses all four; the checker loses its
name. The same declaration serves keys, credentials and any later
`Masked` or `Encrypted` type, and a type holding a refusing type
inherits the refusal, as a record holding a `Secret` does now.

### 3. Parameters that take constant text

A `str` parameter can require constant text: a literal, an immutable
local holding one, a choice between such, or a parameter of the calling
function that requires it too, so helpers are checked at their callers.
A function with such a parameter can't be a function value, and route
handlers' and guards' `str` parameters, which come from the request,
never count as constant. One explicit, searchable function per library
turns built text into constant text (std.sqlite's `unchecked`). std.sqlite
uses it first, from the set-aside check; a later `std.postgres`, process
commands and regex patterns get it by declaring it.

### 4. Descriptions from the compiler, not from running the program

The checker already sees route tables (`route_clash.rs` reads them to
find clashes). A table built from constant expressions is described
from that: `fastc docs --openapi` stops running the program, and needs
no database or secret. A table the compiler can't follow is an error
for `docs` naming where, not a silent run. The document is built from
one model of routes, parameters, bodies, results, security and field
rules.

### 5. Every external format has a version, in one place

Each format fastc reads or writes names its version where it's
implemented and in `capabilities-v1.json`: OpenAPI and its JSON Schema
dialect, HTTP (RFC 9110, 9112), problem details (RFC 9457), cookies,
PHC strings with Argon2 `v=19`, JSON (RFC 8259). For OpenAPI, the model
of section 4 is written by one writer per supported version, chosen by
`fastc docs --openapi 3.1` with a stated default; supporting 3.2 adds a
writer and its golden, not a rewrite. The same rule covers fastc's own
contracts: `capabilities-v1.json`, the JSON diagnostics and the package
lock already carry versions, and a change to any of them follows
ADR 0043.

## Order of implementation

1. Construction kept to the module (section 1), then `Viewer` in the
   docs and goldens built that way.
2. Declared refusals (section 2), with `Secret` moved onto them and the
   name checks removed.
3. Constant-text parameters (section 3), with std.sqlite's SQL.
4. OpenAPI from compiler metadata, versioned writers (sections 4, 5).
5. Versions recorded for the other formats (section 5).

Each slice removes the special case it replaces in the same change, and
keeps the goldens of the behaviour it moves passing unchanged.

## Not in this ADR

PostgreSQL, field encryption, masking, secret providers, capability
types for permissions, crypto providers and resource budgets wait for
these. Each will be an ADR built on them, not a new compiler exception.

## Consequences

- A library can enforce what std.auth and std.sqlite enforce without
  changing the compiler.
- Fewer places know std's names; the checker shrinks where special
  cases are replaced.
- `fastc docs --openapi` becomes safe to run in CI with no secrets.
- Breaking for programs that construct identity types outside their
  module once they opt in; nothing changes for types that don't.

## Rejected alternatives

- **Keep adding special cases.** Fastest per feature, and the reason
  for this ADR.
- **Annotations read by the compiler on any declaration.** A general
  attribute system is larger than these five needs and harder to keep
  checked; each mechanism here is a small, specific rule.
