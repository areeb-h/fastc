---
title: Command-line tools
description: Read options into a record with std.process, print usage on --help, report errors on stderr, and test option parsing.
status: std:process
---
Read options with `std.process.options()` into a record whose fields have defaults. The field names are the options (`max_workers` is `--max-workers`), a `bool` field is a flag, an array field may repeat, and the other arguments go to a field `args: [str]`.

@example guides/cli.fc test

Run against itself:

@example guides/cli.fc run args=cli.fc,missing.txt

## The rules

- `--port 9000` or `--port=9000` for a field `port`; a `bool` field is a flag (`--verbose`, `--verbose=false`); an array field may repeat (`--tag a --tag b`); `--` ends the options.
- An unknown option, one given twice, one missing its value, or a short option (`-v`) fails with `OptionError(option, message)`: `option` is the option as written, or `""` for a positional argument or the command line as a whole.
- `--help` fails with `option` `"--help"` and the usage text as `message`: print it on stdout. `usage[Options]("app")` is that text.
- In tests, `options_from(argv)` reads a list instead of the real arguments; `args()` is empty under `fastc test`.
- A record holding a `Secret` is refused (`Secret` isn't `Decode`): arguments are visible to other users, so secrets come from the environment or a file.

std has no exit-status API yet, so a usage error exits 0. Print errors with `eprint`, results with `print`.

## Arguments, without a record

`process.args()` gives the arguments after the program's name (`./app a.txt` gives `["a.txt"]`), failing with `ArgError` for one that isn't UTF-8.

@example std/process.fc run args=--port,9000,--verbose,notes.txt

## Reading input

`std.fs.read_text("/dev/stdin")` reads a pipe whole; [std.io](../std/io.html)'s `read_stdin_text(max)` refuses more than `max` bytes rather than truncating.
