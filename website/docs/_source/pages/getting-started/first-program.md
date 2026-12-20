---
title: Your first program
description: Write a Fastc program, check it, run it, test it and build a native executable.
---
## Hello

Create a file called `hello.fc`:

@example start/hello.fc run

`fastc run` compiles the program (the result is cached, so the next run starts at once) and runs it. Every program starts at `fn main()`.

## Check before you run

`fastc check` type-checks a file without compiling it. It's fast, and it's what you run after every edit:

```sh
$ fastc check hello.fc
$ fastc check hello.fc --json-v1
{"schema_version":1,"status":"ok","diagnostics":[]}
```

When something is wrong, the checker says where, why, and often how to fix it:

@example errors/arm-assign-error.fc error

With `--json-v1` the same diagnostics come as one line of JSON, for editors and AI agents; see [Diagnostics](../tools/diagnostics.html).

## A real program with a test

@example start/expenses.fc run

A `test` block sits at the top level, next to the code. `fastc run` and `fastc build` leave tests out; `fastc test` runs each in its own process, in a debug build with AddressSanitizer, UBSan and the leak tracker:

@example start/expenses.fc test

## Build an executable

```sh
$ fastc build expenses.fc -o expenses
$ ./expenses
food: 40
travel: 40
total: 80
```

The executable is a native Linux program linked against the system C library (and libm); it needs no Fastc install to run.

## Format

```sh
$ fastc fmt expenses.fc            # rewrite in place
$ fastc fmt expenses.fc --check    # fail if it isn't formatted
$ fastc fmt expenses.fc --stdout   # print the formatted text
```

The formatter wraps a line whose code passes 100 characters: a sum type's cases, a method chain or the outermost argument, parameter, field or list group, one a line.

## Next

- [The development loop](workflow.html): check, test, run and debug builds.
- [Projects and fastc.toml](projects.html): more than one file.
- [Basics](../language/basics.html): the language, from the beginning.
