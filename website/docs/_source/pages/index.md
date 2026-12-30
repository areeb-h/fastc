---
title: Fastc documentation
description: Learn Fastc, an experimental language that reads like a script, checks types, errors and memory before it runs, and compiles through C to small native Linux programs.
---
<p class="lead">Z27 is the new name of Fastc; until 0.4.0 the command and these docs keep the old one. Fastc is an open-source programming language. It checks your types, errors and memory before the program runs, then compiles through C to a small native Linux executable. These docs describe <strong>Fastc {VERSION}</strong>; every example on them was checked, and where output is shown, run, by that compiler when the pages were built.</p>

:::warning Experimental
Releases are built for Linux x86-64 (and run on Windows via WSL 2); nothing is Stable yet. Each feature and std module carries the level `fastc capabilities --json` reports: **Preview** (validated; changes only through a design record with migration notes), **Experimental** (may change in any commit), or **In progress**. See [Feature status](reference/status.html).
:::

## Start in 5 minutes

<div class="cards">
<a class="card" href="getting-started/install.html"><b>Install</b><span>Linux x86-64, Windows (WSL 2), and the verified VS Code extension.</span></a>
<a class="card" href="getting-started/first-program.html"><b>Your first program</b><span>Write, check, test, run and build a native executable.</span></a>
<a class="card" href="getting-started/tour.html"><b>A tour in ten programs</b><span>Records, match, errors, collections and tests in short steps.</span></a>
<a class="card" href="tools/agents.html"><b>AI coding assistants</b><span>1-page <code>fastc agent cheatsheet</code>, 26 verified recipes, and <code>--json-v1</code> fixes.</span></a>
</div>

## What a program looks like

@example start/expenses.fc run

Records, arrays, maps and loops read like a script. The types are inferred, but checked: `fastc check` finds a wrong type, an unhandled error or a missing case before anything runs. The `test` block sits beside the code it tests, and `fastc test` runs it.

## Learn by task

<div class="cards">
<a class="card" href="guides/http.html"><b>HTTP servers &amp; routes</b><span>Typed routes, guards, streamed files, and in-process route tests.</span></a>
<a class="card" href="guides/databases.html"><b>SQLite &amp; PostgreSQL</b><span>Compile-time checked <code>sql { … }</code> blocks, migrations and transactions.</span></a>
<a class="card" href="language/types.html#exact-decimals"><b>Exact decimals</b><span><code>decimal[P, S]</code> (1–38 digits) with exact arithmetic and named rounding.</span></a>
<a class="card" href="guides/logging.html"><b>Logging &amp; secrets</b><span>Structured logs and compiler-enforced <code>Secret[T]</code> zeroization.</span></a>
<a class="card" href="language/ownership.html"><b>Ownership &amp; no GC</b><span>Value semantics, copy-on-write, compiler elision and <code>region</code> arenas.</span></a>
<a class="card" href="guides/parallelism.html"><b>Parallel loops</b><span>Deterministic <code>std.par</code> map, sum and reduce across cores.</span></a>
</div>

## Reference and tooling

<div class="cards">
<a class="card" href="language/basics.html"><b>Language basics</b><span>Bindings, types, collections, records, sum types, errors and modules.</span></a>
<a class="card" href="language/tests.html"><b>Tests &amp; property tests</b><span>Unit tests, table cases, and property tests with <code>--seed</code> replay.</span></a>
<a class="card" href="std/index.html"><b>Standard library</b><span>21 modules generated directly from the compiler: every function and type.</span></a>
<a class="card" href="builtins/str.html"><b>Built-in types</b><span>Methods on strings, numbers, decimals, arrays, maps and <code>Block[T]</code>.</span></a>
<a class="card" href="guides/recipes.html"><b>26 verified recipes</b><span>Complete starting points for APIs, ledgers, CLIs and parallel workloads.</span></a>
<a class="card" href="tools/cli.html"><b>CLI &amp; editor tooling</b><span>Commands, <code>--json-v1</code> diagnostics, <code>explain resources</code> and VS Code.</span></a>
</div>

## How these docs are made

The standard library, built-in type, command and status pages are generated from the compiler: `fastc docs std.MODULE --json`, `fastc docs RECEIVER --json --signatures`, `fastc --help` and `fastc capabilities --json`. The guide pages are written by hand, but every Fastc program on them is a file in [`website/docs/examples/`](https://github.com/areeb-h/fastc/tree/main/website/docs/examples) that the build checks with `fastc check`; programs shown with output were run, and the output is what they printed. Press <kbd>/</kbd> to search every page, function and command.

Fastc moves quickly. When these pages and the compiler disagree, the compiler wins: `fastc agent cheatsheet`, `fastc agent topic NAME` and `fastc docs` describe the version you have installed.
