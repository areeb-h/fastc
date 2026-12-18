# Tooling output formats

The JSON documents fastc's tools print that weren't written down
anywhere but in code (ADR 0070 section 2). ADR 0065 section 4 governs
them: a version never changes incompatibly. Adding a key is
compatible; removing or retyping one, or changing what a value means,
is a new version. Each is listed under `formats` in
`docs/capabilities-v1.json`, with the files that write it. All of them
are experimental, as the commands printing them are.

Every document is one JSON object on one line, with a `"schema"` key
naming its format. Its `"status"` is one of:

- `"ok"`;
- `"source_error"`, the file didn't check;
- `"invocation_error"`, the arguments were wrong;
- `"io_error"`, the file couldn't be read.

The exit codes are those of `check --json-v1` (`diagnostics.exit_codes`
in the capabilities file: 0, 1, 2 and 3).

## `fastc.symbols.v1`: `fastc symbols FILE --json`

Written by `crates/cli/src/symbols_cli.rs`, for a standalone file that
checks.

- `revision`: `"fnv1a64:HEX:BYTES"`, a change detector over the exact
  bytes read. It is not a cryptographic hash and proves nothing about
  identity.
- `functions`: one object per function, each with:
  - `name`, `line`;
  - `parameters`: objects of `name`, `type`, and `borrow` and `mut`
    (booleans);
  - `return`, a type name (`"nothing"` for none);
  - `errors`, the error type's name or `null`.
- `types`: objects of `name`, `sum` (boolean) and `variants`. Each
  variant has a `name` and `fields` (objects of `name` and `type`). A
  record is one variant of its own name.
- `tests`: objects of `name`, `line`, `panics`, the message a
  `panics` test expects, or `null`, `cases`, how many cases a test
  with cases has (ADR 0093 T3), or `null`, and `params`, a property's
  parameters as objects of `name` and `type` (the type as written, ADR
  0101), or `null`.
- With `--locals`, each function also has `locals`: objects of:
  - `id`, an index within the function, not stable across edits;
  - `name` and `type`;
  - `kind`: `"parameter"`, `"variable"` or `"loop"`;
  - `mutable`;
  - `region`, the innermost region's name or `null`.
- `--name NAME` keeps only the declarations of that name. Adding
  `--related-types` keeps the types they mention as well.
- `--calls`, after `--name`, adds `calls`: the functions reachable from
  the one named, as objects of:
  - `id`, `name`, `instance` (the generic copy), `parameters`, `return`
    and `errors`;
  - `direct`: the ids it calls;
  - `foreign`: the C functions it calls, by name;
  - `indirect`: whether it calls through a function value.
- `--budget BYTES` refuses a response of that many bytes or more. It
  prints `error: semantic context exceeds byte budget` on stderr, not
  JSON, and exits 2.
- Errors carry an `error_code`:
  - `FC_INVALID_SYMBOLS_ARGUMENTS`;
  - `FC_SOURCE_READ_FAILED`;
  - `FC_SYMBOLS_MODULES_UNSUPPORTED`, for a file that imports or
    exports modules.

  A file that doesn't check has `diagnostics`, as in `check --json-v1`.

## `fastc.docs.v1`: `fastc docs RECEIVER --json`

Written by `crates/cli/src/docs_cli.rs`.

- With `"status":"ok"`: `receiver`, and `methods`, the sorted names of
  the receiver's built-in methods.
- With `"status":"invocation_error"`: `receivers`, the names it
  accepts, and `modules`, the std modules `fastc docs std.NAME` can
  describe.

## `fastc.docs.signatures.v1`: `fastc docs RECEIVER --json --signatures`

- `receiver`.
- `coverage`: what the list promises. `"registered_method_names"` means
  every method has a signature; the subsets for other receivers are
  named for what they cover.
- `methods`: objects of:
  - `name`;
  - `parameters`, as written in a declaration;
  - `returns`;
  - `mutable`: whether the method changes the receiver;
  - `constraints`, when a type parameter has one;
  - `example`, a call that checks.

## `fastc.docs.module.v1`: `fastc docs std.NAME --json`

- `module`.
- `stability`: its level in the capabilities file.
- `exports`: objects of:
  - `kind`: `"fn"`, `"type"` and so on;
  - `name`;
  - `signature`, as declared;
  - `doc`, the comment above the declaration.

  Overloads are listed one by one.

## `fastc.layout.v1`: `fastc explain layout FILE [Type] --json`

Written by `crates/cli/src/explain_resources/layout.rs` (ADR 0069).

- `types`: the file's records, in source order, or only the one named.
  Each has:
  - `name`;
  - `layout`: `"c"`, `"packed"` or `null` for the compiler's choice,
    which is no contract;
  - `size` and `align`, both `null` when a field has no fixed size;
  - `fields`: objects of `name`, `type`, `offset` and `size` (either may
    be `null`, as above).
- Padding isn't listed in JSON: it is the gap between one field's
  `offset + size` and the next field's `offset`, or the record's
  `size`.
