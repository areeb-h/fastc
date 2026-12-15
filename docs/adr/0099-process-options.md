# ADR 0099: Command-line options as a record (`process.options`)

- **Status:** Accepted 2026-12-15; implemented, experimental
- **Date:** 2026-12-15
- **Builds on:** ADR 0074 (std.process), ADR 0056 and ADR 0061 (decoding
  data, `decode_form`), ADR 0043 (std modules)

## Context

std.process offers `args() -> [str]` and nothing else, so every program
that takes options writes its own loop: the `cli_options` recipe does,
and an app-writing session wrote another to accept both `--port 9000`
and `--port=9000` before handing the pairs to std.json's `decode_form`.
Each loop handles a different subset (`--name=value`, flags, `--`,
repeated options, positional arguments) and words its errors
differently, and none can know which options are flags without being
told.

`decode_form` already turns `(name, text)` pairs into a record:
it converts each text to its field's type, applies the record's
defaults and `check`s, makes a repeated name an array, and names the
field in its errors. What it can't do is split `argv` into pairs, since
whether `--verbose input.txt` gives `verbose` a value depends on
`verbose`'s type.

## Decision

std.process gains two functions:

```
type Options(port: int = 8080, db: str = "library.db", verbose: bool = false, tag: [str] = [], args: [str] = [])

opts: Options = process.options()?          # the program's own arguments
opts: Options = process.options_from(["--port=9000", "--verbose"])?   # for tests
```

`options[T: Decode]() -> T fails OptionError` reads `args()`;
`options_from[T: Decode](argv: [str]) -> T fails OptionError` reads the
list it is given, so tests never depend on the real `argv`.

### What an argument means

- **An option is `--name value` or `--name=value`.** `name` is the
  field's name, or its `json(rename …)` key, with `_` written `-`:
  field `max_workers` is `--max-workers`. Only that spelling is
  accepted.
- **A `bool` field is a flag:** `--verbose` alone sets it, and
  `--verbose=VALUE` says which, with the words `decode_form` accepts
  (`true`, `false`, `on`, `off`). A flag never takes
  the next argument, so `--verbose input.txt` leaves `input.txt` for the
  positional arguments.
- **An array field may be given more than once:** `--tag a --tag b` is
  `["a", "b"]`. Any other option given twice is refused.
- **`--` ends the options.** Everything after it is positional, even if
  it starts with `--`.
- **Positional arguments go to a field named `args` of type `[str]`.** A
  type without one refuses them. A lone `-` is positional (it often
  means standard input).
- **Short options aren't parsed:** `-v` is refused with a message
  pointing at the long form. `-5` and other arguments that read as
  negative numbers are values or positional arguments, not options.
- **Fields not given take their defaults.** A field without a default
  that isn't given is refused as missing. `check`s apply, as in any
  decoding.

### Errors

`OptionError(option: str, message: str)`: `option` is the option as
written on the command line (`--port`), or `""` for a positional
argument or the command line as a whole. Every case is refused rather
than guessed:

| Command line | `message` |
|---|---|
| `--prot 9000` | unknown option `--prot` |
| `--port 1 --port 2` | `--port` is given more than once |
| `--port` (last) | `--port` needs a value |
| `--port x` | expected an integer, found `x` |
| no `--user`, no default | missing `--user` |
| `-v` | short options aren't supported: write the long form, like `--name` |
| `extra` without `args` | unexpected argument `extra` |
| `--port=1` in a program whose `T` is `int` | options are read into a record type |

Errors from `decode_form` name the field by its option, not its key:
`option` is `--max-workers`, and the field's name in the message is
replaced by the option as written.

**A `Secret` field is refused at compile time.** `Secret` is declared
`without(Decode)`, so a record holding one isn't `Decode` and
`options` can't be called with it (`tests/golden/err_process_options`).
That is the right answer here, not a gap: a command line is visible to
other users of the machine (`ps`, `/proc/PID/cmdline`), so a secret
passed as an argument is already exposed before the program reads it.
Secrets come from the environment or a file. Errors may therefore quote
the text that didn't decode, as `decode_form`'s do. An unknown option is
named without its value (`--pasword=hunter2` reports `--pasword`).

### How it is built

std.process splits `argv` into pairs and hands them to `decode_form`, so
conversion, defaults, `check`s and arrays are std.json's, not a second
copy. To split correctly it needs, for `T`, each option's name and
whether it is a flag or an array. The compiler writes that list
(`option_fields`, beside `json_keys` and `refused_keys`) for each type
`options` is used with: the record's keys, with `json(skip)` fields
left out and `json(rename …)` keys used, each with its kind. For a type
that isn't a record the list says so, and `options_from` refuses it
when called ("options are read into a record type"). Refusing it at
compile time would need a `Record` bound the language doesn't have;
every non-record `T` fails on every call, so the first test run shows
it.

At most 1,000 arguments are read, as `decode_form` reads at most 1,000
fields.

## Consequences

- The `cli_options` recipe is a type and one call, and its tests pass
  argument lists to `options_from`.
- Programs keep full control of usage text: `options` returns an error
  value and prints nothing.
- Not decided here: short options and `--help` text generated from the
  type. Both can be added without changing what an accepted command line
  means.
