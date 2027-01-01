---
title: Standard library
description: Every module shipped inside the compiler, with its level.
---
The standard library ships inside the compiler: `import std.json` needs no download and works offline. Each module's page is generated from `fastc docs std.MODULE --json`, which lists every export with its signature and the comment above it in the shipped source, and from the comment at the top of the module (`fastc docs std.MODULE --source` prints all of it, with its C shim).

Most modules are **Experimental**: they may change in any commit. `std.fs` and `std.net` are **Preview**. Methods on built-in types (strings, numbers, arrays, maps) aren't modules; they're on the [Built-in types](../builtins/str.html) pages.

## Modules
