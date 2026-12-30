---
title: How concurrency works
description: How a Fastc server looks after many requests on one thread, what the compiler does to a function that waits, and which parts are still to come.
---
A program that serves many people mostly waits: for a clock, a database, another server. This page shows what happens to a function while it waits, and how one thread looks after a thousand of them.

:::warning What works today
In this version, handlers of `serve` that [`sleep`](../std/time.html) give way to other requests. Database calls and files still hold their worker while they wait. Doing several things at once inside one request, and using several cores for tasks, isn't there yet; see [What is still missing](#what-is-still-missing).
:::

## A function that can wait

@example internals/brew.fc run

There is no `async` and no `await`. The compiler sees that `brew` calls `sleep`, and that `main` calls `brew`, so both can wait. Every function that can't wait is compiled as it always was, and costs nothing extra.

@cmd explain resources internals/brew.fc

## The frame

An ordinary function keeps its variables on the stack. One that waits has to leave the stack, so the compiler gives it a **frame**: a small record of what it needs to go on. For `brew` that is 56 bytes, known when the program is compiled:

| In the frame | Bytes |
|---|---|
| Where to go on | 8 |
| `cups` | 8 |
| `grams` | 8 |
| How long to sleep | 8 |
| What it waits for | 8 |
| The result of `grams * 2` | 8 |
| The answer | 8 |

The C that comes out is plain: the function starts with a `switch` on "where to go on" and jumps to the line after the wait. You can read it with `fastc explain-c`. Such tasks are called *stackless*. A goroutine in Go keeps a whole stack instead, which starts at 2 KiB and grows when needed.

## One thread, many requests

Each worker of `serve` is a process with one thread. It runs a request until that one waits, puts its frame aside, and goes on with the next that is ready. When none is, it asks the system to wake it, and uses no processor time.

@example internals/tea.fc test

We sent 1,000 requests at once to this program with one worker. All were answered within 270 ms, although each waits 200 ms, and the worker used 7.2 MB. (Fastc 0.3.3, 30 December 2026, on a busy shared cloud machine.)

- Only a wait gives way. A long calculation keeps its worker busy, so spread work like that with [`std.par`](../guides/parallelism.html).
- `max_in_flight` and `handler_timeout_ms` bound how many handlers wait in a worker and for how long. See [Serving](../guides/http.html#serving).

## No data races

- Two requests can't change the same value: values are never shared for writing, as [How memory works](how-memory-works.html) explains.
- Workers are separate processes, so they share no memory of the program.
- `std.par` runs functions on several threads that can't change anything outside themselves, and gives the same answer with one thread as with eight.

Two requests can still get in each other's way in a database. Use a transaction there.

## Stopping cleans up

When a client goes away or `handler_timeout_ms` runs out, its waiting handler is ended at the place where it waits. Everything in its frame is freed, in the functions it had called too. Our tests stop the test programs at every single place where they can wait, and check that nothing is left behind.

## What is still missing

| | Now | Planned |
|---|---|---|
| Wait for the clock without holding the worker | Yes | |
| The same for PostgreSQL and calls to other servers | | 0.4.0 |
| Several things at once in one request, with a time limit for all | | 0.4.0 |
| Spread tasks over the cores of one process | | Being designed |

The plan can change. [Release notes](../reference/releases/index.html) say what really arrived.
