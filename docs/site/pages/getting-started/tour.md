---
title: A tour in ten programs
description: The main ideas of Z27 in ten short, checked programs, each linking to the chapter that explains it.
---
Each program below was checked and run by the compiler these docs were built with. Read the code first; the output is underneath.

## 1. Values, loops and interpolation

@example basics/control.fc run

`for` walks ranges and arrays, `if … then … else` is an expression, and `"{expr}"` puts any value in a string. [Basics](../language/basics.html)

## 2. Records

@example records/basics.fc run

Records are values: copying one and changing the copy leaves the original alone. [Records](../language/records.html)

## 3. Sum types and match

@example sums/shapes.fc run

`match` must cover every case; the checker refuses one that doesn't. [Sum types and match](../language/sum-types.html)

## 4. Errors are values in the type

@example errors/fails.fc run

`fails` lists what a function can fail with, `?` passes it on, `catch` handles it. Nothing is thrown past a caller that didn't ask for it. [Errors](../language/errors.html)

## 5. Pipelines

@example collections/pipelines.fc run

`it` is the element in a short lambda. A chain of `filter` and `map` that ends in `sum`, `count`, `reduce`, `any`, `all` or `find` runs as one loop when no step before the end can fail. [Arrays, maps and tuples](../language/collections.html)

## 6. Generics and interfaces

@example interfaces/shapes.fc run

A type satisfies an interface by having functions of its names; there is no `impl`. [Interfaces](../language/interfaces.html)

## 7. Tests next to the code

@example tests/prices.fc test

[Tests](../language/tests.html)

## 8. A JSON API, tested without a server

@example std/http.fc run

[HTTP servers and route tests](../guides/http.html)

## 9. SQL checked against your schema

@example library/main.fc run

The checker runs the migrations in `migrations/main/` and checks every `sql { … }` block against the tables they make. [SQL and databases](../language/sql.html)

## 10. Parallel loops with sequential answers

@example std/par.fc run

[Parallel loops with std.par](../guides/parallelism.html)
