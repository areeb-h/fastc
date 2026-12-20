---
title: Fastc documentation
description: Learn Fastc, an experimental language that reads like a script, checks types, errors and memory before it runs, and compiles through C to small native Linux programs.
---
<p class="lead">Fastc is an open-source programming language. It checks your types, errors and memory before the program runs, then compiles through C to a small native Linux executable. These docs describe <strong>Fastc 0.2.12</strong>; every example on them was checked, and where output is shown, run, by that compiler when the pages were built.</p>

:::warning Experimental
Releases are built for Linux x86-64, and nothing is Stable yet. Each feature and std module carries the level `fastc capabilities --json` reports: **Preview** (validated; changes only through a design record with migration notes), **Experimental** (may change in any commit), or **In progress**. See [Feature status](reference/status.html).
:::

## Start here

<div class="cards">
<a class="card" href="getting-started/install.html"><b>Install</b><span>One script, one binary, works offline.</span></a>
<a class="card" href="getting-started/first-program.html"><b>Your first program</b><span>Write, check, test, run and build.</span></a>
<a class="card" href="getting-started/tour.html"><b>A tour</b><span>The language in a handful of short programs.</span></a>
<a class="card" href="guides/http.html"><b>Build a web API</b><span>Routes, JSON, SQLite and tests, end to end.</span></a>
</div>

## What a program looks like

@example start/expenses.fc run

Records, arrays, maps and loops read like a script. The types are inferred, but checked: `fastc check` finds a wrong type, an unhandled error or a missing case before anything runs. The `test` block sits beside the code it tests, and `fastc test` runs it.

## Find your way

<div class="cards">
<a class="card" href="language/basics.html"><b>Language guide</b><span>Every construct, from bindings to SQL blocks, with checked examples.</span></a>
<a class="card" href="std/index.html"><b>Standard library</b><span>20 modules generated from the compiler: every function, every type.</span></a>
<a class="card" href="builtins/str.html"><b>Built-in types</b><span>Methods on strings, numbers, arrays and maps.</span></a>
<a class="card" href="guides/http.html"><b>Guides</b><span>HTTP, JSON, databases, command-line tools, logging, parallelism.</span></a>
<a class="card" href="tools/cli.html"><b>Tooling</b><span>Every command, diagnostics as JSON, inspection, editors.</span></a>
<a class="card" href="tools/agents.html"><b>AI agents</b><span>The compiler teaches the language: <code>fastc agent</code>, recipes, llms.txt.</span></a>
</div>

## How these docs are made

The standard library, built-in type, command and status pages are generated from the compiler: `fastc docs std.MODULE --json`, `fastc docs RECEIVER --json --signatures`, `fastc --help` and `fastc capabilities --json`. The guide pages are written by hand, but every Fastc program on them is a file in [`website/docs/examples/`](https://github.com/areeb-h/fastc/tree/main/website/docs/examples) that the build checks with `fastc check`; programs shown with output were run, and the output is what they printed. Press <kbd>/</kbd> to search every page, function and command.

Fastc moves quickly. When these pages and the compiler disagree, the compiler wins: `fastc agent topic NAME` and `fastc docs` describe the version you have installed.
