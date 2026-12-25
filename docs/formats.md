# Tooling output formats

The JSON documents fastc's tools print that weren't written down
anywhere but in code (ADR 0070 section 2). ADR 0065 section 4 governs
them: a version never changes incompatibly. Adding a key is
compatible; removing or retyping one, or changing what a value means,
is a new version. Each is listed under `formats` in
`docs/capabilities-v1.json`, with the files that write it. All of them
are experimental, as the commands printing them are.

Every document is one JSON object on one line, with a `"schema"` key
naming its format. Except for `fastc.resources.v1`, which is printed
only on success, its `"status"` is one of:

- `"ok"`;
- `"source_error"`, the file didn't check;
- `"invocation_error"`, the arguments were wrong;
- `"io_error"`, the file couldn't be read.

The exit codes are those of `check --json-v1` (`diagnostics.exit_codes`
in the capabilities file: 0, 1, 2 and 3).

## `fastc.symbols.v1`: `fastc symbols FILE --json`

Written by `crates/cli/src/symbols_cli.rs`, for a file that checks. A
file that imports or exports modules gives its own declarations, checked
with the modules it imports (from the project's root, as `fastc check`
reads them); a file without either lists the types every program has
(`InvalidUtf8`) too.

Given a folder or a `fastc.toml` (experimental, docs/next-batches.md
6.9, `crates/cli/src/symbols_project.rs`), the response is the project:

- `schema`, `status` (`"ok"`, or `"source_error"` when a module doesn't
  check), `project`, the folder as given;
- `modules`: one object per `.fc` file under the folder (sorted by path;
  hidden folders, `target` and links skipped; at most 4,096 files and 32
  folders deep, else `FC_SYMBOLS_PROJECT_TOO_LARGE`), for each module that
  checks: `module`, its module path (`shop.cart`), `file`, relative with
  `/`, `revision`, and the members below (`functions`, `types`,
  `constants`, `predicates`, `tests`), each module listing only its own
  declarations (no `InvalidUtf8`);
- with `source_error`, `diagnostics`, each diagnostic once, though several
  modules import the module it is in.

`--locals` and `--name NAME` apply to every module; `--calls` and
`--related-types` refuse a project or a module file
(`FC_SYMBOLS_MODULES_UNSUPPORTED`).

- `revision`: `"fnv1a64:HEX:BYTES"`, a change detector over the exact
  bytes read. It is not a cryptographic hash and proves nothing about
  identity.
- `functions`: one object per function, each with:
  - `name`, `line`;
  - `parameters`: objects of `name`, `type`, and `borrow` and `mut`
    (booleans);
  - `return`, a type name (`"nothing"` for none);
  - `errors`, the error type's name or `null`;
  - for a generic function (ADR 0058), `type_parameters`: objects of
    `name` and `bounds`, the interfaces it requires (`Ordered` brings
    `Eq`). Its parameter and return types name them (`[T]`, `T?`), as
    declared; the copies made for each set of type arguments aren't
    listed, and `--locals` gives it none.
- `types`: objects of `name`, `sum` (boolean) and `variants`. Each
  variant has a `name` and `fields` (objects of `name` and `type`). A
  record is one variant of its own name. A generic type is listed once,
  as declared, its fields naming its type parameters.
- `constants` (experimental, ADR 0116): objects of `name`, `line`,
  `type` (`int`, `float`, `bool`, `str` or `decimal[P, S]`) and `value`,
  the value computed when compiling as a JSON number, boolean or string;
  a decimal is a string with its exact digits (ADR 0086).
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
  - `FC_SYMBOLS_MODULES_UNSUPPORTED`, for `--calls` or `--related-types`
    on a project or a file that imports or exports modules (before
    2026-12-19, for any such file);
  - `FC_SYMBOLS_PROJECT_TOO_LARGE`, for a project past the bounds above.

  A file that doesn't check has `diagnostics`, as in `check --json-v1`.

## `fastc.docs.v1`: `fastc docs RECEIVER --json`

Written by `crates/cli/src/docs_cli.rs`.

- With `"status":"ok"`: `receiver`, and `methods`, the sorted names of
  the receiver's built-in methods.
- With `"status":"invocation_error"`: `receivers`, the names it
  accepts, and `modules`, the std modules `fastc docs std.NAME` can
  describe.

## `fastc.docs.signatures.v1`: `fastc docs RECEIVER --json --signatures`

- `receiver`. `array` stands for an array of any element type, written
  `T` in the signatures, with what a method needs of `T` in
  `constraints`.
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

## `fastc.resources.v1`: `fastc explain resources FILE --json`

Written by `crates/cli/src/explain_resources.rs` and
`explain_resources/execution.rs` (ADR 0067; checked by
`crates/cli/tests/ownership_facts.rs`). It is printed only when the
file checks, with exit 0; otherwise the diagnostics are printed as
text, as by `fastc check`, with exit 1, and wrong arguments print the
usage with exit 2. It has no `status` key.

- `experimental`: `true`, as the command is.
- `file`: the path as given.
- `functions`: the program's own functions, in order, each with:
  - `name` and `line`;
  - `analysis`: `"complete"`, or `{"pessimistic": REASON}` when the
    facts gave up, so nothing is marked removable;
  - `params`: the parameters that hold a value needing release, objects
    of `name`, `mode` (`"read"` or `"kept"`), `mutated`, `invalidated`,
    `borrow` and `mut` (booleans);
  - `operations`: objects of `line`, `kind`, `call` (the generated C
    call it stands for), `binding` (the name, or `null` for a
    temporary), `reason` (the text `fastc explain resources` prints)
    and `removable` (`"O2"`, `"O3"`, `"RI1"`, `"O4"` or `null`).
    `kind` is one of `"retain"`, `"release"`, `"create"`,
    `"copy-if-shared"`, `"no snapshot"`, `"move"`, `"fused"`,
    `"reuse"`, `"stage"`, `"region"`, `"copy"`, `"block alloc"` and
    `"block free"`;
  - `execution`, only for a function compiled to a resumable frame
    (ADR 0107): `class` (`"resumable"`), `chain` (the declared names
    from the function to the one that sleeps; empty under the research
    control that lowers every function) and `frame_bytes` (the frame's
    size in bytes, or `null` when it couldn't be measured).
