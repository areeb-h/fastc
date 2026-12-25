---
title: Blocks, layouts and bytes
description: Owned memory blocks from std.memory, record layouts fixed to C or packed, and reading and writing values in bytes.
status: owned_blocks, record_layouts, byte_order
---
:::warning Experimental
Owned blocks, record layouts and the byte-order methods are experimental: they may change in any commit.
:::

## Owned blocks

@status owned_blocks

@example systems/blocks.fc run

`memory.alloc(byte, 4096)` gives a `Block[byte]` of 4,096 zeroed elements; the element type is an integer type of any width, `byte`, `float` or `bool`. A block has no reference count and is never copied.

- `b[i]` and `b[i] = v` (on a `mut` binding) are bounds-checked; `b.count()`, `for x in b`, `for (i, x) in b.enumerate()` and `memory.to_array(b)` read it.
- Every path must use each block up exactly once: `memory.free(b)`, `return b`, assigning it to another binding (a move), or passing it to a `Block[T]` parameter. A `borrow Block[T]` parameter reads without taking it.
- A block can't be a `mut` parameter: write `mut out = b` to change a block you were given, then return `out`.

The checker follows each block through every path, and refuses a leak, a use after free and a double free, naming the lines:

@example systems/leak.fc error

Also refused: a block inside a record, array, map, tuple, optional or function type; captured by a lambda; given to a generic function's type parameter; `.copy()`. Blocks come from the heap, never a region, so a block made in a `region` may leave it. Debug builds track live blocks as a second check.

## Record layouts

@status record_layouts

@example systems/layout.fc run

`layout(c)` after a record's fields keeps C's field order, alignment and padding, and promises it never changes; `layout(packed)` has no padding. A layout record's fields are integers of any width, `float`, `bool` (one byte) or other layout records; `str`, arrays, optionals, sum types and handles are refused, naming the field. `memory.size(T)` is the size in bytes, a constant. `fastc explain layout` prints the offsets:

@cmd explain layout systems/layout.fc

The generated C asserts that the C compiler agrees with every offset. A record without a layout says "compiler's choice (not a contract)".

## Bytes and byte order

@status byte_order

On `[byte]` (and slices of one):

- `data.read_le(u32, at)` and `data.read_be(T, at)` give a value;
- on any place of a `mut` binding (`data`, `packet.data`, `rows[i]`), `write_le(at, value)` and `write_be` overwrite in place (copying first if the array is shared), and `push_le(value)` and `push_be` append.

`T` is `i16`, `u16`, `i32`, `u32`, `int` (8 bytes), `u64` or `float` (8 bytes); a single byte is `data[i]`. A layout record is read and written with the `_le` methods, its fields in its layout, each little-endian, padding written as zeros. `Block[byte]` has the reads and writes, not the pushes. Out of range panics, naming the first byte past the end.
