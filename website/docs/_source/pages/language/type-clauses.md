---
title: Sealed, opaque and JSON views
description: Clauses after a type's fields — sealed, opaque, literal, without — and JSON views with json(...), field rules and spreads.
status: sealed_and_opaque, literal_types, without_constraints, views, field_rules
---
Clauses after a record's fields change who can build it, read it, compare it or send it. They go after the fields, in this order: `sealed`, `opaque` or `literal`, `without(…)`, `json(…)`.

## sealed, opaque, literal and without

@example clauses/sealed.fc run

- **`sealed`** (Preview): outside its module (its file), the type isn't built, spread into, changed with `with` or field by field, or decoded from JSON, unless `json(check: valid)` names a check of its module (below). A handler taking a sealed `Viewer` knows its module's guard made it.
- **`opaque`** (Preview): outside its module its fields aren't read or matched, it isn't spread from or converted to or from JSON, and it prints as `T(…)`, in its own module too.
- **`sealed literal`** (Preview): where the type is expected, a string literal without `{…}` holes makes one, in any module. A `str` value or a string with holes is refused, so text built at run time goes through a function of its module. std.sql's `Sql` is one.
- **`without(…)`** (Preview) gives up `Encode`, `Decode`, `Data`, `Eq`, `Hash`, `Log` or `Show`, and so does every type holding it.

## Views

@status views

@example clauses/views.fc run

A **view** is a record listing what an API sends (experimental). `T(...value, field: …)` builds one from a record of another type: each field not written comes from `value`'s field of the same name and type, and the rest is left behind.

`json(…)` after the fields (it may start on the next line, indented) takes:

| Option | Effect |
|---|---|
| `case: camel` | keys in camelCase (or `pascal`, `kebab`) |
| `rename: [title: "name"]` | one key renamed |
| `skip: [field]` | never written; decoding uses its default |
| `omit_none` | `none` fields left out |
| `deny_unknown` | decoding refuses other keys |
| `check: valid` | decoding runs `fn valid(v: T) -> str?` (or `-> Refusal?`) and refuses a value it rejects |

## Field rules

@status field_rules

Experimental (ADR 0061):

- `visible: [email: owner_or_admin]` names a function per field, `fn(v: Viewer) -> bool` or `fn(v: Viewer, u: UserView) -> bool`. Such a type is sent as `json(200, view, viewer: v)` or `encode(view, viewer: v)`; a refused field is left out. Spreading it into another type, `Row(...view)`, is refused when that type has no rule for the field; writing the field out, `email: view.email`, shows it on purpose.
- `writable: [role: admin]` on a request body's type answers 403 when the body sets `role` and the rule refuses the handler's state; outside a route, `decode(text, viewer: v)` fails with std.json's `NotWritable(field)`.

## Checked decoding

@example guides/json_check.fc run

See [Working with JSON](../guides/json.html) for the rules of `encode` and `decode`.
