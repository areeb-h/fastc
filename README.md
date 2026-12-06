# fastc

A small language with TypeScript-style syntax that compiles to readable C.
You write code without thinking about memory. The compiler handles
ownership (reference counting with copy-on-write values), and the output is
plain C that any C compiler can build.

```
fn main() {
    words = ["hi", "hello", "hey"]
    mut total = 0
    for w in words {
        total += w.count()
    }
    print("{words.count()} words, {total} letters, avg {total / words.count():.2}")
    print(fib(30))
}

fn fib(n: int) -> int = if n < 2 then n else fib(n - 1) + fib(n - 2)
```

Status: **milestone 1** of [the design](docs/design.md). The compiler is
written in Rust (`crates/`). The C runtime it links against is in `runtime/`.

## Use it

```sh
cargo build --release
./target/release/fastc run hello.fc           # compile and run
./target/release/fastc run --debug hello.fc   # + AddressSanitizer, UBSan, leak tracker
./target/release/fastc build hello.fc -o hello
./target/release/fastc check --json hello.fc  # diagnostics for editors and agents
./target/release/fastc fmt hello.fc           # formatter, no options
./target/release/fastc explain-c hello.fc     # show the generated C
```

You need a C compiler (`cc`, gcc or clang). Compiled runtime objects are
cached in `~/.cache/fastc`.

## What M1 has

- Types: `int` (64-bit), `float`, `bool`, `str`, arrays `[T]`.
- Bindings: `x = v` declares. `mut x = v` can be reassigned. Unused bindings
  are errors (a `_name` prefix opts out).
- Functions, with block or `= expr` bodies. Calls work in any order.
  `x.f(a)` falls back to `f(x, a)`.
- Control flow: `if`/`else`, `if … then … else` expressions, `while`,
  `for x in 0..n`, `0..=n`, `for x in array`, `break`, `continue`.
- Strings: `"{x}"` interpolation with format specs (`{x:>6}`, `{x:.2}`),
  and `"""raw"""` strings.
- Operators: `and`/`or`/`not`. `/` always gives a float, while `//` and `%`
  are euclidean. Integer overflow panics; it never wraps.

## What M2 has so far

- Records: `type Point(x: float, y: float)`, built by name
  (`Point(x: 1.0, y: 2.0)`) or from another value (`Point(...p, y: 5.0)`).
  They are values: copying one never shares changes. `==` compares fields,
  and `print` shows `Point(x: 1.0, y: 2.0)`.
- Changing part of a variable: `p.x = 3.0`, `grid[i][j] += 1`,
  `st.names.push(n)`. An array inside a record grows in place, so building
  one in a loop stays linear.
- Sum types: `type Shape = Circle(r: float) | Rect(w: float, h: float) | Dot`.
  Variants are built like records (`Circle(r: 1.0)`, or just `Dot`).
- `match`, with variant patterns (`Rect(w, h)`), literals, ranges
  (`200..300`), `a | b`, and guards (`n if n > 0`). It must cover every
  value, and an arm that can never match is an error.

```
fn area(s: Shape) -> float = match s {
    Circle(r) => 3.14159 * r * r
    Rect(w, h) => w * h
    Dot => 0.0
}
```

## What a mistake looks like

Compile errors point at the code and give one fix:

```
error: `count` is immutable
 --> tests/golden/err_immutable.fc:3:5
3 |     count = 1
  |     ^^^^^
help: to change it, declare it with `mut count = …`; for a new value, use a new name
```

Spellings from other languages (`&&`, `!`, `===`, `;`) are refused with the
right one. Runtime errors stop the program with the source line and exit 101:

```
panic at tests/golden/panic_bounds.fc:4: index 5 out of bounds (count 3)
```

## Speed

`bench/run.sh` compares against hand-written C. Both sides are built with the
same compiler at `-O2`, and their outputs must match.

| kernel | vs C | why |
|---|---|---|
| loop (300M iterations of arithmetic) | 1.00× | |
| sieve (20M) | 2.3× | bounds check and copy-on-write check on every store, and the array is built by push where C uses `calloc` |
| fib(38) | 3.1× | the overflow check on `+` stops gcc from turning one recursive call into a loop (with plain `+`, the generated code matches C) |

The design's M1 target is fib ≤ 1.2× C, so **fib misses it**. M3 is where
loop hoisting and range analysis would close the sieve gap. Subtractions the
compiler can prove safe, like `n - 1` after `n < 2` is false, already skip
their check.

## Tests

```sh
scripts/gate.sh
```

This is the one gate, and it fails on anything below:

- runtime unit tests, plain and under ASan/UBSan;
- `cargo build`/`clippy` with warnings as errors;
- unit tests, including a property test that the formatter keeps every
  token;
- golden tests (`tests/golden/`: hand-written expected output, run in debug
  and release, with gcc and with clang, with the generated C compiled under
  `-Wall -Wextra -Werror`);
- hygiene: no source file over 1000 lines, no external crates, and every
  environment variable documented in `fastc help`;
- a check that the golden sources are formatted.

In debug builds, any leaked allocation fails the program (exit 70).

## Layout

```
crates/syntax   lexer, parser, AST, diagnostics, formatter
crates/check    name resolution, types, rules -> typed HIR
crates/emit_c   HIR -> C (ownership, #line directives)
crates/cli      the `fastc` binary (embeds the runtime sources)
runtime/        the C runtime generated code links against: values, panics, leak tracker
tests/golden/   end-to-end tests
bench/          fastc vs C
docs/design.md  the language design and milestones
```

The runtime's sources are embedded in the `fastc` binary. `make -C runtime test`
runs its unit tests.
