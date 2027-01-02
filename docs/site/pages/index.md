---
title: Learn Z27
description: Learn Z27, an experimental language that reads like a script, checks types, errors and memory before it runs, and compiles through C to small native Linux programs.
---
<div><h1>Learn Z27</h1><p>Every example here was checked by the compiler, and where you see output, that is what it printed.</p><button class="big" type="button"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg><span>What do you want to do?</span><kbd>/</kbd></button></div><nav class="nine" aria-label="Topics"><a href="language/errors.html">Errors</a><a href="language/types.html">Types</a><a href="language/tests.html">Tests</a><a href="guides/http.html">Web services</a><a href="guides/databases.html">Databases</a><a href="guides/json.html">JSON</a><a href="language/types.html#exact-decimals">Money</a><a href="guides/parallelism.html">Every core</a><a href="language/ownership.html">Memory</a></nav>
<!-- end of hero -->

## Start here

<ul class="path"><li><a href="getting-started/install.html"><b>Install it</b><span>One script on Linux, or on Windows with WSL 2.</span></a></li><li><a href="getting-started/first-program.html"><b>Write a program</b><span>Write, check, test and run it, then build one file you can ship.</span></a></li><li><a href="getting-started/tour.html"><b>Take the tour</b><span>The whole language in ten short programs.</span></a></li></ul>

## What a program looks like

@example start/expenses.fc run

It reads like a script, and it is checked like a systems language. A wrong type, an error nobody handles or a missing case is found before anything runs. The test sits beside the code it tests.

## Everything in these docs

<div>{DIRECTORY}</div>

## Before you rely on it

Z27 is the new name of Fastc. Until 0.4.0 the command is still `fastc`, files end in `.fc`, and the parts of the reference that come from the compiler itself say Fastc too. These pages describe **version {VERSION}**.

:::warning Don't use it in production yet
Z27 is experimental. Code you write today may need changes with any version before 1.0, and it hasn't been proven where people, money or private data depend on it.
:::

Nothing is Stable yet. Each feature carries the level the compiler reports: **Preview** changes only with migration notes, **Experimental** may change at any time. See [every feature's level](reference/status.html).

The library, command and level pages are generated from the compiler. The guides are written by hand, and each program in them is [a file](https://github.com/areeb-h/fastc/tree/main/docs/site/examples) that the build checks. Where a page and your compiler disagree, believe the compiler: `fastc docs` describes the version you have.
