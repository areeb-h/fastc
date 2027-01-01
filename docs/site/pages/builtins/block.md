---
title: Block[T]
description: Methods on std.memory's owned blocks.
status: owned_blocks
---
A `Block[T]` comes from [std.memory](../std/memory.html)'s `alloc` and must be used up exactly once on every path. Besides the methods below, a block indexes (`b[i]`, `b[i] = v`), iterates (`for x in b`, `b.enumerate()`), and a `Block[byte]` has `read_le`, `read_be`, `write_le` and `write_be`. See [Blocks, layouts and bytes](../language/systems.html).

@example systems/blocks.fc run
