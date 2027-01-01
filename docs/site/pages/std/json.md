Turn your own records, sum types, arrays and maps into JSON and back, with types checked by the compiler. There are no JSON trees to walk by hand: `decode` reads text straight into the type you name, and fails with a `JsonError` that says where the text stopped fitting.

- `encode(value)` writes any `Data` value; `decode[T](text)` reads one.
- `decode_form` reads an HTML form or query string into a record the same way.
- A type marked `without(Data)` (such as `Secret`) can't be encoded by mistake.

More in the [JSON guide](../guides/json.html).
