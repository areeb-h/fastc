# fastc

A small C library that makes everyday C **readable** and **much harder to get
wrong with memory**: explicit allocators, arenas, leak/overflow detection,
bounds-checked views, typed containers, errors as values and scope-based
cleanup. ~1.3k lines of C, no dependencies beyond libc.

```c
#include "fastc.h"
#include <stdio.h>

typedef Map(usize) Counts;
typedef Result(usize) UsizeResult;

UsizeResult parse_limit(Str s) {
    i64 n = try(UsizeResult, str_parse_i64(s));          // early-returns on error
    if (n <= 0) return Err(UsizeResult, ERR_INVALID, "limit must be positive");
    return Ok(UsizeResult, (usize)n);
}

int main(void) {
    Tracker tracker = tracker_new(heap);                 // catches leaks & overflows
    Allocator al = tracker_allocator(&tracker);
    {
        owned(map) Counts counts = map_new(al);          // freed at end of scope
        Str rest = S("the cat and the hat"), word;
        while (str_next_word(&rest, &word))
            (*map_entry(&counts, word))++;

        for_map(i, counts)
            printf(STR_FMT ": %zu\n", STR_ARG(counts.keys[i]), counts.vals[i]);

        usize limit = unwrap_or(parse_limit(S("10")), 5);
        printf("limit = %zu\n", limit);
    }
    return tracker_report(&tracker) ? 0 : 1;             // "0 leaked block(s)"
}
```

## Build

```sh
make              # build the library, run the tests, build the example
make test         # unit tests (2k+ checks, including "this must panic" tests)
make check        # the tests again under AddressSanitizer + UBSan
make examples     # build/wordfreq
```

Needs **GCC or Clang** (it uses `typeof`, statement expressions and
`__attribute__((cleanup))`). Compile your code with `-Iinclude` and link
`build/libfastc.a`, or just add `src/*.c` to your build.

## What's in it

| Header | What you get |
|---|---|
| `core.h` | `i32`/`u64`/`usize`…, `let`/`var`, `panic()`, `ensure()`, `at()` (bounds-checked index), `slice()`, `for_each`, `for_range`, `owned(kind)` cleanup |
| `result.h` | `Result(T)`, `Option(T)`, `Ok`/`Err`/`Some`/`None`, `try`, `check`, `unwrap`, `unwrap_or` |
| `alloc.h` | `Allocator` interface, `heap`, zeroing `alloc_one`/`alloc_many`, and `Tracker`: a debug allocator that reports leaks and panics on double free, wrong-size free, foreign pointers and buffer overruns |
| `arena.h` | `Arena` with `new(&a, T)`, `new_array`, `arena_mark`/`arena_rewind` scratch scopes, `arena_allocator()` to back any container |
| `str.h` | `Str` views (`S("literal")`), find/trim/split/words/parse, `StrBuf` growable string with `strbuf_appendf` |
| `vec.h` | `Vec(T)`: push/pop/insert/remove/swap_remove/sort, all bounds-checked |
| `map.h` | `Map(V)` keyed by `Str`: put/get/entry/remove/has, `for_map` |

### The rules of the road

1. **Name your generic types once.** `typedef Vec(int) IntVec;` — two separate
   `Vec(int)` spellings are different types in C.
2. **Containers are passed by pointer when they change**: `vec_push(&xs, 1)`,
   `map_put(&m, k, v)`. Reading macros (`at`, `for_each`, `for_map`, `slice`)
   take the value.
3. **Every container gets an allocator** at creation: `vec_new(heap)`,
   `map_new(arena_allocator(&a))`. Using one without it panics with a clear
   message instead of crashing.
4. **Growth moves memory.** Don't hold a pointer into a Vec/Map/StrBuf across
   an insert. (This is the one rule Rust's borrow checker would enforce for you.)
5. **Allocation failure panics**, so you never check for NULL; new memory is
   always zeroed.

### What a mistake looks like

```
$ ./app
panic at src/app.c:42: index 5 out of bounds (len 3)
panic at src/app.c:57: buffer overflow: block #12 (8 bytes) was written past its end
panic at src/app.c:63: free of 0x5591..., which is not a live allocation (double free or foreign pointer)
panic at src/app.c:70: unwrap() on ERR_PARSE: not a decimal integer (error created at src/config.c:18)
```

## fastc vs Rust — honestly

fastc makes C far nicer and catches most memory bugs **at runtime** with a
precise message. It cannot make C "better than Rust" at what Rust is built
for: Rust proves the absence of use-after-free and data races **at compile
time**, and no C library can add a borrow checker. What fastc gives you instead:

| | Rust | fastc |
|---|---|---|
| Out-of-bounds access | panic | panic (`at`, `slice`, `vec_*`) |
| Leaks | rare (RAII) | `owned()` cleanup + `Tracker` reports |
| Double free / bad free | impossible | panic under `Tracker` |
| Buffer overrun via raw pointer | needs `unsafe` | detected on free by `Tracker` canaries |
| Use-after-free / dangling pointers | compile error | **not prevented** — use arenas to group lifetimes, and `make check` (ASan) |
| Data races | compile error | **not prevented** |
| Error handling | `Result`, `?` | `Result`, `try()` |
| Build/learning cost | high | it's C: any compiler, zero runtime, fits into existing code |

A good workflow: develop and test with `Tracker` and `make check`, ship with
`heap` or arenas.

## Example

`examples/wordfreq.c` counts words in a file using every part of the
library, and ends with a tracker report proving nothing leaked:

```sh
make examples && ./build/wordfreq README.md 5
```
