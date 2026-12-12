# ADR 0055 — Positional patterns, defaults, named arguments, methods and `with`

- **Status:** Proposed 2026-12-12.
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

- In a variant pattern, a bare name that is one of the variant's field
  names binds that field, as today (`Rect(h, w)` binds `h` to `h`). When
  any bare name is not a field name, the pattern is **positional**: its
  names bind the fields in order, and it lists every field, with `_` for
  one it ignores.
- A positional name that is the name of another field is an error, so a
  swap is never silent: ``error: `w` is `Rect`'s first field, not its
  second; write `Rect(w: …, h: …)` ``.
- Named entries (`w: width`) can't be mixed with positional ones, as in
  constructors.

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
3. an exported function `f` of the module that defines `x`'s type,
   whose first parameter takes that type, **whether or not it is
   imported**;
4. a function `f` visible here, called as `f(x, a)`, as today.

- So `import std.sqlite.{open}` is enough for `db.query(…)`, `db.run(…)`
  and `db.last_id()`.
- When steps 3 and 4 both find a function, it's an error naming both,
  rather than one silently winning: call it as `f(x, a)` or `m.f(x, a)`.
  No program in the repository has such a clash.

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

## Rejected alternatives

- **Always positional patterns.** Breaks `Rect(h, w)`, which binds by
  name today, and silently swaps fields in existing code.
- **Methods only when imported by name.** The type already says which
  module it belongs to; requiring imports for each method is the
  ceremony this ADR removes.
- **`{ ...todo, done: true }` spread syntax.** Reads as a map and needs
  braces fastc uses for blocks and maps.
