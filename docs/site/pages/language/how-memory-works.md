---
title: How memory works
description: How Fastc frees memory at the right moment without a garbage collector and without you writing it, what that costs, and how to see it.
---
Fastc has no garbage collector, no `free` to call and no lifetimes to write. The compiler knows where each value ends, and puts the freeing there. This page shows how, on one small program.

## The idea in one program

@example internals/week.fc run

1. **`monday = [3, 5, 4]`** makes the array in memory, with a count beside it: one name uses it.
2. **`tuesday = monday`** copies nothing. Both names use the same array, and the count is two.
3. **`tuesday.push(6)`** is about to change an array that is shared, so `tuesday` gets its own copy first. That is called copy-on-write. `monday` still has three numbers.
4. **`}`** is where both names end. The counts reach zero and both arrays are freed.

So an assignment always behaves like a copy, and costs one only when a copy is really needed. Numbers, booleans and records of them have no count at all: they're simply copied.

## See it yourself

`fastc explain resources` lists every place where a value is made, shared and freed:

@cmd explain resources internals/week.fc

## Why a circle can't form

Counting has one classic weakness: two objects that point at each other keep each other's count above zero for ever. Swift and Python, which count too, need `weak` references or a second collector for that.

In Fastc a value can only contain values that already existed when it was made. Nothing can point back at what contains it, so no circle can form, and the count alone frees everything. To model a graph, keep the nodes in an array or a map and store their positions or keys.

## What it costs

Counting is work, and changing a shared value copies it. The compiler removes what it can prove unneeded, without changing what the program means:

- a loop that only reads its array takes no count for it;
- a value used for the last time is handed over, not counted again;
- `filter`, `map` and `sum` in one chain run as one loop, without arrays in between.

[Ownership and memory](ownership.html#what-the-compiler-does-on-its-own) has the full list, with the tools for the places where every copy matters.

Freeing isn't free either: letting go of a very large structure takes time in proportion to its size, at the place where it ends. What you don't get is a pause at a moment you didn't choose.

## Next to other languages

| | Who frees | What you write | What you may notice |
|---|---|---|---|
| Fastc | The compiler, by counting | Nothing | A copy, when a shared value changes |
| Rust | The compiler, by ownership | Ownership, borrows, sometimes lifetimes | Nothing at run time |
| Go, Java, Python | A collector while the program runs | Nothing | Collector work, and extra memory until it has run |
| C | You | `free`, at the right place, once | Leaks and use after free, when it's wrong |

## When you want to decide yourself

[Regions](ownership.html#regions) free everything made in a block at once. [`std.memory` blocks](systems.html) are allocated and freed by your code, and the compiler refuses a program that forgets one or uses it too late.
