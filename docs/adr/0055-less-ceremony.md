# ADR 0055 — Positional patterns, defaults, named arguments, methods and `with`

- **Status:** Accepted 2026-12-12.
- **Date:** 2026-12-12
- **Builds on:** ADR 0040 (record shorthand), ADR 0041 (modules),
  `docs/design.md` §4 (methods, named arguments).

## Context

Rewriting `examples/applications/todo_server.fc` showed five places where
a program says more than it means:

| Today | Wanted |
|---|---|
| `(Int(v: id), Text(v: title))`: patterns bind by field name only | `(Int(id), Text(title))` |
| `Response(status: 204, headers: [], body: [])` | `Response(status: 204)` |
| `greet("ada", greeting: "hi")` is refused: "takes its arguments by position" | allowed |
| `import std.sqlite` then `db.last_id()`: "Db has no method `last_id`" | allowed: `last_id` is `Db`'s module's |
| `Todo(id: t.id, title: t.title, done: true)` to change one field | `t with (done: true)` |

Each is small; together they're most of the noise in an application.

## Decision

### 1. Positional patterns

```fastc
match row {
    (Int(id), Text(title), Int(done)) => Todo(id, title, done != 0)
    _ => fail BadRow
}
```

One rule, amended 2026-12-12 after review (the first version bound a
bare name by field name when it was one, and by position otherwise):

- **A bare entry matches by position.** `Int(id)`, `Rect(w, h)`,
  `Pair(_, Some(x))`: each entry matches the field in its place, and a
  positional pattern lists every field, with `_` for one it ignores.
- **Naming a field always uses a colon**: `Rect(w: width)` matches `w`
  against `width`, and `Rect(w:)` binds `w` to its own name. A pattern by
  name may list only some fields, as before.
- The two can't be mixed, as in constructors.
- Code written for the old rule never changes meaning silently. A
  pattern listing every field in order (`Circle(r)`, `Rect(w, h)`) means
  the same. A reordered one (`Rect(h, w)`) is an error, since a
  positional name that is another field's name is refused: ``error: `h`
  is `Rect`'s second field, not its first``. A partial one (`Pen(width)`)
  is an error asking for all fields or `Pen(width:)`. The repository had
  three such patterns, all in goldens, now written with colons.

### 2. Defaults for fields and parameters

```fastc
type Response(status: int, headers: [(str, str)] = [], body: [byte] = [])

fn serve(app: App, port: int = 8080, workers: int = 0) fails NetError { … }

ok = Response(status: 204)
serve(app)
serve(app, workers: 4)
```

- `name: T = value` gives a field or parameter a default. Fields and
  parameters with defaults come after those without.
- The default is evaluated at each construction or call, in the callee's
  module. It may use literals, constructors, constants and functions, not
  other parameters or fields. Values never alias, so a default `[]` is a
  new array every time.
- Defaults aren't part of a function's type: as a value, `serve` is
  `fn(App, int, int) -> () fails NetError`.

### 3. Named arguments

```fastc
greet("ada", greeting: "hi")
serve(app, workers: 4)
```

- Any function's arguments may be named by its parameter names, after
  the positional ones, in any order, as constructors already allow. A
  parameter is given once; one without a default must be given.
- Calls through function values take arguments by position: a function
  type has no parameter names.
- Parameter names become part of an exported function's API. ADR 0053's
  `fastc publish` treats renaming one as a breaking change.

### 4. Methods come from the type's module

`x.f(a)` resolves in this order, as `docs/design.md` §4 planned:

1. a builtin method of `x`'s type (`xs.count()`);
2. a function-valued field of `x` (`r.handler(x)`);
3. an exported function `f` of a module that defines `x`'s type, or a
   type named inside it, whose first parameter takes exactly `x`'s type,
   **whether or not it is imported**. `[Route]`, `Route?`, `{str: Route}`
   and `(Route, int)` all reach `Route`'s module, so
   `[get(…), post(…)].through(guard)` works with only `get` and `post`
   imported (widened 2026-12-12, during implementation);
4. a function `f` visible here, called as `f(x, a)`, as today.

Since ADR 0058 section 4a, one module can declare several functions
named `f` for different first-parameter types; steps 3 and 4 then take
the one whose first parameter takes `x`.

- So `import std.sqlite.{open}` is enough for `db.query(…)`, `db.run(…)`
  and `db.last_id()`.
- When steps 3 and 4 both find a function, it's an error naming both,
  rather than one silently winning: call it as `f(x, a)` or `m.f(x, a)`.
  No program in the repository has such a clash. Two modules both
  offering `f` for one type (`(A, B)` with `A` and `B` from different
  modules) is an error too.
- Error messages suggest these functions alongside builtin methods: `Db
  has: .exec(), .last_id(), .query(), .run()`.

### 5. `with`: a copy with fields changed

```fastc
done = todo with (done: true)
moved = p with (x: p.x + 1, y: 0)
```

- `value with (field: v, …)` is a copy of a record with the named fields
  replaced. Fields are named, each at most once, and must exist.
- For a sum type, `with` applies to one variant's fields, so the value's
  variant must be known: use it inside the `match` arm that found it.
- `with` is a word only after an expression and before `(`; it stays a
  name elsewhere. It binds like a method call: `a with (x: 1).x` is
  `(a with (x: 1)).x`.

## Consequences

- The todo server loses its `match` per column, its empty `headers: []`
  and `body: []`, and its imports by name for every database function.
- Named arguments and defaults change how calls are checked, and every
  surface that shows signatures learns defaults: the checker, `fastc
  symbols`, `fastc docs`, the language server's hovers, the agent guide.
- Step 3 of method lookup lets a type's module grow without its users
  importing each new function; step 3 versus step 4 clashes are errors,
  so adding an export can break a caller, which ADR 0053's API check
  reports as a minor-version risk.

Exit checks:

- goldens for each section, in debug and release; positional patterns
  in `match`, `for` and `(a, b) =` destructuring; defaults evaluated per
  call; named arguments in any order; methods from an unimported type
  module; `with` on records and in a `match` arm;
- error goldens: a positional swap, a positional pattern missing a
  field, mixed named and positional entries, a default before a required
  parameter, a default using a parameter, a parameter given twice, a
  missing required parameter, a method found twice, `with` on a sum of
  unknown variant, `with` naming a missing field;
- `std.http`'s `Response` gets defaults; `todo_server.fc` uses all five.

## Implementation status

Implemented 2026-12-12, experimental (`docs/capabilities-v1.json`).
The exit check "`todo_server.fc` uses all five" was not met at first:
the example had no `with`, named function arguments or positional record
patterns.

**Revised by ADR 0070 (2026-12-15):**

- **The joint check is met.** `todo_server.fc` uses:
  - defaults (`Response(status: 204)`);
  - named arguments (`change(db, id:, statement: …)`);
  - methods from a type's module (`db.last_id()`, `db.exec(…)`);
  - a positional pattern (`Constraint(message)`);
  - `with`, which adds the `Location` header to a 201.

  `crates/cli/tests/std_http.rs` checks that header.
- **New goldens:** `ceremony_bounds.fc` (a default evaluated on each
  call that leaves it out; `with` inside the `match` arm that found the
  value) and `err_ceremony_bounds.fc` (a default reading another
  parameter; a method found both in the type's module and in scope).
- **Positional construction is accepted here** (`positional_records`),
  having been implemented without an ADR. Its exit checks, all met:
  - every field without a default in declaration order, with defaults
    filling the rest, in records and variants (`positional_bounds.fc`,
    `record_constructor_contract.fc`);
  - too few fields, too many, a wrong type, and positional fields mixed
    with named ones or a spread, each refused at its line
    (`err_positional.fc`);
  - left-to-right evaluation (`evaluation_order.fc`).
- **Positional patterns in `for` and in `(a, b) =` aren't
  implemented,** despite this ADR's exit checks. A record pattern there
  is refused as one "that might not match", and
  `Todo(id, title, _) = t` isn't accepted as a destructuring.
  `positional_patterns` stays experimental until they are, or until a
  revision removes them. (Implemented by the revision of 2026-12-18
  below.)



- Positional patterns with the one rule of section 1; field defaults in
  named and positional construction; parameter defaults; named arguments
  for functions declared with `fn`, by direct call, through a module
  (`m.f(x: 1)`) and as methods; `with`; methods from a type's module as
  widened in section 4.
- Each default is compiled as a hidden function of no arguments in the
  declaring module (`__default_{owner}__{index}`), so it is resolved
  there and can't read other parameters. Tooling hides these functions.
- Reordered named arguments are bound in written order before the call,
  except function-typed ones, which have no effects and are passed in
  place so the call is still specialized.
- Goldens: `ceremony`, `methods_from_module`, `err_ceremony`,
  `err_default_order`; `err_match` now expects `write `_` in its place`
  for an unused positional binding.

**Revised by ADR 0113 (2026-12-18, ADR 0070 batch 4):**

- **Section 4, methods from a type's module, is Preview**
  (`methods_from_type_module`). Its checks, all met:
  - methods from an unimported type module through `[Route]`,
    `Route?` and `(Route, int)`, with a named argument
    (`methods_from_module.fc`);
  - steps 3 and 4 finding different functions refused
    (`err_ceremony_bounds.fc`); a private function of the type's
    module is no method (`err_methods_from_module.fc`).
  - The clash between two modules offering `f` for one type, such as
    `(A, B)`, can't arise while cycles are refused: each module would
    have to import the other.
- **Named arguments through a module** (`m.f(x: 1)`), promised above,
  have goldens: `modules_named_args.fc` (any order, defaults from the
  declaring module evaluated after the written arguments, a default
  calling a private function) and `err_modules_named_args.fc`.
## Revision, 2026-12-18: positional patterns in `for` and `=`

The owner chose to implement the two missing positions rather than
remove them. Section 1's rule is unchanged; this revision says what a
record pattern means outside `match`.

```fastc
for Point(x, y) in points { … }
for (i, Point(x:)) in points.enumerate() { … }
for (name, Point(x, _)) in corners { … }        # a map's pairs
Point(x, y) = p
Line(from:, to: Point(_, top)) = line
(Point(x, _), label) = (p, "a")
mut Point(x, y) = p
```

- **Where.** A record pattern unpacks wherever a tuple pattern does: a
  `for` loop's variable (alone, inside `.enumerate()`'s pair or a map's
  pair), the left of `=`, `mut … =`, and so a test's cases (ADR 0093
  binds them as a `for` does). It nests in tuples and records, and
  tuples nest in it. By position or by name, under section 1's rule,
  with section 1's refusals (a count that isn't the record's, a name
  that is another field's, the two forms mixed, a field that doesn't
  exist or is listed twice). Lambda parameters and std.sqlite's `rows`
  loop, which binds each row to one name, are not changed.
- **It must always match.** Outside `match`, only a record type's own
  pattern is accepted, with only names, `_`, tuples and record patterns
  inside. A variant of a sum is refused, even with one variant: ``error:
  `Circle` is one variant of Shape, so this pattern might not match``,
  help "use `match` to test which variant it is". A literal or range
  inside is "this pattern might not match", whose help now reads "only
  names, `_`, tuples and records of them can be unpacked here; use
  `match` to test a value". Another record's pattern, or one against a
  value that isn't a record, is "`Size` is a record, but this is
  Point", as in `match`; an opaque record is refused outside its module
  as in `match` (`tests/golden/err_sealed.fc`).
- **Syntax.** `for` already parsed any pattern. On the left of `=`, a
  call of a capitalized name, `Point(…)`, with at least one argument, no
  type arguments and no spread, whose arguments are names, `_`, tuples
  and such calls (`field: pattern` and `field:` by name), is read as the
  pattern it is written as; `mut` followed by such a call declares. A
  constructor call that isn't one is ``can't unpack into this``, help
  "a record pattern lists names, `_`, or tuples and records of them:
  `Point(x, _) = p`; `match` tests a value"; `Point(x, y) += p` is
  "can't assign to this", as before. A place inside a record pattern is
  refused: `(Point(a, b), xs[0]) = …` is "can't unpack into this", and
  `mut Point(xs[0], b) = …` is ``"`mut` declares names; `xs[0]` isn't
  one"``. No new token or word.
- **Names.** In `for` every name is new, as for tuples (ADR 0102 section
  5). In the statement form each name follows ADR 0102's rule: a new
  name is declared, an existing `mut` name assigned, an immutable one
  refused (`` `done` is immutable ``); `mut Point(x, y) = …` declares
  every name mutable and refuses an existing one. A name twice is
  `` `a` is assigned twice in one statement ``.
- **Evaluation.** As ADR 0102 section 2: the right side is evaluated
  once (a written-out tuple part by part, left to right), then the
  names are bound or assigned left to right, so `Point(a, b) =
  Point(b, a)` swaps. A `for`'s iterable is evaluated once.
- **Ownership.** Lowered to existing statements, as tuples are: the
  value is held in a hidden local and each name is `let name =
  held.field`, so a field is shared (retained), not copied, and every
  name and the held value are released at the end of their scopes, on
  every path out of a loop (`break`, `continue`, `return`). Regions and
  the O1–O4 facts see ordinary statements; no C emitter or runtime
  change. `fastc explain resources` shows it
  (`tests/ownership/record_patterns.fc`: no copies).

### Implementation

- Parser: `crates/syntax/src/parser/stmt.rs` reads the left side as a
  pattern (`destructure_pat`, `record_call`); the Fastc parser
  (`compiler/syntax/parser.fc`) does the same, checked by
  `tests/self-host/parser/positional_patterns.frag`.
- Checker: `matching.rs`'s `record_entries` resolves a record or
  variant pattern's entries for `match` and for `unpack.rs`, which
  binds them in `for` and declaring `=`; `tuple_assign.rs` gains a
  record target, resolved when the value's type is known, for `=` with
  existing names. The self-hosted checker (`compiler/check/bodies.fc`)
  ports both, checked by `scripts/self-host-bodies.sh` over every Fastc
  source and `tests/self-host/bodies/record_patterns.fc`.
- Not affected: the formatter works on tokens (checked by
  `crates/syntax/tests/fmt_constructs.rs`
  `record_patterns_in_for_and_assignment`); the VS Code grammar (no new
  token or word); `fastc symbols --locals` lists the names as it lists
  a tuple's; `fastc docs` (no API); the C emitter and runtime.

### Exit checks, each met

- Positive, in debug and release: `tests/golden/positional_patterns.fc`
  (`for`, `.enumerate()`, a map's pairs, `=`, nested records, records in
  tuples, `_`, entries by name, fields with defaults, a generic record,
  `mut`, an existing `mut` name assigned); `match` as before
  (`ceremony.fc`).
- Negative: `tests/golden/err_positional_patterns.fc` (a count that
  isn't the record's, a swapped name, a literal, the forms mixed, sum
  variants in `for` and `=`, a missing field, another record, a value
  that isn't a record, a name twice, an immutable name, `mut` over an
  existing name, a shadowed loop name) and
  `err_positional_patterns_syntax.fc` (`+=`, a place, a literal, a
  place after `mut`, a spread).
- Boundary: `tests/golden/positional_patterns_bounds.fc` (the value
  evaluated once, parts left to right, the iterable once; a swap
  through a record; strings, arrays and maps in records, nested, in
  loops left by `break`, `continue` and `return`, under the debug
  build's leak tracker; a region; an empty array; one field; `byte`
  fields); `tests/ownership/record_patterns.fc` with `.facts` and
  `.resources`.
- The documents: `docs/language-spec.md`, `docs/agent-quickstart.md`
  (an example and the refusal of a sum variant), `docs/design.md` §5,
  `docs/feature-matrix.md`.

With section 1's `match` goldens and the joint check met by ADR 0070,
every exit check of this ADR for positional patterns is met, so
`positional_patterns` is eligible for Preview. It was promoted to
Preview with ADR 0070's batch 4 (amendment of 2026-12-18).

## Rejected alternatives

- **A bare name binding by name when it is a field name** (this ADR's
  first version). Two readings of the same syntax, chosen by spelling;
  the review that rejected it was right that one rule is easier to read
  and to teach.
- **Methods only when imported by name.** The type already says which
  module it belongs to; requiring imports for each method is the
  ceremony this ADR removes.
- **`{ ...todo, done: true }` spread syntax.** Reads as a map and needs
  braces fastc uses for blocks and maps.
