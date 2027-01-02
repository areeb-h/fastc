# ADR 0042 — C interop: a narrow boundary

- **Status:** Accepted 2026-12-11. Implemented 2026-12-12 except the cache key additions: see
  [Implementation status](#implementation-status). `std` names are settled
  by [ADR 0043](0043-std-modules.md); each std module still gets its own ADR.
- **Date:** 2026-12-11

## Context

Roadmap phase 4. SQLite, sockets and `epoll` reach fastc through C. The
web service (phase 6, ADR 0004) waits for this, and `std.sqlite` and
`std.net` are the first users.

Helix's native calls passed only packed number buffers, never refcounted
values, and had no ownership bugs at the boundary. Its "single unsafe
block" grew to 97 blocks in 8 files without anyone noticing
(`helix-lessons.md`, line 53). Design §10 sketched `extern "sqlite3.h" { … }`
with raw pointers in `unsafe { }`. The roadmap narrowed that to scalars,
borrowed strings and buffers, and opaque handles, with no raw pointers.

What exists today that this has to fit:

- A program is one generated C file, compiled with `-Wall -Wextra -Werror`
  in strict mode, and in debug builds with AddressSanitizer, UBSan and
  fastc's leak tracker. Only `-lm` is linked.
- `str` is a refcounted `FcStr` with a length. Heap strings and literals
  are NUL-terminated; compiler-internal slice views are not.
- `[byte]` is an `FcArr` of `uint8_t` with copy-on-write.
- The optimizer's effect analysis (`crates/check/src/effects.rs`) moves
  and removes code it can prove has no effect. There is no `uses` effect
  system yet (design §8 plans it for M4).

## Decision

### 1. Declarations

```
extern "sqlite3.h" link "sqlite3" {
    type Db = ptr sqlite3 drop sqlite3_close
    fn sqlite3_open(path: cstr, db: out Db) -> c_int
    fn sqlite3_errmsg(db: Db) -> cstr
    const SQLITE_OK: c_int
}

extern "unistd.h" {
    type Fd = c_int drop close
    fn read(fd: Fd, buf: mut [byte]) -> ssize_t
}
```

- `extern "h.h"` includes `<h.h>` in the generated C. `link "name"` adds
  `-lname`. Header and library names are checked against
  `[A-Za-z0-9_+./-]`, with no `..` and no leading `/` or `-`. Source can't
  pass arbitrary compiler flags.
- An `extern` block is a definition, so it may appear in a module.
- **Nothing declared in an `extern` block can be exported.** The fastc
  module around it is the API other code sees. That is how C error codes
  become `T fails E` in one place, as the roadmap asks.

### 2. Types at the boundary

Inside `extern` blocks, C's integer types are written with C names, and
the fastc names `int` and `float` are refused there:

| written | C type | fastc sees |
|---|---|---|
| `i8` … `u64` | `int8_t` … `uint64_t` | the same |
| `c_int`, `c_uint` | `int`, `unsigned` | `i32`, `u32` |
| `c_long`, `c_ulong` | `long`, `unsigned long` | `int`, `u64` |
| `size_t`, `ssize_t` | the same | `u64`, `int` |
| `c_double` | `double` | `float` |
| `bool` | `bool` | `bool` |

`int` is refused because C's `int` is 32 bits and fastc's is 64. Help:
"C's int is 32 bits: write c_int". The `long` mappings assume LP64, which
is what Linux and macOS use. The generated C asserts
`sizeof(long) == 8`.

Nothing else crosses: no structs by value, no raw pointers, no function
pointers or callbacks, no varargs (`printf`), and no C globals except
scalar `const`s.

### 3. Strings and buffers are borrowed for the call

- **A `cstr` parameter** takes a fastc `str`. C gets a NUL-terminated
  `const char *` that is valid only during the call. A slice without a
  terminator is copied into a temporary first. A string containing a NUL
  byte panics before the call: C would silently stop reading at it, so
  `"a\0b"` would open the file `a`.
- **A `cstr` return** is copied immediately and gives `[byte]`. Its
  memory still belongs to C, and fastc never frees it. `cstr?` gives none
  for `NULL`; plain `cstr` panics on `NULL`. The result is bytes, not
  `str`, because C data (a SQLite text column, for example) may not be
  UTF-8. The wrapper decides, with `.to_str()`, which already
  `fails InvalidUtf8`.
- **A `[byte]` parameter** lowers to two C arguments, the data pointer and
  its length as `size_t`: the POSIX shape (`write`, `send`). C gets a
  `const uint8_t *`.
- **A `mut [byte]` parameter** is the same pair, but writable. The array is
  made unique first (copy-on-write), and C may write up to its length.
  The length doesn't change. The wrapper keeps what C reports writing,
  with `.take(n)`.

### 4. Handles own one C resource

- `type Db = ptr sqlite3 drop sqlite3_close` declares a handle around a
  `sqlite3 *`. `type Fd = c_int drop close` declares one around an
  integer descriptor.
- **Every handle declares its destructor.** fastc reference-counts it like
  any value and calls the destructor exactly once, after the last use. The
  destructor's return value is ignored.
- The handle's box comes from fastc's allocator, so in debug builds a
  leaked `Db` fails the leak tracker like any leak.
- An `out` handle parameter becomes an extra result:
  `(code, db) = sqlite3_open(path)`. It starts out `NULL` (or `-1` for an
  integer handle). A handle that may come back `NULL` is declared
  optional (`out Db?`, `-> Db?`). A non-optional handle that comes back
  `NULL` panics at the call.
- Handles print as their type name (`Db`). `==` and use as map keys are
  refused, because two handles have no meaningful equality.
- **The trust boundary:** a handle may only be declared on a C function
  that hands over ownership. If `sqlite3_db_handle`, which returns a
  pointer it doesn't give away, were declared `-> Db`, the database would
  be closed twice. fastc can't see that from a header. That is exactly
  where the guarantee ends, and why calling C is the `ffi` effect.

### 5. Checking signatures against the header

`fastc check` stays independent of the C toolchain. `run` and `build`
first compile a small probe: the headers, plus one line per declaration
assigning the real function to a pointer of the declared type, e.g.
`int (*p)(const char *, sqlite3 **) = sqlite3_open;`. The probe is built
with the program's own compiler and `-Werror`. Its failures become fastc
diagnostics at the `extern` declaration:

- `sqlite3.h not found` — help: install the library's development package.
- `the declaration of sqlite3_open doesn't match sqlite3.h` — with the C
  compiler's note.
- `can't link sqlite3` — help: install the library.

The generated program then uses the header's prototypes directly. "The C
compiler rejected the generated code (this is a fastc bug)" keeps meaning
what it says.

### 6. Effects, optimization and counting

- Every call to an `extern` function is opaque to the optimizer. It is an
  `unknown_call` that may allocate, fail and produce output, so it is
  never removed, merged, reordered or vectorized.
- When effect inference arrives (design §8, M4), `extern` functions are
  where `ffi` starts.
- `gate.sh` counts `extern` blocks in the repository. Docs quote that
  number; nobody writes it by hand (Helix lesson 53).

### 7. Caching

The native artifact cache keys on the generated C, which names headers and
libraries but not their contents. A system library upgrade therefore
doesn't invalidate cached binaries. v1 adds the probe's output and each
library's resolved path to the key, and documents the rest.

### 8. Standard library shims

Some C APIs can't be declared within these rules. `sqlite3_bind_text64`
takes `SQLITE_TRANSIENT`, a pointer-valued macro. Modules shipped inside
the compiler as `std` may carry small reviewed C shim files, compiled with
the runtime's flags. User code can't, in v1.

## Implementation status

As of 2027-01-02. extern blocks in the repository: 63, not counting the
website's documentation examples under `website/` (the self-hosting drivers'
`read`, ADR 0071, was replaced by std.fs; `tests/golden/err_mut_params.fc`'s
`abs` checks that a C call is untouched by ADR 0073's `mut` arguments;
`std/fs.fc` and `std/process.fc`, ADR 0074, are the 35th and 36th;
`tests/golden/mut_params_order.fc`'s `abs`, the 37th, checks that a C
call's arguments are read left to right; `std/io.fc`'s `getchar`,
the bounded standard input module, is the 38th; `bench/json/orders.fc`
and `bench/json/select.fc` read their sizes with `getenv`, which no std
module offered then, the 39th and 40th; `tests/golden/string_kinds.fc`'s
`strlen`, the 41st, checks that a string of each ADR 0080 kind reaches
C as a NUL-terminated `cstr`; `bench/maps/maps.fc` reads its sizes with
`getenv` like the JSON benchmarks, the 42nd; `std/postgres.fc`'s libpq
shim, ADR 0084 PG1, linked with `-lpq` only when imported, the 43rd;
`std/uuid.fc`'s random source and v7 clock, ADR 0100 U1, the 44th;
`std/time.fc`'s two clocks and `sleep`, ADR 0106, the 45th; then
`std.process.env` (ADR 0074, amended) replaced the `getenv` blocks of the
two JSON benchmarks, `bench/maps/maps.fc` and
`examples/applications/todo_server.fc`, leaving 41;
`tests/golden/modlib/clib.fc`'s `strlen`, the 42nd, checks that a
module's C declarations stay in their module, ADR 0113; `std/math.fc`'s
libm functions, ADR 0115, the 43rd;
`tests/golden/err_type_args_core.fc`'s `labs`, the 44th, checks that
type arguments given to a C function are refused, ADR 0119;
`std/par.fc`'s thread count, ADR 0117, linked with `-lpthread` only when
imported, the 45th; `tests/golden/err_par_capture_handle.fc` and
`tests/golden/err_par_extern.fc`, the 46th and 47th, check that a `par`
worker may neither hold a C handle nor call C;
`tests/golden/extern_argument_order.fc`'s `getrandom`, the 48th, checks
that C writing a lent `mut [byte]` buffer counts as a change for the
arguments read before it; `std/property.fc`'s seeded generator for
property tests, ADR 0101 P1, the 49th;
the 50th to 63rd are the self-hosted compiler's fixtures under
`tests/self-host/` (`bodies/`, `decls/` and `emit/`), ADR 0097).
`gate.sh` counts them and fails when this number is stale.

- **Implemented:** everything in sections 1 to 4: parsing and the name
  checks; the scalar types; `cstr` and `cstr?`, with the NUL panic, the
  copy of an unterminated slice and the NULL panic; `[byte]` and
  `mut [byte]` parameters, with the array made unique first; handles with
  destructors, printing and the refusal of `==` and map keys; `out`
  handles as extra results; `const`; `link`; module privacy. Also the
  signature check in section 5, extern calls as unknown calls in section
  6, the `sizeof(long) == 8` assertion, the count in `gate.sh`, and
  `xs.repeat(k)` for making buffers.
- **Std shims (section 8)** are implemented. A shim is pasted into the
  generated C of a program that imports its module, after the headers, so
  it is compiled with that program's flags, sanitizers included, and its
  functions are checked against their declarations like any header's.
  `std/sqlite.c`, `std/net.c` and `std/http.c` are the three so far.
- **Not yet:** the cache key additions in section 7.
- **Section 5 differs.** There is no separate probe. The checks are
  appended to the generated C:
  - each function's type must be one of the prototypes its declaration
    allows, tested with `_Generic`. A buffer may be `void *`, `char *` or
    `unsigned char *` (`const` unless `mut`), followed by `size_t`. A
    `cstr` result may be `char *` or `const char *`. A `cstr` parameter
    must be `const char *`, so a function that writes to its string
    (`strtok`) is refused;
  - each constant's type must be the declared one;
  - each handle's close function calls its destructor, with incompatible
    pointer types made an error by `#pragma`.

  Each check sits behind a `#line` naming its declaration, so the build
  maps compiler output back to it. `run` and `build` print the fastc
  diagnostic without the C compiler's note.
- **Details settled in implementation:** an integer handle is absent when
  C returns a negative value, as POSIX functions do on error; a
  `mut [byte]` argument must be a `mut` variable; `[0].repeat(n)` takes its
  element type from where the result goes, so `buf: [byte] = [0].repeat(n)`
  is a byte buffer.
- Tests: `tests/golden/extern_libc.fc`, `tests/golden/extern_handles.fc`,
  `tests/golden/err_extern_types.fc`, `tests/golden/err_extern_handles.fc`,
  `crates/cli/tests/extern_blocks.rs` (including SQLite's `sqlite3_open`
  when its header is installed) and `examples/interop/libc.fc`.

## Rejected alternatives

- **Raw pointers in `unsafe { }`** (design §10's sketch). This is the
  Helix path to 97 unsafe blocks, and it gives up fastc's ownership story
  at the first call.
- **Declaring our own C prototypes instead of including the header.**
  This would mean nobody checks the declaration against the real function,
  and a wrong one only shows up as corrupted memory.
- **Exact type checking with `__builtin_types_compatible_p`.** `size_t`
  and `uint64_t` are different types on macOS even though they're the same
  width. C names in extern blocks keep the declaration and the header in
  agreement instead.
- **Returning `cstr` as `str`, replacing invalid UTF-8 or panicking.** The
  first silently changes data from C. The second makes a database row a
  crash.
- **Allowing handles without a destructor** (borrowed pointers). Nothing
  would stop one from outliving its owner. Handles that borrow wait until
  there's a lifetime story.
- **Callbacks into fastc.** These need C to hold fastc values, and they
  interact with the planned concurrency model. Not in v1.

## Consequences

- New syntax: `extern … { }`, `link`, handle declarations with `ptr`,
  `drop` and `out`, and `const` inside extern blocks. Each needs grammar,
  formatter, editor, agent-reference and capability updates per the
  language change contract.
- The exit check is the roadmap's: `std.sqlite` and `std.net` wrappers
  with goldens that run under ASan and the leak tracker, plus a sabotage
  run. LeakSanitizer intercepts `malloc` even inside uninstrumented C
  libraries, so a wrapper whose handle destructor is replaced by a no-op
  has to fail the debug golden.
- Goldens that need a system library (`libsqlite3`) make the gate need it
  too. `gate.sh` checks for it up front, as it does for `gcc` and `clang`.

## Resolved questions

Answered 2026-12-11; each answer is the pick this ADR proposed.

1. **Handle syntax:** `type Db = ptr sqlite3 drop sqlite3_close` for a
   pointer handle, and `type Fd = c_int drop close` for an integer one.
2. **`[byte]` lowers to a pointer plus a `size_t` length,** as section 3
   says. An API with an `int` length, or the length somewhere else, is
   reached through a std shim (section 8), not an explicit length
   argument.
3. **Making a buffer:** arrays get `xs.repeat(k)`, matching `s.repeat(k)`
   on strings (ADR 0010): `k` copies of the array's elements, and a
   negative `k` panics. `mut buf: [byte] = [0].repeat(4096)` makes a
   buffer for `read`. It's general array API, so it comes with its own
   goldens, `fastc docs` entry and agent reference update.
4. **`std` names come first.** `std.sqlite` and `std.net` are the first
   std modules, so the ADR that settles how `std` is named and shipped is
   written and accepted before this one is implemented.
