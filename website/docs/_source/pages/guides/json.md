---
title: Working with JSON
description: Encode and decode any data type, JSON views with renamed keys, checked decoding, and JSON in tests.
status: std:json, views
---
## encode and decode

@example std/json.fc run

- `encode` and `decode` work for any data type: numbers, `bool`, `str`, `[byte]` (base64), and arrays, optionals, tuples, records, sum types and `{str: T}` maps of those.
- `decode` takes its type from where the result goes (`back: Todo = …`, or `decode[Todo](text)`); without one, it's an error.
- Records are objects by field name. Absent optional fields are `none`, absent fields with defaults take them, and unknown keys are ignored (unless `deny_unknown`).
- A variant without fields is its name; one with fields is an object with `"type"`.
- `encode` needs `?` only for a type holding a float (NaN has no JSON form).
- Errors are `JsonError(at, message)`, `at` a byte offset.
- Generic functions take `[T: Data]` (or `Encode`, `Decode`).
- Write JSON literals as raw strings: `decode("""{"id": 2}""")`.

## Shaping the JSON: views

@example clauses/views.fc run

See [JSON views](../language/type-clauses.html#views) for every `json(…)` option, and field rules (`visible:`, `writable:`) for what each viewer may see or set.

## Refusing bad values

@example guides/json_check.fc run

A `sealed` type with `json(check: valid)` runs its module's check on every decode, so an invalid value never exists. `-> Refusal?` names the field, which a form's error then shows. `encode_only(value, names)` writes only the named keys, as `json(200, v, only: fields)` does in a handler.

## JSON in HTTP

`json(201, todo)` encodes a response; a handler's typed body parameter, or `input: NewTodo = r.json()?`, decodes a request. Beside std.http, import `std.json.{encode, decode}` rather than the module: `json` would clash with std.http's function.

## Testing JSON

Decode it into the type it should be and compare values, not text: records, arrays and optionals compare with `==` field by field, and a failing `assert` shows both sides.
