# fastc

[Foundational principles](docs/principles.md) — the project's engineering charter.

[Agent-native semantic engine roadmap](docs/agent-native-semantic-engine.md) —
planned native LSP, shared semantic queries and verified agent change sets.
See the [engineering roadmap](docs/engineering-roadmap.md) for milestone status.
These are planned capabilities, not currently shipped features.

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
Self-hosting is research ([ADR 0071](docs/adr/0071-self-hosting.md)): `compiler/`
holds a lexer and the expression, type and pattern part of a parser written in
Fastc, which the gate checks against the Rust ones; the shipped compiler doesn't
use them.

## Install locally

From a checkout, with Rust/Cargo and GCC or Clang installed:

```sh
cargo install --path crates/cli --no-default-features --locked --force
fastc --help
```

Ensure `$HOME/.cargo/bin` is on PATH. The production build ignores research optimization controls. From any directory, create `main.fc` containing `fn main() { print("Hello, Fastc!") }`, then run `fastc run main.fc` or `fastc build main.fc -o hello`. Compiled executables require a compatible target and system libraries, not the Fastc compiler. This is a source installation, not a published package or binary release.

The [certified main baseline](docs/performance/main-baseline-2026-12-09.md) records the current internal performance comparison; the older cross-language timings below are historical.

## Use it

Most of the language and every std module is experimental: each
command's, feature's and module's level (Experimental, Preview, Stable)
is in [docs/stability.md](docs/stability.md), per
[ADR 0065](docs/adr/0065-stability-contract.md).

```sh
cargo build --release
./target/release/fastc run hello.fc           # compile and run
./target/release/fastc run --debug hello.fc   # + AddressSanitizer, UBSan, leak tracker
./target/release/fastc build hello.fc -o hello
./target/release/fastc check --json hello.fc  # diagnostics for editors and agents
./target/release/fastc fmt hello.fc           # formatter, no options
./target/release/fastc explain-c hello.fc     # show the generated C
./target/release/fastc explain resources hello.fc  # retains, releases and copies, with reasons (experimental)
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

- Optionals: `T?` holds a value or `none`. `"42".to_int()` is an `int?`.
- Errors: `-> T fails E` declares typed errors; bare `fails` infers them.
  A function without a success value uses `fn work() fails E`. Use `fail E(...)`
  to leave with an error record or sum value. Legacy `!` contracts and implicit
  error returns are transitional SC1 migration syntax, not the final grammar.
- Two operators for both: `?` passes absence or the error up, and `catch`
  handles it here with a value, `fail`/`return`/`break`/`continue`, or `panic(…)`.
  A call that can fail must be handled where it's made, so an error can't
  be ignored. Also `if let x = opt { … }` and `match` with `none`.
- When an error reaches the end of `main`, it is printed with where it was
  returned and each `?` it passed through, and the program exits 1.

```
type ParseError(line: int, text: str)

fn parse(line: int, s: str) -> int fails ParseError {
    s.to_int() catch fail ParseError(line: line, text: s)
}

fn total(lines: [str]) -> int fails {
    mut sum = 0
    for i in 0..lines.count() {
        sum += parse(i + 1, lines[i])?
    }
    sum
}

fn main() {
    print(total(["1", "2"]) catch e => -e.line)
}
```

## What phase 0 of the roadmap added

- Tuples: `(a, b)`, `t.0`, `(lo, hi) = bounds(xs)`, `for (k, v) in pairs`
  and `for (i, x) in xs.enumerate()`. Tuples compare element by element.
- Sized integers: `i8`, `i16`, `i32`, `byte`, `u16`, `u32`, `u64`, with the
  same overflow checks as `int`. They never mix implicitly: `x.to(i32)`
  checks that the value fits, and `x.wrap(byte)` keeps the low bits.
- Lambdas: `x => x * 2`, `(acc, x) => acc + x`, or `it` for one value. They
  are passed to `map`, `filter`, `reduce`, `any`, `all`, `find` and
  `sort_by`, or to a function taking `f: fn(int) -> int`. They can read the
  variables around them but not change them. Builtins inline the lambda, and
  a function taking one is compiled once per function passed to it.
- Function values (experimental, ADR 0008): `fn(A) -> R` in locals, fields,
  arrays, maps, optionals and returns, so `Route(path, handler)` can hold a
  lambda. Still no function pointer: each function type becomes a tagged
  value holding what its lambdas read, and a call is a `switch` of direct
  calls.

```
by_score = players.sort_by(p => (-p.score, p.name))
small = xs.filter(it < limit)
total = xs.reduce(0, (acc, x) => acc + x)
```

## What phase 1 added

- Bitwise operators on integers: `&`, `|`, `^`, `~`, `<<`, `>>` and their
  assignments (`h ^= h << 13`). Precedence is Python's, so `x & 1 == 0`
  means `(x & 1) == 0`. `<<` drops the bits shifted out, `>>` keeps a
  signed value's sign, and a shift amount outside the type's width panics.
- Hex and binary literals: `0xFF`, `0b1010`, with `_` separators.
- Strings by byte offset: `s.byte_count()`, `s.byte_at(i)`, and slices
  `s[a..b]`, `s[a..]`, `s[..b]`. A cut inside a character panics and
  names it. A slice is a value; one of 64 bytes or more, like a long
  piece from `trim`, `split`, `lines` or `words`, shares its source's
  bytes instead of copying them, and keeps that source alive
  (experimental, [ADR 0050](docs/adr/0050-string-views.md)).
- `s.push(x)` builds a `mut` string in place, in a local, a record field
  or an array element alike, so a loop of pushes is linear.
- Raw data is `[byte]`: `s.bytes()` copies a string's bytes, and
  `xs.to_str()` checks them, failing with `InvalidUtf8(at: …)`.
- The rest of [ADR 0010](docs/adr/0010-string-api.md)'s methods, each with
  its cost and how it fails: `find`, `find_from`, `find_last`, `contains`,
  `starts_with`, `ends_with`, `strip_prefix`, `strip_suffix`, `split`,
  `split_once`, `lines`, `words`, `chars`, `trim` (and `_start`, `_end`),
  `lower`, `upper`, `replace`, `repeat`, `to_float`, and `join` on `[str]`.
  Searches give an `int?`, so a miss is `none`, never -1.
- `for w in s.words()`, and the same for `chars`, `lines` and `split`, walk
  the string without building the array.

```
mut line = ""
for w in ["GET", "/index.html"] {
    line.push(w)
    line.push(" ")
}
print(line[..3], line.byte_count())
raw: [byte] = [104, 105]
text = raw.to_str() catch e => "invalid at {e.at}"

fn request_line(line: str) -> (str, str)? {
    (method, rest) = line.split_once(" ")?
    path = rest.strip_suffix(" HTTP/1.1")?
    (method, path)
}
```

## What phase 2 added

Maps, as [ADR 0013](docs/adr/0013-map-operations.md) lists them:

- `{K: V}`, written `{"a": 1}`, with `{}` taking its type from where it
  goes. Keys are integers, `str`, `bool`, and tuples and records of those.
- `m[k]` panics if `k` is absent and names the key; `m[k] = v` inserts or
  replaces; `m[k] += 1` and `m[k].f = x` need the key there.
- `get` gives a `V?`, `remove` gives the removed `V?`, and `contains`,
  `count`, `keys`, `values` and `pairs` do what they say. Entries stay in
  insertion order, and `==` ignores order.
- `for k in m.keys()`, `for v in m.values()` and `for (k, v) in m.pairs()`
  walk the map as it was when the loop began, without building an array.
- Maps nest in records, arrays and maps, and change in place there.
- `xs.take(n)`: the first n elements, or all of them. `xs.repeat(n)`: its
  elements n times over, like `[0].repeat(64)` for a buffer.
- Arrays slice as strings do: `xs[a..b]`, `xs[a..]`, `xs[..b]`. A slice is
  a value: changing it never changes the array it came from. One of 64
  bytes or more shares its source's elements instead of copying them, and
  keeps that source alive. `out.append(xs)` adds every element of `xs` to
  a `mut` array, in place (experimental, [ADR 0049](docs/adr/0049-array-slices.md)).
  `xs.truncate(n)` keeps its first `n` elements, in place (experimental,
  [ADR 0075](docs/adr/0075-match-block-values.md)).

```
mut counts: {str: int} = {}
for w in text.words() {
    counts[w] = (counts.get(w) catch 0) + 1
}
top = counts.pairs().sort_by(p => (-p.1, p.0)).take(3)
```

## What phase 3 added

Modules, as design §10 and [ADR 0041](docs/adr/0041-finishing-modules.md)
describe them. `fastc run`, `check` and `build` follow imports from the entry
file's folder:

- `import geo.shapes` loads `geo/shapes.fc`. Everything in it is private
  unless written `export fn` or `export type`, and it holds only definitions.
- A dot reaches an export: `shapes.area(s)`, `x: shapes.Shape`,
  `shapes.Circle(r: 1.0)`. `import geo.shapes.{Shape, area}` binds names
  directly, and importing a type brings its variants.
- Import cycles, missing modules, private names, two imports of one name
  and a redefined `print` are compile errors that point at the import.
- Every golden test that defines more than `main` also runs with those
  definitions moved into an imported module.

`std` modules ship inside the compiler ([ADR 0043](docs/adr/0043-std-modules.md));
other libraries come as packages (see [Packages](#packages)).

```
import geo.shapes
import geo.shapes.{Shape}

fn total(xs: [shapes.Shape]) -> float = xs.map(s => shapes.area(s)).sum()
```

## Phase 4 so far

C functions, as [ADR 0042](docs/adr/0042-c-interop.md) describes. Scalars,
strings, byte buffers and handles cross; `link` adds a library; and `run`
and `build` check each declaration against its header, reporting a mismatch
at the declaration. A handle owns one C resource and is closed after its
last use, so a leaked one fails the leak tracker.

`std.sqlite` is the first std module built on this (experimental):

```
import std.sqlite.{Value, open, exec, run, query}

db = open("todos.db") catch e => panic("{e}")
exec(db, "CREATE TABLE IF NOT EXISTS todos (id INTEGER PRIMARY KEY, title TEXT)") catch e => panic("{e}")
run(db, "INSERT INTO todos (title) VALUES (?)", [Text(v: "buy milk")]) catch e => panic("{e}")
rows = query(db, "SELECT id, title FROM todos", []) catch []
```

`std.net` gives non-blocking TCP sockets and a readiness poller (epoll),
the base the HTTP server builds on:
[examples/applications/echo.fc](examples/applications/echo.fc) is an echo
server on one loop.

`std.http` is an HTTP/1.1 server on that loop. A handler is one function
that matches on the request:

```
serve(l, r => app(db, r)) catch e => panic("serve: {e}")
```

`serve_workers(address, port, 0, setup)` serves from one process per core
(ADR 0048). `setup` runs in each worker and returns its handler, so every
worker opens its own database connection; workers share nothing.
`bench/http/` compares it with Fiber v3 and axum on the same machine.

[examples/applications/todo_server.fc](examples/applications/todo_server.fc)
is a todo API over SQLite, one worker per core: `fastc run` it, then
`curl -d 'buy milk' localhost:8080/todos`. It writes its JSON by hand;
`std.json` (ADR 0056) and typed routes (ADR 0057) now do that from the
types, and `std.auth` (ADR 0061) hashes passwords and signs session
cookies on `std.crypto`'s SHA-256, HMAC, BLAKE2b and Argon2id; `std.log`
(ADR 0063) writes structured lines whose fields the compiler checks, so a
`without(Log)` value such as a `Secret` can't reach one; `fastc build --log warn`
leaves lower calls out and `fastc docs --logs` lists every event (all experimental).

```
extern "sqlite3.h" link "sqlite3" {
    type Conn = ptr sqlite3 drop sqlite3_close_v2
    const SQLITE_OK: c_int
    fn sqlite3_open(path: cstr, db: out Conn?) -> c_int
    fn sqlite3_errmsg(db: Conn) -> cstr
}

(code, conn) = sqlite3_open(":memory:")
```

## Testing your code

Experimental ([ADR 0052](docs/adr/0052-tests.md)). Tests sit beside the
code they test, and can call its private functions:

```fastc
fn add(a: int, b: int) -> int = a + b

test "adds" {
    assert add(2, 3) == 5
}

test "past the end panics" panics "out of bounds" {
    xs = [1, 2]
    print(xs[xs.count()])
}
```

```
$ fastc test
FAIL prices.fc:10 reads whole euros
  panic at prices.fc:11: assert parse_price("12")? == 1200
    left:  120
    right: 1200
3 passed, 1 failed, in 2 files (0.21 s)
```

- `fastc test` runs every `.fc` file under the folder, or the files and
  folders named; `--filter text`, `--release`, `--timeout seconds` and
  `--json`. `run` and `build` leave tests out; `check` checks them.
- Each test runs in its own process, so a panic, crash or hang fails only
  that test, and in debug mode by default: a leak or an out-of-bounds read
  under AddressSanitizer fails it too.
- `assert` shows both sides of a comparison; `?` works in a test, and an
  error fails it. Finding no tests is a failure, not a pass.

## Packages

Experimental ([ADR 0051](docs/adr/0051-packages.md)). A project is a folder
with `fastc.toml` and `main.fc`; dependencies are other folders or git
repositories, pinned to a commit and, for git, a sha256 of their files:

```sh
fastc new todo_api && cd todo_api
fastc add json --git https://example.com/fastc-json --rev 3f2a9c1
fastc add shared --path ../shared
fastc run
```

```toml
[dependencies]
json = { git = "https://example.com/fastc-json", rev = "3f2a9c1e0b7d" }
shared = { path = "../shared" }
```

- `import json.{parse}` loads the package's `lib.fc`; `import json.value`
  loads its `value.fc`. Only `export`ed names are visible.
- `fastc add` writes `fastc.toml` and `fastc.lock`. `fastc sync` fetches
  what the lock pins, checking each hash, and locks dependencies new to
  `fastc.toml`; a pinned entry never moves. `fastc verify` checks the
  cached packages against the lock without building, for CI.
- A package imports only its own dependencies; one name has one source
  across the whole tree, or `sync` names both; a dependency named like a
  local module is an error. Nothing in a package runs on `add` or `sync`.
- Git sources are fetched with the system `git` into the build cache
  (`FASTC_CACHE`), keyed by hash, so a fetched commit works offline.
- A `[log]` table sets std.log's defaults and `remove_below` (ADR 0063).
- No registry yet, no version ranges, and no C shims in packages. Names,
  versions and an index are proposed in [ADR 0053](docs/adr/0053-package-versions.md).

## What a mistake looks like

Compile errors point at the code and give one fix:

```
error: `count` is immutable
 --> tests/golden/err_immutable.fc:3:5
3 |     count = 1
  |     ^^^^^
help: to change it, declare it with `mut count = …`; for a new value, use a new name
```

Spellings from other languages (`&&`, `!`, `===`, `??`, `;`) are refused
with the right one. Runtime errors stop the program with the source line and exit 101:

```
panic at tests/golden/panic_bounds.fc:4: index 5 out of bounds (count 3)
```

## Speed

`bench/run.sh` compares against hand-written C, and against Rust and Go
where a kernel has them. C and fastc's output are built by the same compiler
at `-O2`, Rust with `rustc -O`, Go with `go build`. All outputs must match.

| kernel | fastc | C | Rust | Go | vs C |
|---|---|---|---|---|---|
| loop (300M iterations of arithmetic) | 347 | 350 | | | 0.99× |
| sieve (20M) | 35 | 35 | | | 1.00× |
| fib(38) | 124 | 41 | | | 3.0× |
| errors | 56 | 57 | 46 | 496 | 0.98× |
| k1 dot product | 153 | 349 | 339 | 341 | 0.44× |
| k2 mandelbrot | 78 | 77 | 76 | 74 | 1.01× |
| k3 Basel sum | 92 | 92 | 91 | 92 | 1.00× |
| k4 all-pairs | 51 | 43 | 18 | 59 | 1.19× |
| k5 Monte Carlo | 263 | 267 | 263 | 284 | 0.99× |
| k7 word count | 330 | 222 | 257 | 244 | 1.49× |
| k9 naive matmul | 369 | 384 | 380 | 367 | 0.96× |

Times are ms, best of 5. The k kernels are Helix's, with the same C, Rust
and Go sources. Every overflow and bounds check stays in; what makes them
cheap:

- A `for` loop over a range whose indexes provably stay in bounds once a
  test before the loop passes is emitted twice, with and without checks,
  and the test picks the copy. The program behaves exactly as with checks.
- An array a loop writes to but can't share gets one copy-on-write check
  before the loop instead of one per store.
- Growing a string or array doesn't zero memory that is about to be
  written.
- On Linux, blocks of 2 MiB and more get their own mapping with huge pages,
  and grow without splitting them. Filling a large array then takes one
  page fault per 2 MiB instead of one per 4 KiB. That is k1's and sieve's
  lead: the C, Rust and Go versions use the system allocator's defaults.
  With huge pages turned on in glibc (`GLIBC_TUNABLES=glibc.malloc.hugetlb=1`)
  the C version of k1 takes about 120 ms. The cost is up to 2 MiB of memory
  per large block.
- A float comparison only checks for NaN when it comes out false, and not
  at all when neither side can be NaN: values built from literals and
  integers by `+`, `-`, `*` and division by a nonzero literal.
- A counter that a loop only adds literals to (`hits += 1`) is checked
  once before the loop: the same test picks the copy whose additions are
  plain. k5's `if x * x + y * y < 1.0 { hits += 1 }` then compiles to C's
  branch-free code ([ADR 0012](docs/adr/0012-proven-checks.md)).

What's left: fib's checked `+` stops gcc from turning one recursive call
into a loop (with plain `+` the code matches C). k4's sums wrap in Rust,
so it vectorizes; fastc's checked sums can't.

Programs are small and lean: a fastc binary is about 31 KB (C's is 16 KB),
and peak memory is C's plus at most about 1.5 MB on these kernels.

The errors kernel parses 200k strings, of which 10% aren't numbers and 10%
are over a limit, passes each error up two levels and handles it with a
`match`, 50 times. Each language uses its own style: C uses status codes
with out-parameters, Rust uses `Result` and `?`, and Go uses `error` and
`errors.As`.

| errors kernel | ms | vs C |
|---|---|---|
| C | 56 | 1.0× |
| Rust | 45 | 0.8× |
| fastc | 58 | 1.0× |
| Go | 485 | 8.7× |

Rust's lead isn't in its error handling. Its integer parser is faster than
both the C version's and fastc's, and fastc spends about 7 ms more building
the inputs, because interpolation formats each number through the runtime's
generic formatter.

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

SC1 adds named constructor shorthand: `User(id:, name:)` means
`User(id: id, name: name)`. Name, field, duplicate and type checks are unchanged.
See [the syntax consolidation checkpoint](docs/syntax-consolidation.md); the
full sixteen-item migration is in progress.
