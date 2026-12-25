---
title: Explain
description: fastc explain shows what the compiler decided: each retain, release and copy, each record's bytes, each SQL statement it checked, and the generated C.
status: cmd:explain, cmd:explain-c
---
:::warning Experimental
The `explain` commands are experimental; their text may change. Use `--json` where it is offered.
:::

## Resources

`fastc explain resources FILE` lists, function by function, every value made, shared, released and copied, the loops that need no snapshot, values moved at their last use, pipelines fused into one loop and arrays reused in place:

@cmd explain resources ownership/values.fc

Add `--facts` (after the file) for each name's aliases and last use, and `--json` for a tool. [Ownership and memory](../language/ownership.html) explains what the lines mean.

The file may be a program or a library module, one with exports and no `main`; the other commands on this page read both too.

## Layout

`fastc explain layout FILE` shows each record's size, alignment and field offsets, for records with a `layout(c)` or `layout(packed)` clause:

@cmd explain layout systems/layout.fc

## SQL

`fastc explain sql FILE` shows each `sql { … }` block's statement as SQLite will run it, with what the checker proved about its columns and values. See [SQL and databases](../language/sql.html).

@cmd explain sql library/main.fc --lines=12

## Generated C

`fastc explain-c FILE` prints the C the compiler generates for a program. It is for curiosity and for reporting compiler bugs; the C isn't a stable interface.
