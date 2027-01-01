---
title: Records
description: Record types, named and positional construction, defaults, with, field shorthand, equality and methods.
status: named_records, positional_records, defaults_and_named_arguments, record_with, named_record_argument_shorthand, methods_from_type_module
---
A record is a type with named fields, declared with `type`:

@example records/basics.fc run

## Construction

- **Named**: `Point(x: 1, y: 2)`, in any order.
- **Positional**: `Point(1, 2)` lists every field without a default, in declaration order (Preview). Too few or too many fields, or mixing positional with named fields, is refused.
- **Defaults**: a field may have `= value`; fields with defaults come last, and a construction that leaves them out takes the default.
- **Shorthand**: `Todo(id:, title:)` means `Todo(id: id, title: title)`; the locals must exist and have the fields' types.
- **Spread**: `T(...value, field: …)` fills the fields not written from `value`, which may be a record of another type: see [JSON views](type-clauses.html#views).

## Changing a record

Records are values. `t with (done: true)` is a copy with some fields changed (Preview). A `mut` binding's fields can be assigned, `m.x = 10`, and that changes only `m`: copies made earlier keep their values.

## Equality and printing

Records compare field by field with `==` and `!=`, and print as `Point(x: 1, y: 2)`. There is no `<` on records. A record holding a function value can't be compared. A field holding a `Secret` prints as `Secret(…)`.

## Methods

@example records/methods.fc run

There are no methods inside types. `x.f(a)` calls `f(x, a)` when `f`'s first parameter has `x`'s type. That covers functions visible where the call is, plus the exported functions of the module that declares `x`'s type (or a type inside it, `[Route]`, `Route?`), without importing them (Preview). Builtin methods come first; two candidates are an error.

## Unpacking a record

A record pattern unpacks in `=` and `for`, as a tuple pattern does:

- `Point(x, y) = p` takes every field by position; `Point(x:) = p` some fields by name.
- `for Point(x, y) in points { … }` and `for (i, Point(x:)) in points.enumerate() { … }`.

See [Sum types and match](sum-types.html#patterns) for every pattern form.

## Clauses after the fields

A record may end with clauses that change what can be done with it:

| Clause | Effect |
|---|---|
| `sealed` | only its own module builds one |
| `opaque` | its fields aren't read outside its module, and it prints as `T(…)` |
| `literal` | a string literal makes one where it's expected |
| `without(Eq, Show, …)` | gives up built-in abilities |
| `json(…)` | its JSON keys and options |
| `table NAME` | binds it to a database table |
| `layout(c)`, `layout(packed)` | fixes its bytes |

See [Sealed, opaque and JSON views](type-clauses.html), [SQL](sql.html#table-records) and [Layouts](systems.html#record-layouts).
