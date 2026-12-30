# Fastc release onboarding

Release: v0.3.3. Source revision: UNRELEASED.

Ubuntu 24.04 x86-64, GCC or Clang required. Download and inspect the installer before running:

```sh
curl -fsSLO https://raw.githubusercontent.com/areeb-h/fastc/v0.3.3/scripts/install.sh
FASTC_VERSION=v0.3.3 sh install.sh
export PATH="$HOME/.local/bin:$PATH"
fastc --help
fastc capabilities --json
```

The `export` line lasts for the current shell only. If `~/.local/bin` is not on your PATH, the installer prints the line to add to your shell profile (`~/.bashrc`, `~/.zshrc` or `~/.profile`) so new shells find `fastc`.

Create main.fc:

```fastc
fn main() { print("Hello, Fastc!") }
```

Run `fastc check main.fc --json-v1`, `fastc run main.fc`, then `fastc build main.fc -o hello`. Expected output: Hello, Fastc!

The following reference is copied from the release tag. Compiler diagnostics are authoritative; experimental features are not stable promises. Clean-machine installer testing remains pending.

# Fastc agent quick reference (v1)

Use the installed compiler as the authority. Do not assume Rust, Go or Python syntax.
Run `fastc capabilities --json` first: `supported` means Preview, not Stable (ADR 0065); `experimental` can change; `in_progress` and `not_available` are not complete features. ADR 0064 is a roadmap with no tensor API yet; of ADR 0066 only the memory features described in this guide exist (`borrow` and `mut` parameters and `region`, Preview; `std.memory` blocks and record layouts, experimental).
Start with a standalone .fc file. No network or package installation is needed for these examples.

## Start here
Small app path, for a web API, a command-line tool or a service over HTTP, JSON and SQLite, in modules,
with tests: read these, in order, and use the rest of the guide as reference.
0. `fastc agent cheatsheet`: one-page syntax & anti-pattern card (~4 KB, fits any context window) with a
   working mini-system and a starter table of verified scaffolds. Start here before reading longer sections.
1. `fastc agent recipe library_api > main.fc`: a route table, typed JSON bodies, SQLite through `sql { … }`,
   `serve` and route tests. `route_tests` shows tests alone, `cli_options` flags, `secure_ledger` exact decimals + `Secret[str]` + property tests, `parallel_stats` `std.par`, `transfer` transactions.
2. `fastc agent topic syntax`: bindings, records, sums, `match`, `fails`, `?` and `catch`, routes and JSON.
3. `fastc agent topic tests`, then `fastc agent topic mistakes` (forms trial agents got wrong).
4. `fastc agent topic logging`: `print`, `eprint` and std.log in a server.
5. Modules: a file is a module named by its path from the folder holding `fastc.toml`
   (`shop/cart.fc` is `import shop.cart.{total}`), `export` what others use; `fastc agent topic boundaries`.
6. `fastc docs std.http --json`, `std.json`, `std.sqlite` for what you import, and `fastc symbols . --json` for
   every module's checked declarations.
Skip for apps: `borrow` and `mut` parameters, `region`, `std.memory` blocks, `layout(…)` and byte order,
`fastc explain resources` and `extern` blocks. The compiler already moves, shares and reuses values on
its own; those are for systems code and measured hot paths.

Fastc is newer than your training data: discover before writing, and read before guessing. In order:
1. `fastc --version` and `fastc capabilities --json`: a feature or std module missing there doesn't exist in this compiler.
2. `fastc agent topics` and `fastc agent recipes`: start from the recipe closest to the task
   (`fastc agent recipe NAME > app.fc`); every recipe is checked, run and tested with this compiler.
3. `fastc docs std.MODULE --json` for each std module you import, and read each export's `doc`.
4. When a doc doesn't settle a behavior (timeouts, keep-alive, workers, encoding), read the module's
   source: `fastc docs std.MODULE --source` prints the Fastc file and its C shim as shipped. Don't
   infer behavior from experiments or benchmarks when the source can say.
5. Write tests first (`test` blocks), then loop: `fastc check --json-v1`, `fastc fmt`, `fastc test`, `fastc run`.

| Task | Do | Don't |
|---|---|---|
| Test HTTP routes | In a `test` block, `handle(routes(), state, errors, Request(…))`, decode the body and compare with `==`; recipe `route_tests` | start a server, use curl, or compare JSON text |
| Check a JSON body | `got: Book = decode(res.body.to_str()?)?`, then `assert got == Book(id: 1, title: "Dune")` | `assert body == "{{\"id\":1,…}}"` |
| Literal JSON or other text with quotes | a raw string, `"""{"title": "Emma"}"""`: no escapes, no `{…}` holes | `"{{\"title\": \"Emma\"}}"` |
| Command-line options | `std.process.options()` into a record whose fields have defaults (`options_from(argv)` in tests); recipe `cli_options` | a hand-written loop over `args()`; `extern` access to `argv` |
| Settings and secrets from the environment | `port = process.env("PORT")?` gives `str?` (`none` when unset); `key = process.env_secret("API_KEY")?` gives a `Secret[str]?` | `extern` `getenv`; a secret on the command line, where other users see it |
| An HTTP API | a route table, state made per worker, `serve(routes: routes(), state: () => open_db(path)?, errors: respond, port: o.port)` with the port from `process.options()`; recipe `library_api` | `serve_workers` by hand when you have routes |
| Worker processes | keep `workers: 0` (one per core) unless measured on the target machine with the load generator on other cores: a generator on the same cores competes with the workers, and `ab` is one thread, so its own one-core limit looks like the server's | change the count after one run of `ab` on a laptop |
| Query SQLite | `book: Book = one(db, sql { SELECT id, title FROM books WHERE id = $id })?`; `maybe`, `all` and `run` the same way; recipe `library_api` | build SQL text with `{…}` holes, or read `[[Value]]` rows by index |
| Query PostgreSQL | `[database.main] engine = "postgres"` in fastc.toml, then `db = connect(Secret(value: url))?` from std.postgres (TLS `verify-full` and SCRAM are required) and the same `one`, `maybe`, `all` and `run` with `sql { … }`; `SqlError` is std.sql's | `sslmode=require` or a password in source; `table` records, `rows` and migrations, which are SQLite's for now |
| A database schema | `[database.main] migrations = "migrations/main"` in fastc.toml, `0001_name.sql` files, `db.migrate()?` at start-up and `fastc explain sql app.fc` to see what the checker proved | `CREATE TABLE IF NOT EXISTS` in code, or columns guessed by index |
| Read, add, change or remove one row by its key | `type Book(…) table books`, then `db.get[Book](id)?`, `db.insert[Book](title:, author:)?`, `db.update[Book](id, title:)?`, `db.delete[Book](id)?`; needs the database's migrations | a `SELECT *` block per row, or an update writing every field back |
| Several writes that must all happen or none | `transaction db as tx { … }`, every statement through `tx`, errors passed on with `?` or `fail`; recipe `transfer` | `exec(db, "BEGIN")`, `return` from inside the block, or `catch` on a statement inside it |
| One SQL condition in several queries | `predicate matching(s: Search, pattern: str) { … }` and `sql { … WHERE @{matching(s, pattern)} }` | copy the condition into each block, or build SQL text |
| An identifier for a row or a resource | std.uuid's `Uuid`, made with `v7()` (sorts by creation time, so keys insert in order); `v5(namespace, name)` for one derived from a name; `parse(text)?` for text from outside; a BLOB column, recipe `uuid_keys`; it prints and converts to JSON as canonical text | a `str` holding a UUID, compared as text, or `v4()` for database keys |
| Timestamps, timing, waiting | std.time (experimental): `now()` for when something happened, written with `.rfc3339()` and read with `parse(text)?`; `start = monotonic()` then `elapsed(start)` for how long it took; `sleep(milliseconds(200))`; recipe `timing` | measure with two `now()`s (the wall clock moves when it's set); store an `Instant`; `extern` `clock_gettime` |
| Money, tax, rates, doses, anything that must be exact | `price: decimal[18, 2] = 149.95`, `RATE = 0.075d` (experimental): 18 digits, 2 after the point; `+ - *` never lose a digit, `(price * RATE).round(scale: 2, mode: HalfEven).fit(18, 2)`; recipe `invoice`, section Exact decimals | `float`, which can't hold 0.1; `int` cents with the scale in your head |
| Math on floats (`sin`, `exp`, `ln`, `pow`, `atan2`, π) | std.math (experimental): `import std.math` then `math.sin(x)`, `math.pow(b, e)`, `math.pi()`; results outside a domain are NaN or infinite, never a panic, so test them with `math.is_nan(x)`, `is_inf`, `is_finite`; compare inexact results with a tolerance | an `extern` block declaring libm; `math.log` (natural log is `math.ln`); `math.pi` without `()`; `<` on a value that may be NaN, which panics |
| Arithmetic on your own types (complex numbers, vectors, numbers modulo p) | `fn add(a: Complex, b: Complex) -> Complex` (and `sub`, `mul`, `div`, `rem`, `neg`) in the type's module gives `a + b`, `a - b`, `-a`, `x += y` (experimental); `fn sum[T: Add](…)` for generic code; section Operators for your types | `add(mul(z, z), c)` everywhere, a hand-expanded formula on the fields, or `v * 2.0` (both operands have one type: write `v.scale(2.0)`) |
| Hashes and random number generators that overflow on purpose | `h.wrapping_mul(1099511628211)`, `x.wrapping_add(y)`, `wrapping_sub`, `wrapping_neg` (experimental): modulo 2^bits of the receiver's type, never a panic | `+` and `*`, which panic on overflow; masking with `&` to avoid it |
| A quicker edit-and-run loop | `fastc run --fast app.fc` (experimental): the same behaviour, built quickest, the program slower and without sanitizers; plain `fastc run` or `build` for anything measured or shipped | `--fast` with `--debug`, or timing a `--fast` build |
| A secret | `Secret[str]`, `.reveal()` only where it's used, `std.crypto.same` to compare; load it with `std.fs.read_text` | log, print or `==` it |
| Output | `print`: the program's results (stdout). `eprint`: messages for a person (usage, fatal errors in a command-line tool). `std.log`: events in services, as JSON lines with request IDs under `serve` (section Output and logging) | `print` diagnostics from a server |

## Workflow
1. Discover: `fastc capabilities --json`, `fastc agent topics`, `fastc agent recipes`, `fastc docs std.MODULE --json` (section Start here).
2. Write source and its tests.
3. Run fastc check app.fc --json-v1.
4. Fix diagnostics, repeat until status is ok.
5. Run fastc fmt app.fc.
6. Run fastc test (every .fc file under the folder) or fastc test app.fc (that file and the project modules it imports); exit 0 means every test passed.
   Tests run in debug builds (sanitizers, leak tracker); before shipping, also run `fastc test --release`, which builds them as `fastc run` and `fastc build` do (optimized, no sanitizers), so a fault only an optimized build shows fails a test.
7. Run fastc run app.fc and verify expected output.
8. Use fastc build app.fc -o app for a native executable.
Debug execution: fastc run --debug app.fc (option before filename). With GCC on AArch64 its ASan starts without the stack use-after-return check (ASAN_OPTIONS=detect_stack_use_after_return=1 turns it on).
Quickest build while iterating (experimental, ADR 0103): fastc run --fast app.fc; same behaviour, slower program, no sanitizers; not with --debug.
Read-only formatting: fastc fmt app.fc --stdout. It wraps a line whose code passes 100 characters: a sum type's cases, a method chain or the outermost argument, parameter, field or list group, one a line; long conditions and strings stay as written.
Check JSON v1: exit 0 ok, 1 source_error, 2 invocation_error, 3 io_error.
Never interpret a failed check as permission to remove validation or change requirements.

## Syntax examples
Bindings are inferred; use mut for reassignment. Comments start with #.
Functions use fn, types use type, blocks use braces.
Strings use double quotes. Arrays use [T], maps use {K: V}.
`"{expr}"` interpolates; write `{{` and `}}` for literal braces in it. String escapes are
`\n \t \r \0 \\ \"` and `\u{…}` (1 to 6 hex digits, `"\u{e9}"`); a bidirectional control character
(U+202A–U+202E, U+2066–U+2069, U+200E, U+200F, U+061C) is refused raw anywhere in source, so write it as `\u{202E}`. A hole may end with a
spec `[<>^ or 0][width][.precision]`: `{name:<10}`, `{n:>6}`, `{n:06}` (zeros after the sign, numbers only), `{x:.2}`; width and precision are at most 65535. A raw string `"""…"""` has no
escapes and no `{…}` holes, so JSON, regexes and paths are written as they are:
`"""{"title": "Emma"}"""`. It may span lines, keeping their breaks and indentation (and the `\r` of a CRLF line end), and the
first `"""` closes it, so it can't hold `"""` or end with `"` (Preview, ADR 0114).
`print(a, b)` writes its arguments, separated by spaces, as one line to stdout: to a terminal at once; to a file or pipe
before the program waits (input, a socket, a sleep) or exits, and within 10 ms while it computes. `eprint(…)` writes
the line to stderr at once (Preview, ADR 0081). There is no `flush()`; `FASTC_STDOUT=line` writes every line at once.
Strings and arrays slice by offset (Preview): `xs[a..b]`, `xs[a..]`, `xs[..b]`; bounds are never negative literals,
and out of range panics. A slice is a value; one of 64 bytes or more shares its source and keeps all of it alive. `out.append(xs)` adds an array to a `mut` array; `push` adds one element; `xs.truncate(n)` keeps the first `n` (Preview, ADR 0075; a negative `n` panics). `x in xs`, `x not in xs` and `xs.contains(x)` test membership with `==` (Preview, ADR 0090), as for strings and maps; `nan` is in no array, and the array is evaluated before the value; elements must support `==`, so generic code writes `[T: Eq]`. `xs.first()` and `xs.last()` give `T?`, none when empty (Preview, ADR 0108; refused on `[T?]`: check the count and index instead), and `xs.flatten()` joins `[[T]]` into `[T]`, one level. `xs.sort()` sorts a `mut` array in place by `<` and `xs.sort(a..b)` only the elements at a up to b - 1 (Preview, ADR 0110): no copy, not stable, a NaN panics, a range outside the array panics; `xs.sort_by(key)` gives a stable sorted copy. Recipe `bucket_counts` counts repeats by sorting buckets in place.
Single quotes make a byte, not a string (Preview, ADR 0082): `'a'` is a `byte`, compared with
`s.byte_at(i)` or `data[i]` directly (`s.byte_at(i) == '{'`) and matched as a pattern, ranges included
(`'0'..='9' => (c - '0').to(int)`). Escapes: `\n \t \r \0 \\ \'` and `\xNN`. One ASCII character only:
`'é'` is two bytes in UTF-8 and refused, `''` and `'ab'` are refused, and there is no `char` type. Integer
literals take their type from context, so `v: u64 = 0` and `v * 10` need no `.to(u64)`.
Numbers have `a.min(b)` and `a.max(b)` (Preview, ADR 0092): methods, not functions, so
`at.max(0).min(n)` clamps; the other value takes the receiver's type, ties give the receiver, NaN panics.
Recursion too deep ends the program: release and `--fast` builds print `panic: stack overflow` and exit 101, debug builds
print AddressSanitizer's `stack-overflow` report, and `fastc test` names it in both. Integer `+`, `-` and `*` panic on overflow. For hashing and random numbers, `a.wrapping_add(b)`, `a.wrapping_sub(b)`,
`a.wrapping_mul(b)` and `a.wrapping_neg()` (experimental, ADR 0115) give the result modulo 2^bits of the receiver's type
(two's complement for signed ones) and never panic: `h = (h ^ b.to(u64)).wrapping_mul(1099511628211)` is FNV-1a.
Use named or positional record constructors. Do not mix them.
Use catch for fallback from failed lookup: `name = names.find(it != "") catch "none"`. `if let v = x { … } else { … }` runs
its first block with an optional's value when there is one; an optional isn't compared with `none`.
Use it or explicit lambda parameters in collection pipelines. A lambda's parameters may all carry types
(experimental, ADR 0116): `inc = (i: int) => i + 1`, `(a: int, b: int) => a + b`; all typed or none, no return type.
A lambda's parameters are names: read a tuple by field, `pairs.map(p => p.0)`.
Module constants (experimental, ADR 0116): `const QUBITS = 3`, `const TOL: float = 1e-9`, `export const BASES = "ACGT"`
at the top level; an `int`, `float`, decimal (`0.075d`; literals only, no arithmetic), `bool` or `str`, or with its type written an exact-width integer
(`const K: u64 = 13787848793156543929`, for hash multipliers past `int`), computed when compiling from literals, other constants
and operators, used as the value in place. Not assignable, not a pattern (use a guard `x if x == N`), and no local
may take its name.

### Records, maps and loops
```fastc
type Expense(category: str, amount: int)

fn main() {
    expenses = [Expense("food", 25), Expense("travel", 40), Expense("food", 15)]
    mut totals: {str: int} = {}
    for expense in expenses {
        totals[expense.category] = (totals.get(expense.category) catch 0) + expense.amount
    }
    for (category, amount) in totals.pairs().sort_by(p => p.0) do print(category, amount)
}
```
Expected output:
food 40
travel 40

### Collection pipeline
```fastc
fn main() {
    values = [1, 2, 3, 4, 5]
    result = values.filter(x => x > 2).map(x => x * 2).reduce(0, (acc, x) => acc + x)
    print(result)
}
```
Expected output: 24

### Defaults, named arguments, `with` and patterns

Defaults, named arguments, `with`, positional construction, methods from a type's module and
positional patterns are Preview (ADR 0070, ADR 0113).
```fastc
type Todo(id: int, title: str, done: bool = false)
type Cell = Num(v: int) | Text(s: str)

fn greet(name: str, greeting: str = "hello") -> str = "{greeting}, {name}"

fn main() {
    t = Todo(1, "milk")                # `done` takes its default
    print(greet("ada", greeting: "hi"), (t with (done: true)).done)
    print(match (Num(7), Text("x")) {
        (Num(id), Text(title)) => "{id} {title}"   # bare names match by position
        _ => "?"
    })
    for Todo(id, title, _) in [t, Todo(2, "eggs")] {   # a record always matches
        print(id, title)
    }
    Todo(title: first, done:) = t     # by name, some fields
    print(first, done)
}
```
Expected output:
hi, ada true
7 x
1 milk
2 eggs
milk false

- A parameter or field may have `= value`; those come last. A default can't
  read other parameters.
- Functions declared with `fn` take arguments by name after the positional
  ones, evaluated in the order written. Builtins, C functions and function
  values take them by position only.
- In a pattern, bare entries match by position and must list every field
  (`_` to ignore one). `Name(field: pat)` or `Name(field:)` matches by name
    and may list some fields. The two don't mix.
- A record pattern also unpacks in `for` and `=`, as a tuple pattern does
  (experimental, ADR 0055): `for Point(x, y) in points`,
  `for (i, Point(x:)) in points.enumerate()`, `Point(x, y) = p`,
  `mut Point(x, y) = p`; inside, only names, `_`, tuples and records.
  A variant of a sum or a literal might not match, so it is refused:
  `Circle(r) = shape` is "`Circle` is one variant of Shape, so this
  pattern might not match" — use `match`.
- A `match` arm is `pattern => value` or `pattern => { statements }`, one
  arm per line. An assignment needs the block: `Nl => { seen = true }`.
  In a `match` used as a value, a block arm gives its last line or
  leaves with `return`, `fail`, `break` or `continue` (Preview,
  ADR 0075, `fastc examples match-values`); a `match` on a line of its
  own ignores its arms' values. A block arm ending in a statement gives
  no value, so binding that `match` is refused. A valued `match`:

  ```
  label = match s {
      Circle(r) => {
          d = r * 2
          "across {d}"
      }
      Dot => "dot"
  }
  ```
  Names unpacked from a tuple take their types from the value:
  `(a, b) = pair()`, never `(a, b): (int, str) = …`. The same statement
  (Preview, ADR 0102, `fastc examples tuples`) assigns existing `mut` names and places,
  every value read before anything changes: `(a, b) = (b, a + b)`,
  `(xs[i], xs[j]) = (xs[j], xs[i])`, `(state, out) = step(state)`; no
  temporary is needed. `mut (a, b) = (0, 1)` declares both mutable.

- `x.f(a)` calls `f(x, a)` when `f`'s first parameter is `x`'s type. That
  covers functions visible here, plus the exported functions of the module
  declaring `x`'s type, or a type inside it (`[Route]`, `Route?`), without
  importing them. Builtin methods come first; two candidates are an error.

### Generic functions (Preview)
```fastc
fn largest[T: Ordered](xs: [T]) -> T? {
    mut best = xs.first()?
    for x in xs {
        if x > best {
            best = x
        }
    }
    best
}

fn first[T](xs: [T]) -> T? = if xs.count() == 0 then none else xs[0]

fn main() {
    print(largest([3, 9, 2]) catch 0, largest(["pear", "apple"]) catch "")
}
```
Expected output: 9 pear

Type parameters come in brackets after the name and are inferred from the arguments (what a lambda
argument returns counts), or from the expected result type. Or name them in the call, the bracket touching
the name (Preview, ADR 0058): `first[int]([])`, `xs.first[int]()`, `decode[Todo](text)?`. One used by
neither the parameters nor the result must be named: `fn zero[T]() -> int`, called `zero[int]()`. Constructors,
extern functions, function values and built-in methods take none (`Page[int](…)` is refused: annotate,
`p: Page[int] = Page(items: [])`). Constraints: `Eq` (`==`), `Ordered` (`<`,
implies `Eq`), `Hash` (map keys, implies `Eq`), `Show` (`print`, interpolation), and interfaces; `Encode` (written as
JSON), `Decode` (read from JSON) and `Data` (both) act through std.json and `Log` (operational diagnostics, independently of Show) through std.log, at those modules' levels; joined with `+`. A type gives some up after its
fields: `type Hash(text: str) without(Encode, Eq)` can be decoded but not sent or compared, and a type
holding one, `[Hash]` or a record with a `Hash` field, gives them up too (ADR 0062, Preview).
A generic body may only do what its constraints allow, and its errors are reported once, at the
declaration; each set of type arguments is compiled as one copy, at most 1000 per function. A generic
function isn't a function value (wrap it: `x => first(x)`).

### Generic types (Preview)
```fastc
type Page[T](items: [T] = [], next: int? = none)

type Tree[T] = Leaf | Node(children: [Tree[T]], value: T)

fn size[T](t: Tree[T]) -> int {
    match t {
        Leaf => 0
        Node(children, _) => 1 + children.map(c => size(c)).sum()
    }
}

fn main() {
    p = Page(items: ["a", "b"])
    empty: Page[int] = Page()
    t = Node(children: [Node(children: [], value: 2)], value: 1)
    print(p.items.count(), empty.items.count(), size(t))
}
```
Expected output: 2 0 2

Type arguments are inferred when a value is built; write them in a type (`Page[int]`) when nothing
else says, as for `Leaf` or `Page()`. Each type parameter must appear in a field. A type can't hold
itself directly: put recursive parts in an array.

### Interfaces and shared function names

Interfaces and shared function names are Preview (ADR 0058; ADR 0070, ADR 0119).
```fastc
interface Shape {
    fn area(self) -> float
}

type Circle(r: float)
type Square(side: float)

fn area(c: Circle) -> float = 3.0 * c.r * c.r
fn area(s: Square) -> float = s.side * s.side

fn total[T: Shape](xs: [T]) -> float = xs.map(s => s.area()).sum()

fn main() {
    print(total([Circle(r: 1.0)]), total([Square(side: 2.0), Square(side: 3.0)]))
}
```
Expected output: 3.0 13.0

Functions in one module can share a name when their first parameters have different types; calls
choose by the first argument. A type satisfies an interface when functions with its names take the
type first, in the type's module (exported) or the interface's module; there is no `impl`. An
interface is only a constraint: `x: Shape` is an error, so use a sum type for a mix of shapes. A
shared name isn't a function value: wrap it, `s => area(s)`. Both modules providing one function is an
error, and a satisfying function can't be generic.

### Operators for your types (experimental)
```fastc
type Complex(re: float, im: float)

fn add(a: Complex, b: Complex) -> Complex = Complex(a.re + b.re, a.im + b.im)
fn mul(a: Complex, b: Complex) -> Complex = Complex(a.re * b.re - a.im * b.im, a.re * b.im + a.im * b.re)
fn neg(a: Complex) -> Complex = Complex(-a.re, -a.im)

fn sum[T: Add](xs: [T], zero: T) -> T {
    mut total = zero
    for x in xs {
        total += x
    }
    total
}

fn main() {
    i = Complex(0.0, 1.0)
    mut z = Complex(1.0, 1.0)
    z = z * z + i
    print(z, -(z + Complex(1.0, 0.0)), i * i == Complex(-1.0, 0.0))
    print(sum([z, i], Complex(0.0, 0.0)), sum([1, 2, 3], 0))
}
```
Expected output:
Complex(re: 0.0, im: 3.0) Complex(re: -1.0, im: -3.0) true
Complex(re: 0.0, im: 4.0) 6

Experimental (ADR 0120). `a + b`, `a - b`, `a * b`, `a / b`, `a % b` and `-a` on a record or sum type call
`add`, `sub`, `mul`, `div`, `rem` and `neg`: functions of the type's own module (exported for other
modules) taking and giving values of the type, not generic and without `mut` parameters. They compile
to direct calls the C compiler inlines, as fast as arithmetic written on the fields. One may fail
(`fn div(a: Ratio, b: Ratio) -> Ratio fails DivideByZero`): write `(a / b)?` or `catch`. `x += y` works on a
variable or a field (`p.pos += p.vel`), not on `xs[i]` (write `xs[i] = xs[i] + v`). Both operands have one
type: `v * 2.0` is refused, so name a function (`fn scale(v: Vec2, k: float) -> Vec2`, `v.scale(2.0)`).
`==` and `!=` already compare records field by field and can't be redefined; records have no `<`.
`Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` are constraints: numbers satisfy them where the operator keeps
their type (ints have no `Div`, since `/` on ints gives a float; floats have no `Rem`), records with
their functions, if those can't fail.

### Error sets as type parameters (Preview)
```fastc
type Busy(tries: int)

fn retry[T, E](times: int, attempt: fn() -> T fails E) -> T fails E {
    if times <= 1 {
        return attempt()?
    }
    attempt() catch _ => retry(times - 1, attempt)?
}

fn flaky() -> int fails Busy {
    fail Busy(1)
}

fn main() {
    print(retry(3, flaky) catch e => e.tries)
}
```
Expected output: 1

A type parameter in `fails` stands for the errors of the functions given for it; `E | F` joins two
sets, also as a type argument (`Step[S, E | F]`, `retry[int, Busy | Gone](…)`) or a parameter's type
(`e: Busy | Gone`); only records and sums are errors (`Step[int, int]` is refused). It can't be empty
yet: pass something that can fail.

### Routes (experimental)
```fastc
import std.http.{get, handle, text, problem, Request, Response, Route}

type Missing(id: int)
type Db(name: str)

fn show(db: Db, id: int) -> Response fails Missing {
    if id > 10 {
        fail Missing(id)
    }
    text(200, "task {id}")
}

fn search(db: Db, q: str, page: int = 1) -> Response = text(200, "{q} page {page}")

fn routes() -> [Route[Db, Missing]] = [get("/{id}", show), get("/search", search)]

fn main() {
    for (path, query) in [("/tasks/3", ""), ("/tasks/42", ""), ("/tasks/search", "q=milk&page=2")] {
        r = Request(method: "GET", path: path, query: query, headers: [], body: [])
        res = handle(routes().mount("/tasks"), Db(name: "app"), e => problem(404, "no task {e.id}"), r)
        print(res.status)
    }
}
```
Expected output: 200, 404, 200, one per line

A handler takes the state first; each other parameter comes from the path (named in the pattern:
`str` or `int`), the query (`str`, `int`, `float`, `decimal[P, S]`, `bool`, optional, default or array), a `Header`,
a `Cookie`, the `Request`, or, last in a `post`, `put`, `patch` or `query` route, the body: a data
type decoded from JSON (415 for another content type, 400 when it doesn't decode), or `body: str` /
`body: [byte]` raw; each checked when compiled. It returns a `Response`, a data value (200 JSON), or
nothing (204), e.g. `fn create(db: Db, input: NewTask) -> TaskView fails SqlError`.
`openapi(routes, title: "Tasks")` is the OpenAPI 3.1 description of a table as served (paths with
mounts, parameters, bodies, results and their schemas with `json(…)` options), written when compiled:
the table must be built from route calls, `mount`, `through`, `allow`, `flatten`, `same_origin()`, `cors(…)` and
functions returning one (a function taking a table and wrapping it is followed into), and the title written out.
`fastc docs --openapi app.fc` prints it for the routes `app.fc` passes to `serve`, from checking alone: nothing runs.
A table's type lists every error its routes can fail with. Serve with `serve(routes: …, state: () =>
open_db()?, errors: respond, port: 8080)`; `.mount("/p")`, `.through(guard)` and `[a, b].flatten()`
combine tables, and a table written inline under them, `.same_origin()` or `.cors(…)` takes the type of the
table the call is expected to make (behind `.through(signed_in)`, routes taking what `signed_in` makes), so its
handlers that can't fail are taken; a method and path routed twice, or two patterns matching the same paths, is an error
when compiled, and so is a `mut` table. Responses: `text`, `redirect("/tasks")` (303; a path on this site only, as
`html.local_url` checks, else 500; `redirect(url, external: true)` for another site, with `url` checked
against your own list when it comes from the request), `created("/tasks/7")`,
`problem(409, "Title taken", detail: …)`, `file("static/app.css")`, `.header(name, value)`,
`.cookie("session", token, max_age: 3600)` (`Secure`, `HttpOnly`, `SameSite=Lax`, `Path=/` unless
named arguments say otherwise) and `.etag("v1")` (304 when `If-None-Match` lists it); `files("/static",
"public")` is a route serving a folder, with ranges. Both send the file from disk as the client reads, never holding it:
the answer's `file` names the file opened and `res.body` is empty, so a test reads `res.body_bytes()` (the file, whole).
A path parameter decoded to a value that could climb
(a `.` or `..` segment, a leading `/`, a `\`, a control character) is answered 404, so `file("public/{name}")` stays in `public`;
`files` also answers 404 for a symbolic link and anything but a regular file. A query parameter is not confined: it is
the client's text (`?name=../secret` gives `"../secret"`), so never build a file path from one; take a path parameter, or
check `fs.canonical(path)` starts with the folder's canonical path and `/`. A response header
that can't be sent (a control character other than tab, such as a line break from the request in `redirect(next)`, a
name the server writes itself: `content-length`, `transfer-encoding`, `connection`, `keep-alive`, `upgrade`, `te` or
`trailer`, or a cookie whose name isn't a token or whose value isn't RFC 6265 cookie octets: no space, `"`, `,`, `;`, `\` or non-ASCII, so encode such text) is answered 500, logged as 500, and the server goes on. `routes.same_origin()` refuses unsafe requests
from other sites with 403; `routes.cors(origins: ["https://app.example"], credentials: true)` answers
preflights.

### Guards and roles (experimental)
```fastc
import std.http.{Request, Response, Route, Bearer, AuthError, get, handle, problem, text}

type Db(name: str)
type NotFound(id: int)
type Viewer(db: Db, name: str) sealed

fn signed_in(db: Db, token: Bearer) -> Viewer fails AuthError {
    if token.token.reveal() != "t1" {
        fail Unauthorized
    }
    Viewer(db: db, name: "ada")
}

fn me(v: Viewer) -> Response = text(200, v.name)

fn private() -> [Route[Viewer, NotFound]] = [get("/me", me)]

fn routes() -> [Route[Db, NotFound]] = private().through(signed_in)

fn respond(e: NotFound) -> Response = problem(404, "No {e.id}")

fn main() {
    for token in ["", "Bearer t2", "Bearer t1"] {
        res = handle(routes(), Db(name: "app"), respond, Request(method: "GET", path: "/me", query: "", headers: [("authorization", token)], body: []))
        print(res.status)
    }
}
```
Expected output: 401, 401, 200, one per line

A guard passed by name to `.through` is checked like a handler: after the state, its parameters come
from the request (`token: Bearer` reads `Authorization: Bearer …`, `session: Cookie`, a `Header`, the
query), and a missing one is 401. A `Bearer`'s `token` and a `Cookie`'s `value` are `Secret[str]`
(std.secret, ADR 0063): they can't be logged, sent or compared, print as `Secret(…)`, and
`.reveal()` gives the text. It returns the state its routes take. `AuthError` (`Unauthorized`,
`Forbidden(reason: …)`, std.http) from a guard or handler is answered where it's raised, 401 with
`WWW-Authenticate` or 403, so tables and `errors` don't list it. `routes.allow(v => v.admin)` answers
403 when the rule fails. `sealed` after a type's fields (ADR 0062) lets only its own module build
one, so a handler taking a `Viewer` knows this module's guard made it. `openapi` lists each guarded route's `security` and scheme. Guarded answers get
`Cache-Control: no-store` and `Vary` unless the handler set them, and `serve` refuses to start if a
cookie-guarded `POST`, `PUT`, `PATCH` or `DELETE` route isn't under `same_origin()`.

HTML forms and server actions (experimental, ADR 0076 section 6) are library functions, not
syntax. `input: NewTodo = r.form()?` (std.http) reads an `application/x-www-form-urlencoded`
body as the type, with the decoders JSON uses: `check`s and `writable:` rules apply (`form_for(r, v)`
gives the viewer; `form` refuses a type with rules at compile time), numbers use JSON's grammar,
an unchecked box is `false`, a repeated name is an array, an empty optional is none, and errors are
`FormError(field:, message:)`. `import std.action`: put `action.field(action.token(key, session.value))`
in the form, then `action.read(r, key, session.value)` refuses another site's form and a missing,
expired or other-session token before reading it. A `transaction db as tx { apply(tx, input)? }` block
keeps all of an action's writes or none (its last line may be its value), and `claim(tx, key)`
inside it makes the action run once per key. Answer success with `redirect(path)` (303) and failure by showing the form again.

### Passwords, tokens and secrets (experimental)
```fastc
import std.secret.{Secret}
import std.auth.{hash_password, verify_password, new_key, sign, unsign}
import std.crypto.{CryptoError}

type User(id: int, password_hash: Secret[str])

fn main() fails CryptoError {
    u = User(id: 1, password_hash: Secret(value: hash_password("correct horse")?))
    print(verify_password("correct horse", u.password_hash.reveal()), u)
    key = new_key()
    print(unsign(key, sign(key, "user:1", purpose: "session", lasts: 3600), purpose: "session"))
}
```
Expected output: `true User(id: 1, password_hash: Secret(…))`, then `user:1`

std.auth (ADR 0061): `token()` (32 random bytes, base64url; `bytes:` at least 16), `hash_password(p)?`
(fails with `CryptoError` without memory)/`verify_password` (false for a hash over 64 MiB, 8 passes,
8 lanes or 256 bytes)/`needs_rehash` (Argon2id, PHC strings), `sign(key, value, purpose: "session", lasts: seconds)`
(saturating expiry arithmetic)/`unsign(key, s, purpose:) -> str?` (HMAC-SHA256 over the purpose too, under a
`Secret[[byte]]` subkey derived from `key`, rejecting malformed tag lengths before HMAC;
`unsign([new, old], …)` for rotated keys; `new_key()`, `key_of(text)` which zeroizes even rejected short keys,
`key_text(key)`). std.crypto:
`same(a, b)` (constant time: compare secrets with it), `sha256(x)`, `hmac_sha256(key, data)`, `blake2b(x, size: 64)`, `argon2id(password, salt,
memory_kib:, passes:, lanes: 1, size: 32)`, `random_bytes(n)`, `hex(b)`, `unhex(s) -> [byte]?`; `x` is
`[byte]` or `str`; bad parameters fail with `CryptoError`. `Secret[T]` isn't data, so a record holding one can't be
encoded or sent; `==` on it is an error; print shows `Secret(…)`; read it with `.reveal()`. In native builds the
compiler and runtime zeroize `Secret[T]` stack slots, parameters, temporaries, resumable task frames and tracked
heap buffers (on drop, resize, COW clone, slice, region exit and task cancellation) via an un-eliminable wipe,
assert zero live secret allocations at exit in `--debug`, and redact `Secret` operands in failing `assert` output;
in Browser/WASM builds linear memory is wiped with volatile byte stores (WASM value stack and JS host copies are outside it).

### JSON (experimental)
```fastc
import std.json.{encode, decode, JsonError}

type Shape = Dot | Box(w: int, h: int)
type Todo(id: int, title: str, note: str?, done: bool = false, shape: Shape = Dot)

fn main() fails JsonError {
    text = encode(Todo(id: 1, title: "milk", note: none, shape: Box(w: 2, h: 3)))
    print(text)
    back: Todo = decode("""{"id": 2, "title": "eggs"}""")?
    print(back.title, back.done, back.shape)
}
```
Expected output: `{"id":1,"title":"milk","note":null,"done":false,"shape":{"type":"Box","w":2,"h":3}}`, then `eggs false Dot`

To check JSON, decode it into the type it should be and compare values, not text: records, arrays and
optionals compare with `==` field by field, and a failing `assert` shows both sides.

`encode` and `decode` work for any data type: numbers, `bool`, `str`, `[byte]` (base64), and arrays,
optionals, tuples, records, sum types and `{str: T}` maps of those. `decode` takes its type from where
the result goes (`back: Todo = …`); without one it's an error. Records are objects by field name;
absent optional fields are `none` and absent fields with defaults take them; unknown keys are ignored.
A variant without fields is its name; one with fields is an object with `"type"`. `encode` needs `?`
only for a type holding a float (NaN has no JSON form). Errors are `JsonError(at, message)`, `at` a
byte offset. Generic functions take `[T: Data]`. In std.http, `json(201, todo)` encodes and
`input: NewTodo = r.json()?` decodes the body.

### Views (experimental)
```fastc
import std.json.{encode}

type User(id: int, email: str, password_hash: str, created_at: int)
type UserView(id: int, email: str, created_at: int, note: str?) json(case: camel, omit_none)

fn main() {
    u = User(id: 1, email: "ada@x", password_hash: "secret", created_at: 9)
    print(encode(UserView(...u, note: none)))
}
```
Expected output: `{"id":1,"email":"ada@x","createdAt":9}`

A view is a record listing what an API sends (ADR 0060). `T(...value, field: …)` builds one from a
record of another type: each field not written out comes from `value`'s field of the same name and
type, others are left behind. `json(…)` after the fields takes `case: camel` (or `pascal`, `kebab`),
`rename: [title: "name"]`, `skip: [field]` (decoding uses its default), `omit_none` (leave out `none`
fields) and `deny_unknown` (decoding refuses other keys); the clause may start on the next line,
indented. `visible: [email: owner_or_admin]` (ADR 0061) names a function per field, `fn(v: Viewer) ->
bool` or `fn(v: Viewer, u: UserView) -> bool`; such a type, or one holding it, is sent as
`json(200, view, viewer: v)` or `encode(view, viewer: v)` (an error without), a refused field left out
and unknown to `only:`; a spread into another type takes such a field only when that type has a rule for
it (write it out, `Row(...u, email: u.email)`, to show it); a data handler sends it with its state as the viewer. `writable: [role: admin]`
on a body's type answers 403 when the body sets `role` (even to `null`) and the rule, `fn(v: Viewer) ->
bool`, refuses the handler's state; outside a route, `decode(text, viewer: v)` fails with std.json's
`NotWritable(field)`. `json(200, view, only: fields)` with a
handler parameter `fields: [str] = []` sends only the keys a client names (`?fields=id,title`); a
name outside the view is a 400, and `encode_only(value, names)` does the same without HTTP.
`sealed` and `opaque` (Preview, ADR 0062) go after a type's fields, before `json(…)`:
outside its module (its file) a `sealed` type isn't built, spread into, changed with `with` or field by field,
or decoded (decoding follows std.json's level), unless `json(check: valid)` names its module's `fn valid(m: Money) -> str?`, whose
reason refuses a decoded one (a 400 for a body), or `-> Refusal?` (std.json's `Refusal(field:, message:)`) to
name the input refused, so a form's `JsonError` says `qty: must be at least 1`; an `opaque` type isn't read, matched on its fields,
spread from or converted to or from JSON, and prints as `T(…)`. `type Tag(text: str) sealed literal` (Preview):
where a Tag is expected, a string literal without `{…}` holes makes one in any module; a `str` value or a
string with holes is refused, so text built at run time goes through a function of its module. std.secret's `Secret` is
`opaque without(Data, Eq, Hash, Log)`. Logging with std.log is in section Output and logging. std marks what the compiler knows `builtin fn`, `builtin type` or
`= builtin`; programs and packages can't, so don't write `builtin`. Beside std.http, import
`std.json.{encode, decode}`: the module name `json` would clash with std.http's `json`.

### Function values (Preview)
```fastc
type Route(path: str, handler: fn(str) -> str)

fn greeter(greeting: str) -> fn(str) -> str = name => "{greeting}, {name}"

fn main() {
    routes = [Route("/hi", greeter("hi")), Route("/shout", s => "{s}!")]
    for r in routes {
        print(r.path, r.handler("ada"))
    }
}
```
Expected output:
/hi hi, ada
/shout ada!

`fn(A) -> R` types work in locals, fields, arrays, maps, optionals (`(fn(int) -> int)?`) and returns.
A lambda or a function's name becomes a value where that type is expected; `f = double` also works.
Lambdas read the variables around them, copied when the value is made (a `mut` parameter's value
too), and can't change them. Call a value through a name or a field: `f(x)`, `r.handler(x)`; bind
anything else first. The arguments are evaluated left to right, then the function runs. Function values
print as their type and can't be compared, copied with `.copy()` or used as map keys; what they capture
is released with them (`fastc examples handlers`). A function type can fail:
`fn(str) -> int fails ParseError` (Preview, ADR 0054). Failing
functions fit it, and so do functions failing with fewer errors or none; a lambda made for it may use `?`
and `fail`. Calls through it need `?` or `catch`, like direct calls. Refused for now: a module's function
as a value (`x => m.f(x)` instead), and a function holding another of its own type, like
`x => f(x) + 1` with `f: fn(int) -> int`.

### Exact decimals (experimental)
`decimal[P, S]` (ADR 0086) holds P digits (1 to 38), S of them after the point, exactly; never through a float.
- Literals: `0.075d`, `12d` (no exponent, no `.5d`); without the `d` where a decimal is expected or beside one:
  `price: decimal[18, 2] = 149.95`, `price * 3`, `price > 100`. A bare `rate = 0.075` is a `float`.
- `a + b`, `a - b`, `a * b` with decimals and integers are exact, and the result's type is wide enough to hold them
  (`decimal[18, 2] * decimal[3, 3]` is `decimal[21, 5]`); past 38 digits is a compile error: narrow a side first.
- Fewer digits after the point always name how: `x.round(scale: 2, mode: HalfEven)` (or `HalfUp`, `HalfDown`, `Up`,
  `Down`, `Ceiling`, `Floor`). There is no `/`: `x.div(3, scale: 2, mode: HalfUp)`; `checked_div` gives an optional.
- A wide result into a narrower type: `x.fit(18, 2)` panics when it doesn't fit, `x.checked_fit(18, 2)` gives `none`.
  So an accumulator is `total = (total + x).fit(18, 2)`, not `total += x`; `xs.sum()` adds an array exactly.
- `text.to_decimal(18, 2)` gives an optional: `none` for too many digits, an exponent, spaces or no number.
  `n.to_decimal(18, 2)` from an int, `d.units()` the int count of 10^-S (at most 18 digits), `d.to_float()` (inexact),
  `abs`, `min`, `max`. Printing keeps the scale: `2.50`. Map keys, sorting, records and generics work.
- JSON (also forms, `process.options()`, HTTP bodies and query parameters) is exact: `encode` writes the number `149.90`,
  `decode` reads a number's text, `1.5e2` too, and fails when the type can't hold it exactly. A JSON string is refused.
- Refused: a float with a decimal in any operator (`x.to_float()` first), and for now SQL parameters and rows, path
  parameters, `extern` and std.memory blocks: carry a `str` with `to_decimal`, or `units()`.

## Tests (Preview)
```fastc
fn add(a: int, b: int) -> int = a + b

fn main() {
    print(add(2, 3))
}

test "adds" {
    assert add(2, 3) == 5
    assert add(-1, 1) == 0, "zero in the middle"
}

test "past the end panics" panics "out of bounds" {
    xs = [1, 2]
    print(xs[xs.count()])
}
```
Expected output of fastc run: 5. fastc test app.fc prints `2 passed, 0 failed, in 1 file (…)`.

`test "name" { … }` sits at the top level of any file and sees its private functions; `run` and
`build` leave tests out, `check` checks the file's tests. `assert cond` or `assert cond, message`
panics when false; for `==`, `!=`, `<`, `<=`, `>`, `>=` the report shows both sides' values. `?`
works in a test: an error fails it, its report naming the error's type instead of writing it out
when the type isn't `Show` and `Log`, as for an error leaving `main`. Each test runs in its own process, in debug mode (sanitizers
and leak tracker) unless `--release`; `--filter text`, `--timeout seconds` (default 10) and `--json`.
`--verbose` (`-v`) lists every test with its time, then the three slowest. A module name selects
its file as `import` finds it: `fastc test geo.shapes` runs geo/shapes.fc. To test that a call
fails (Preview, ADR 0093): `assert parse_price("1.2.3") fails BadPrice`, `assert reserve(9) fails
Busy(9)`, or a bare `fails` for any error, with an optional `, message`. The pattern is a `match`
pattern for the error (bind nothing: write `_`; for an opaque error type from another module, the type alone, `fails Bad`,
since `Bad(_)` would match its fields); the call must be one that can fail, with no `?`. The
report says what happened instead: `returned: 120`, `returned: nothing`, or `failed with: Gone(…)`.
Cases (Preview, ADR 0093): `test "adds" for (a, b, want) in [(1, 2, 3), (2, 2, 4)] { assert add(a, b)
== want }` runs each element as a test of its own process, named `adds [2]`, located at its row, its
failure ending with `case: (2, 2, 4)`; `--filter "adds [2]"` runs one. The cases are an array literal
written there, at least one, bound as a `for` binds (names, `_`, tuples and records); `panics "text"` may follow.
An empty `[]` in one row takes its type from the first row that says it: `[([1], 1), ([], 0)]`, as in
any array literal; a later row that disagrees is refused where it does.
Properties (experimental, ADR 0101): a test with parameters, `test "reverses" (xs: [int]) { assert
rev(rev(xs)) == xs }`, runs on 100 generated arguments (`--inputs n` for more), small ones first and
edges often (0, -1, the type's ends, `""`, `[]`, `none`, characters of two to four bytes; no NaN). Any
type built from numbers, `bool`, `str`, arrays, tuples, maps, optionals, records and sums works;
functions, handles, memory blocks and sealed or opaque types (`Secret`) are refused: take what they're
made from and make them in the body. A bare `return` skips an input; skipping over 90% fails. A failure
shows `input: xs = [3, 1]` and `after 12 inputs; replay with --seed 9183746`; `--seed n` repeats a
run, and `--json` adds `"seed"` and `"input"`. Not yet: shrinking, so the input shown is the first
that failed, not the smallest; `panics` on a property; `u64` above `i64`'s maximum.
Finding no tests is a failure. `assert` is a keyword; `test`, `panics` and `fails` are not.
Tests may live in their own file (`books_test.fc` importing `books.{routes, errors, Book}`, no `main`);
`fastc test .` runs every file under the folder.

Test HTTP routes in process: `handle(routes(), state, errors, Request(method: "GET", path: "/books/1",
query: "", headers: [], body: []))` answers one request through the table, with no socket or server.
Decode the body into the record it should be, `got: Book = decode(res.body.to_str()?)?`, and compare
with `==`; send JSON bodies as raw strings with a `content-type: application/json` header. Recipes
`route_tests` and `library_api` do this; a test can open SQLite at `":memory:"`.

## Output and logging (experimental)
`print(…)` writes the program's results to stdout; `eprint(…)` writes a line for a person to stderr
(usage text, a command-line tool's fatal error). A service's operational events go through std.log.
Experimentally (ADR 0063), `import std.log`, then
`log.info("charging {account.id} {amount}", event: "payment.charge")`: the message is a string
written out, each hole a name or field path whose type is `Show` and `Log`, and no path may pass
through a type that isn't `Log` (write `id = card.id`, then `{id}`). Opaque types, records with
`visible:` rules and types declared `without(Log)` aren't `Log`, std.http's `Request` included
(`method = r.method`, then `{method}`); `without(Show)` stops printing too.
`panic("…")` holes need `Log`, and nothing else can be named `panic`. Lines go to stderr as JSON, or text on a terminal;
`FASTC_LOG_FORMAT=json` or `text` chooses. The default level is `info`; `FASTC_LOG=warn,billing=debug` sets it, by module too.
Under `serve(routes, …)` each line also carries `request_id`, `trace_id` (from `traceparent` when
valid), `span_id` and `route` (the pattern, never the path, its first 255 bytes); each request writes an `http.request`
access line (`FASTC_LOG=std.http=warn` turns it off), problems include `request_id`, and a panic is an
`error` event named `panic`. An enabled call allocates nothing; a pipe that can't keep up loses whole
lines, counted as `"dropped"` on the next; `FASTC_LOG_MAX_FIELD` (2048), `FASTC_LOG_MAX_EVENT` (8192)
and `FASTC_LOG_BUFFER` (65536) set the limits in bytes. A project's `fastc.toml` may set these as
`[log]` `level`, `format`, `max_field`, `max_event` and `buffer`, which the environment overrides;
`fastc build --log warn` (or `[log] remove_below = "warn"`) leaves `debug` and `info` calls out after
checking them. `fastc docs --logs app.fc` lists every event with its fields' types, without running;
add `--check-index` to fail when a key is written as two JSON kinds.

## Data parallelism: std.par (experimental)
`import std.par` (ADR 0117, slices P0 and P1) runs pure work on several threads with the same
result, output and failure at every thread count. `par.map(xs, f)`, `par.map_indexed(xs, (i, x) => …)`
and `par.tabulate(n, i => …)` give `xs.map(f)`'s array; `par.sum(xs)` adds `[float]` in a fixed
order (blocks of 4,096, eight accumulators, a pairwise tree: not `xs.sum()`'s bits) and integers
exactly (a panic only if the total doesn't fit); `par.reduce(xs, identity, (a, b) => …)` and
`par.map_reduce(xs, identity, x => …, (a, b) => …)` combine leaves of `chunk:` elements (default
`max(1, ceil(n / 4096))`) in a pairwise tree, so a float result can differ in its last bits from
`xs.reduce(…)` but never between runs.

```fastc
import std.par

type Stats(count: int, total: int)

fn steps(n: int) -> int {
    mut k = n
    mut s = 0
    while k > 1 {
        k = if k % 2 == 0 then k // 2 else 3 * k + 1
        s += 1
    }
    return s
}

fn main() {
    xs = par.tabulate(10000, i => i + 1)
    lengths = par.map(xs, steps)
    print(lengths[26], par.sum(lengths), lengths == xs.map(steps))
    limit = 100
    stats = par.map_reduce(lengths, Stats(count: 0, total: 0), s => Stats(count: if s > limit then 1 else 0, total: s), (a, b) => Stats(count: a.count + b.count, total: a.total + b.total))
    print(stats)
}
```

Expected output:
111 849666 true
Stats(count: 3748, total: 849666)

The work function is a lambda or a function's name, never a function value. Workers (it and every
function it calls) may only compute plain values (numbers, `bool`, `byte`, records, tuples,
optionals and sum types of them), read captured values and arrays of plain values, call std.math,
panic and fail; the checker refuses, naming the call chain, `print`, std.log, C calls (std.time's
clocks, files, sockets), strings, arrays or interpolation built in a worker, a captured `str` or
handle, changing a captured variable or passing it as `mut`, `region` and a nested `par` call.
A failing worker (`x => parse(x)?`) makes the call fail; `?` or `catch` it. The failure reported is
the lowest index's, a panic with the sequential program's message, whichever thread met it first.
`FASTC_THREADS` (1 to 1024; anything else exits 2 before `main`) sets the threads; the default is
the CPUs the process may use (affinity and cgroup v2 `cpu.max`), 1 in a `serve_workers` child.
Under 8,192 elements a call runs on the calling thread, same result; so does a pool whose threads
couldn't start (a memory limit; stderr says so once). Every call takes `threads: t` (at most t
threads, the caller included; below 1 panics), and every call but `par.sum` takes `chunk: c`, the
fewest elements per piece: with it, fewer than two pieces run on the calling thread, so
`par.tabulate(500, i => simulate(i), chunk: 1)` spreads 500 slow elements, and a large chunk keeps
many cheap ones together. A map's `chunk:` changes only the speed; a reduction's is its leaf size,
part of a float result. A call in a request handler
runs on that worker; `serve_workers` refuses to fork once a call has started threads (serve first,
or `FASTC_THREADS=1`). Not yet: in-place forms, `buckets`, counted elements (P2 to P4).

## Common mistakes

These are forms that agents wrote in trials, each shown correctly in one checked program:

```fastc
import std.http.{get, handle, json, text, problem, Request, Response, Route}

type NotFound(id: int)
type Item(id: int, name: str)
type Db(items: [Item])

fn find(db: Db, id: int) -> Item fails NotFound {
    # An optional (`find` gives `Item?`): `catch` turns `none` into the error.
    item = db.items.find(it.id == id) catch fail NotFound(id)
    item
}

fn size(n: int) -> str fails NotFound {
    match n {
        0 => "none"
        1 => "one"
        _ => fail NotFound(n)
    }
}

fn show(db: Db, id: int) -> Response fails NotFound {
    item = find(db, id)?
    json(200, item).header("cache-control", "no-store")
}

fn health(db: Db) -> Response = text(200, "ok")

fn items() -> [Route[Db, NotFound]] = [get("/items/{id}", show)]

fn checks() -> [Route[Db, NotFound]] = [get("/health", health)]

fn main() {
    db = Db(items: [Item(id: 1, name: "pen"), Item(id: 2, name: "ink")])
    routes = [items(), checks()].flatten().mount("/api")
    for path in ["/api/items/2", "/api/items/9", "/api/health"] {
        r = Request(method: "GET", path: path, query: "", headers: [], body: [])
        res = handle(routes, db, e => problem(404, "no item {e.id}"), r)
        print("{res.status} {res.headers.count()}")
    }
    print((find(db, 9) catch Item(id: 0, name: "none")).name)
    print(size(1) catch "many")
    print("{7 / 2} {7 // 2} {7 % 2}")
    print("hé".bytes().count())
}
```
Expected output: `200 2`, `404 1`, `200 1`, `none`, `one`, `3.5 3 1`, `3`, one per line

- `_ => fail NotFound(n)` is an arm that leaves (ADR 0082; compilers up to 0.2.2 refused it and
  needed `_ => { fail NotFound(n) }`). A jump is still not a value elsewhere: `v = if x then continue
  else 1` is refused.
- `'text'`: single quotes make one byte (ADR 0082), so `'ab'` is refused ("strings use double
  quotes") and `'é'` too (two bytes in UTF-8). Compare bytes with byte literals, not codes:
  `s.byte_at(i) == '{'`, not `s.byte_at(i).to(int) == 123`.
- `catch e => { … }` is refused: a block handler has no `=>`, `catch e { … }` (ADR 0082).
- `x = list.find(…)?` on an optional in a function that fails: "`?` passes `none` up, but `find`
  returns Item". Turn `none` into an error with `catch fail NotFound(id)`.
- `find(db, 9) catch Item(…).name`: the fallback is everything after `catch`, `.name` included
  ("expected Item, found str"). Put the `catch` in parentheses: `(find(db, 9) catch Item(…)).name`.
- `half: int = 7 / 2`: "`/` always gives a float". `//` divides integers and `%` is its
  remainder, both Euclidean: the remainder is never negative, so `7 // -2` is `-3` and `-7 // 2` is `-4`.
- `[items(), checks()].mount("/api")`: "`.mount` takes one array". Join route tables with
  `.flatten()` first; `.through(guard)` is the same.
- `json(…)` is a `Response`, so `.header(…)`, `.cookie(…)` and `.etag(…)` follow it. It fails
  (`JsonError`) only for a type holding a float, which can be NaN or infinite.
- A string's UTF-8 bytes are `s.bytes()` (`[byte]`); `s.byte_count()` is their number, and
  `s.count()` counts characters.
- `s.upper()` and `s.lower()` follow Unicode, with no locale (`"straße".upper()` is `STRASSE`; a
  final `Σ` lowers to `ς`), so the byte count can change. Protocol text (header names, schemes)
  uses `s.ascii_lower()` and `s.ascii_upper()` (experimental, ADR 0122), which change ASCII letters only.
  Don't compare identities (user names, emails, allowlists) with `upper()`/`lower()`: other
  letters fold into ASCII (`"admın".upper()` is `ADMIN`, the Kelvin sign lowers to `k`); compare exactly or with
  `ascii_lower()`.
- Arrays, strings and maps have `.count()`, not `.len()`.
- `decode("{{\"id\": 2}}")`: write JSON as a raw string, `decode("""{"id": 2}""")`.
- Comparing a response body with JSON text: decode it into its record and use `==`, as in recipe `route_tests`.
- `decode(res.body.to_str())`: `to_str()` can fail (`InvalidUtf8`); write `decode(res.body.to_str()?)?`.
- `headers = if body == "" then [] else [("k", "v")]`: "can't tell the element type of `[]`"; write
  `headers: [(str, str)] = …`.
- `argv.get(i)` on an array: arrays have no `get`; check `i < argv.count()`, then `argv[i]`.
- Starting a server, or `curl`, to test a route: call `handle(routes(), state, errors, request)` in a `test`.
- A predicate using a variable of the function that splices it: "predicate `p` sees only its parameters";
  add a parameter and pass the value at the `@{…}`. `export predicate` is refused; declare it in each module.
- `return` (or `break`) inside a `transaction` block: "`return` can't leave a `transaction` block"; give the
  block a value, `x = transaction db as tx { … }`, and return after it. A `?` after the block is refused too:
  the block passes its errors on by itself.
- `db` inside `transaction db as tx { … }`: use `tx`; `db` is refused, and another binding of the same
  connection fails with `InTransaction` when run.
- `tx.run(…) catch …` inside a block: the failed statement aborted the transaction; let it pass on, or put it
  in a nested `transaction tx as inner { … } catch e => …`, a savepoint.
- `sleep(…)`, or a call reaching it, inside a `transaction` block: "may suspend inside a `transaction` block";
  while it waits the connection is held and other requests using it fail. Sleep before or after the block.
- `db.update[Book](id)` with no field: "`update[Book]` sets no field"; name what changes,
  `db.update[Book](id, title: t)`. Naming the key or a generated column is refused too.
- `db.insert[Book](title: t)` leaving out a nullable column: "`insert[Book]` doesn't give `note`"; write
  `note: none`. Only columns with a `DEFAULT`, generated ones and the rowid key may be left out.
- `type Book(…) table books` in a project without migrations: refused; a `table` record needs the schema.
- `connect(url)` from std.postgres without `[database.main] engine = "postgres"` in fastc.toml: "`connect` opens a
  PostgreSQL database, and the program's one database, `main`, is SQLite's". `open` on that database is refused too.
- `connect(Secret(value: "postgresql://…?sslmode=require"))`: refused, "sslmode=require doesn't verify the server";
  drop `sslmode` (verify-full is the default) and add `sslrootcert=` for a private CA. Local development without
  TLS is `connect(url, insecure_local: true)`.
- `import std.sqlite.{Db, SqlError}`: "std.sqlite has no `SqlError`"; `Sql`, `SqlError`, `Value`, `trusted`,
  `contains` and `retryable` are std.sql's: `import std.sqlite.{Db, open}` and `import std.sql.{SqlError}`.
  An error the language has no kind for is `Engine(code, message)`, not `Other`: `Other(code: …)` in a match or a
  call says "`Other` was renamed: std.sql's SqlError has `Engine(code: str, message: str)`"; `code` is now text.
- `parse("{…}")`, `parse("urn:uuid:…")` or `parse` of 32 digits without hyphens: refused with a `Form` error
  saying how to read it; `parse` reads canonical text only, `parse_urn` and `parse_hex` the others by name.
- `u.hi` or `Uuid(hi:, lo:)` outside std.uuid: refused; `Uuid` is sealed and opaque. Use `u.bytes()` and
  `from_bytes(b)?`, or `v4()`, `v7()`, `nil()`, `max()`.
- `v1()` for new database keys, or a v1 expected to carry the machine's MAC address: its node is 48 random bits
  with the multicast bit set, chosen once per process; v1 doesn't sort by time (its time's low bits come first).
  Use `v7()` for keys, and `v6()` only where a v1-compatible layout that sorts is needed.
- `v3(name)` or `v5("www.example.com")`: a name-based UUID takes its namespace first, `v5(dns(), name)`;
  a `[byte]` name goes to `v5_bytes(namespace, b)`. Prefer `v5` over `v3`.
- A `Uuid` key in a TEXT column, `CREATE TABLE t (id TEXT PRIMARY KEY)`: refused for a `table` record (a `Uuid` is
  written as 16 bytes, so `get` would never match text keys) and for a value bound into a STRICT TEXT column;
  declare it `BLOB`. A `uuid` column on PostgreSQL reads into a `Uuid`, a `text` one only into a `str`.
- `parse("6ba7b810-…")?` on a literal, or `u: Uuid = "{prefix}-…"`: a literal is already read as a `Uuid` where
  one is expected, checked when compiling; a string with holes or a `str` value needs `parse(text)?`.
- Timing with `now()`: `t0 = now()` … `now().since(t0)` is wrong whenever the clock is set (it can be negative);
  `start = monotonic()` and `elapsed(start)`. `start.nanos`, `Instant(nanos: …)` or an `Instant` in JSON or a log:
  refused, an `Instant` is sealed and opaque; use `.elapsed()`, `.since()`, `.remaining()`.
- `parse("2026-12-15 18:43:58")`, `parse("2026-12-15T18:43")` or a timestamp without `Z` or an offset: refused, RFC 3339
  needs `T`, seconds and a zone; write `2026-12-15T18:43:58Z`.
- `sleep` outside a std.http handler to wait for something else in the same program: only std.http's request
  handlers run as tasks (ADR 0107 C2); elsewhere the thread waits. In a handler the request is parked and the worker
  serves others; 1,024 parked requests per worker at most, then 503 with `retry-after: 1`.
- Changing `workers:` after a benchmark run on the same machine as the server: 0, one process per core,
  is the default; measure on the target with the load generator elsewhere before changing it.

## Boundaries
Local modules work with run, check, build and test (Preview, ADR 0041, ADR 0113): `import geo.shapes` loads geo/shapes.fc
from the project's folder (the nearest at or above the file with fastc.toml), else from the entry file's folder, so
a file in a subfolder checked alone (`fastc check shop/cart.fc`, an editor) resolves imports, databases and log
settings as the project's build does. On Unix that fastc.toml (and fastc.lock beside it) must belong to you (the user
running fastc) or root and not be writable by everyone, in a folder of yours or root's that others can't swap it in
(writable by all only with the sticky bit); otherwise the command stops, saying so, unless it runs from that folder
and only its owner can write there. Who owns the file being built doesn't matter, as with git's safe.directory. `fastc check` of a library, a file that exports and has no `main`, checks it
as the build checks a module; the project's entry (`main.fc` beside fastc.toml, or the file `[package] entry = "src/main.fc"` names; `run`, `build` and `check` given no file use it), a file that exports nothing and
`fastc run` still ask for `main`. Definitions are private unless written `export fn`, `export type` or `export const`.
Reach exports through the last segment: `shapes.area(s)`, `x: shapes.Shape`, `shapes.Circle(r: 1.0)`.
Several modules under `std` or a folder that has no file of its name, `import std.{http, json}` or
`import geo.{shapes, units}`, are imported as if each were on its own line (Preview, ADR 0111);
after a module, `import geo.shapes.{area}`, braces still name its exports. One level only: no nested
groups, no `import { … }`. Aliases (experimental, ADR 0116): `import geo.shapes as g`,
`import geo.shapes.{area as shape_area}`, `import std.{math as m}`; one module or export under one name per file.
Constants: `units.STATES` or `import geo.units.{STATES}`. Match an imported sum type's variants by their bare names,
`Circle(r) => …` against `shapes.Shape`, or qualified as they are built, `shapes.Circle(r) => …`
(experimental), which tells apart two errors with one case name: `net.Denied => …`, `fs.Denied(path:) => …`.
`import geo.shapes.{Shape, area}` binds names directly; importing a type brings its variants.
Modules hold declarations only (functions, types, interfaces, constants, `extern` blocks, tests, `database` and
`predicate` lines), never statements or variables. Cycles, private names, conflicting imports and
redefining print, eprint or panic are compile errors, and so is a name both defined and imported; a
local or parameter named like a module hides it in its scope. Named arguments work through a module,
`geo.area(h: 3, w: 2)`, and a default is evaluated in its own module after the arguments written.
Importing runs nothing: only the entry's `main` runs, another module's `main` is an ordinary function, and
a module's `extern` declarations stay private (export a Fastc function calling them). `m.f` isn't a value:
write `x => m.f(x)`. A graph holds at most 256 modules, 64 deep, 8 MiB of source in all. The
run-modules, check-modules, explain-modules and build-modules commands are experimental, with no
promotion planned: use run, check and build.
`import std.name` is reserved for standard library modules shipped inside the compiler; a project's own
std folder can't be imported. Shipped (experimental): std.sqlite: `open(path, database: "") -> Db`, `exec(db, script)`,
`last_id(db)`, `migrate(db)`, `require_schema(db)`. Write queries as `sql { … }` blocks (ADR 0083 DB1): `$name`, `$a.field` and `$(expr)`
bind values, evaluated once where the block is written, so `sql { SELECT id, title FROM books WHERE id
= $id }` is never spliced text. A block is an `Sql`: store it, return it from `fn by_genre(g: str) ->
Sql = sql { … }`, pass it on. Run one with `one(db, sql) -> T` (exactly one row: `NoRow` and
`TooManyRows` otherwise), `maybe` (`T?`), `all` (`[T]`) or `run(db, sql) -> int` (rows changed); `T`
comes from the annotation (`books: [Book] = all(db, q)?`) or the call (`db.all[Book](q)?`) and is a record whose fields are columns, by name, or one scalar column (`count: int = one(db, sql {
SELECT count(*) FROM t })`); an optional field takes NULL. The result's columns must match the record's
fields exactly, checked before any row is read: a missing, extra or repeated column fails with
`Column(name, message)` naming it, even for a field with a default (rename with `AS`). Each value is
checked too, naming the column: NULL into a field that isn't optional, a value out of a fixed-width
integer's range (300 into `byte`), text that isn't UTF-8. `for b in db.rows[Book](sql { … })? { … }`
reads one row at a time with no array; `rows` is only a `for`'s iterable, the `?` also covers each row,
the pattern is one name, and the statement is released on every way out of the loop (end, `break`,
`return`, failure). A write or `exec` through the same connection inside the loop fails with
`CursorOpen`; write after the loop. `contains(s)` gives `%s%` for `LIKE … ESCAPE '\'`, escaping `%`, `_` and
`\` (`sql { … WHERE title LIKE $(contains(q)) ESCAPE '\' }`). Refused when compiling: a Secret
(`$(x.reveal())`), a record, sum or array value (`$(json.encode(x))`), `?`/`:name`/`$1` parameters,
two statements, `BEGIN`/`COMMIT` (use `transaction`), an empty block and SQL SQLite itself refuses
(`sql.syntax`). A `u64` above the int range or a NaN fails with `Range` when run. In `if`, `while`,
`for` and `match` heads and after `catch`, `sql` is a name. `query(db, sql) -> [[Value]]` reads untyped
rows; a string literal without `{…}` holes is still an `Sql` (`query(db, "SELECT * FROM t WHERE id = ?",
[Int(v: id)])`), and text built at run time is refused unless passed through `trusted(text, reason:
"why")` (ADR 0062). `Sql`, `Value = Null | Int(v) | Float(v) | Text(v) | Blob(v)`, `SqlError`, `trusted`,
`contains` and `retryable` are std.sql's, shared by every engine: `import std.sql.{Sql, SqlError}`, not from
std.sqlite (ADR 0083 Revision 4). All fail with `SqlError` (CantOpen, Busy, Constraint, ReadOnly, NotText,
Column(name, message), NoRow, TooManyRows, Range(name, value), CursorOpen(message), EngineVersion(found,
needed), WrongDatabase(statement, handle), SchemaDrift(differences), InTransaction, TransactionAborted,
SerializationFailure, Deadlock, Engine(code, message) with the engine's own code as text).
Databases (ADR 0083 DB3, experimental): `fastc.toml`'s `[database.NAME]` with `migrations = "migrations/NAME"`
(files `0001_name.sql`, applied in order) names each database; without one a program has `main`, with no
schema. The checker runs the migrations in a closed-off SQLite inside the compiler (no files, no ATTACH, no
extensions, 10 s and 256 MiB) and describes every block against the schema they make: an unknown table or
column, a result column whose type the field can't hold (`title` TEXT into `int`), a missing, extra or repeated
column and a value bound to a STRICT BLOB column are errors. What it can't prove (outer joins, UNION,
expressions) is checked on every row; `fastc explain sql app.fc [--json]` shows each statement's parameters,
columns with their level (proven, incompatible, unknown and why), the features it uses, its effect (read or
write) and each database's engine and, for SQLite, the oldest version accepted. With several databases, `open(path, database: "logs")` says which a handle holds, a
module names its blocks' default with a top-level `database logs` line, and `sql main { … }` names another;
a block run on a handle of another database fails with `WrongDatabase`. `open` refuses a library older than the
newest feature the database's SQL uses (`EngineVersion`; `sqlite_minimum = "3.31"` in the table makes the
checker refuse anything newer). `db.migrate()?` applies the migrations built into the program, each under
`BEGIN EXCLUSIVE` with a row in `fastc_migrations` (version, name, sha256, applied_at); `db.require_schema()?`
changes nothing and fails with `SchemaDrift(differences)` naming a migration changed or missing, a column
dropped by hand, an index missing (tables the migrations don't make are ignored unless `exclusive = true`).
`DROP TABLE` and `DROP COLUMN` need `-- fastc: destructive (why)` in the file. `fastc db validate`,
`fastc db schema NAME`, `fastc db status NAME FILE` and `fastc db migrate NAME FILE` manage them.
PostgreSQL (ADR 0084 PG1, experimental): `[database.main] engine = "postgres"` in fastc.toml (no
`migrations`, `sqlite_minimum` or `exclusive`: its schema comes from its catalogue, a later slice), then
`import std.postgres.{Db, connect}` and `db = connect(url, database: "")?`, where `url: Secret[str]` is a
`postgresql://` URL or libpq's key=value text, read from a file (`Secret(value: read_text("db-url")?.trim())`),
never printed. The same `sql { … }` blocks run with `one`, `maybe`, `all` and `run`, and `exec(db, script)` runs
text without values; a literal takes `$1`, `$2`… with a `[Value]` list. `connect` verifies the server
(`sslmode=verify-full`, the only mode accepted; trust a private CA with `sslrootcert=/path`) and logs in with
SCRAM-SHA-256 only: a server asking for `md5` or `password` is refused, as are `require_auth` and
`channel_binding=disable` in the URL. Where it connects is settled before anything is sent, from the URL, else
PGHOST, PGHOSTADDR and PGPORT, and passed to libpq explicitly: the environment can't move it, turn TLS off or loosen
the login rules (it still names the trusted CA and client certificate, PGSSLROOTCERT and the like), and a service file is refused. `insecure_local: true` allows a Unix socket, localhost or a loopback address without TLS
(and a socket's peer login); every host in a list must be one, `localhost` means 127.0.0.1 and ::1 without a
lookup, and any other name is refused; a socket without it is refused.
A text value holding a NUL byte fails with `Range` rather than being bound shorter. SQLSTATEs map to
`Constraint` (23…), `SerializationFailure` (40001), `Deadlock` (40P01), `ReadOnly`, `Busy` (55P03), else
`Engine(code: "SQLSTATE", message)`; only the primary message is kept. Columns decode by type: `int` from
smallint, integer, bigint; `float` from real and double precision (numeric is refused); `bool` from boolean;
`[byte]` from bytea; `str` from any other type's text (dates, uuid, json). `transaction` blocks work as on SQLite (below). Not yet:
`table` records (refused by name), `rows`, `query`, `migrate` (std.postgres has none), pools and binary codecs. libpq's headers are
found with `pg_config` (install libpq-dev or Homebrew's libpq).
UUIDs (ADR 0100 U1 and U2, experimental): `import std.uuid.{Uuid, UuidError, v7, parse}`. A `Uuid` is 16 bytes held by
value; `==` and map keys compare its bits, `<` and `sort_by(it)` its bytes, so `v7()` values sort by the time they were
made, and each `v7()` a process makes is greater than the one before, even within a millisecond or with the clock set
back. `v4()` is 122 random bits; both draw from the operating system's random source, and a forked worker draws its
own. `print`, interpolation, std.log and JSON write canonical text (`017f22e2-79b0-7cc3-98c4-dc0c0c07398f`), and JSON
reads only a string of it, in either case. `parse(text)` fails with `UuidError` (`Length(found)`, `Character(at)`,
`Form(message)`); `message(e)` says it in a sentence. Also `nil()`, `max()`, `from_bytes(b)`, `parse_urn`,
`parse_hex`, and `.version()`, `.variant()`, `.is_nil()`, `.is_max()`, `.to_str()`, `.urn()`, `.hex()`,
`.bytes()`. Every other version of RFC 9562 too: `v1()` and `v6()` (Gregorian time in 100 ns, a clock sequence and a
node of 48 random bits with the multicast bit, chosen once per process and again after `fork`; each later than the
one before; `v6` sorts by time), `v3(namespace, name)` (MD5) and `v5(namespace, name)` (SHA-1) for names in
`dns()`, `url()`, `oid()` or `x500()` (`v3_bytes` and `v5_bytes` take a `[byte]` name), and `v8(b)?`, 16 bytes of the
program's with the version and variant set. `u.time_ms()` gives a v1, v6 or v7's Unix time in milliseconds, `none`
for other versions; `time_v7(ms)?`, `time_v1(t)?` and `time_v6(t)?` (`t` in 100 ns since 1970, with optional
`clock_seq:` and `node:`) make one for a given instant, for backfills and tests. A string literal where a `Uuid` is expected,
`fn admin() -> Uuid = "6ba7b810-9dad-11d1-80b4-00c04fd430c8"`, is read when compiling (U3): no parse at run time,
and a literal that isn't canonical is refused with `parse`'s message. In databases (U4): `$id` binds a `Uuid` as
its 16 bytes on SQLite (a BLOB) and as text on PostgreSQL; a `Uuid` field reads a 16-byte BLOB or canonical TEXT
on SQLite and only a `uuid` column on PostgreSQL. A `table` record's key may be a `Uuid` over a BLOB (or `UUID`)
column, given by the program: `db.insert[Order](id: v7(), item:)?`. Recipe `uuid_keys`.
Time (ADR 0106, experimental): `import std.time.{now, monotonic, elapsed, sleep, parse, seconds, milliseconds, Time, Duration}`.
Three types, kept apart: a `Time` is a point on the wall clock (`now()`, nanoseconds since 1970 in `t.unix_nanos`, plain
data: compared, stored, sent), which moves when the system clock is set; an `Instant` is a reading of the monotonic
clock (`monotonic()`), which never goes back but means nothing outside the process, so it is sealed and opaque (not
read, made, sent as JSON or logged); a `Duration` is a span (`d.nanos`). Measure with `start = monotonic()` and
`elapsed(start)` or `later.since(earlier)`; a deadline is `monotonic().plus(seconds(5))` and `remaining(deadline)` is
zero once it has passed. `nanoseconds`, `microseconds`, `milliseconds`, `seconds`, `minutes`, `hours` make durations;
`.as_millis()`, `.as_micros()` (toward zero), `.as_seconds()` (float) and `.text()` (`1h2m3.5s`, `250ms`, `1.5µs`)
read them; `.plus` and `.minus` add them, also to a `Time` or `Instant`. `t.rfc3339()` writes UTC,
`2026-12-15T18:43:58.794Z` (a fraction of 3, 6 or 9 digits only when needed); `parse(text)` reads RFC 3339 with `Z` or an
offset like `-08:00` and fails with `TimeError` (`Format(at, message)`, `Range(message)`), refusing a space for `T`,
missing seconds, a leap second and more than 9 fraction digits. `t.utc()` gives `DateTime(year, month, day, hour, minute,
second, nanosecond)`, `from_utc(fields)?` the reverse (refusing February 30, hour 24, …), `t.weekday()` a `Weekday`;
`from_unix_seconds`, `from_unix_millis`, `.unix_seconds()`, `.unix_millis()` (rounded toward the past). `sleep(d)`
blocks the whole process. A `Time` holds 1677-09-21 to 2262-04-11; UTC only, no time zones yet. Recipe `timing`.
Math (ADR 0115, experimental): `import std.math` (or `import std.math.{sin, cos, pi}`). Free functions under C's names,
all `float` to `float`: `sqrt`, `cbrt`, `exp`, `exp2`, `ln` (natural; there is no `log`), `log2`, `log10`, `pow(base,
exponent)`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2(y, x)`, `sinh`, `cosh`, `tanh`, `hypot(x, y)`,
`fma(a, b, c)` (`a * b + c` rounded once), `copysign(magnitude, sign)`, `abs`, `floor`, `ceil`, `round` (halves away
from zero), `trunc`; the last six and `sqrt` equal `float`'s methods. Constants are functions: `pi()`, `tau()`, `e()`,
`inf()`, `nan()`. Integers convert first with `.to_float()`. Outside a domain the result is NaN (`sqrt(-1.0)`,
`ln(-1.0)`, `asin(2.0)`) or an infinity (`ln(0.0)` is `-inf()`, `exp(1000.0)` is `inf()`), never a panic; test with
`is_nan(x)`, `is_inf(x)`, `is_finite(x)` or `==`, since `<` panics on NaN. `sqrt`, `fma`, `copysign` and the rounding
functions are exact; the others have the C library's accuracy and may differ in the last bit between machines, so
tests compare them with a tolerance (`(a - b).abs() <= 1e-12`).
Predicates (ADR 0083 DB4, experimental): a condition used by several blocks is declared once, at the top level,
`predicate matching(s: Search, pattern: str) { ($s.text = '' OR title LIKE $pattern ESCAPE '\') AND ($s.genre = '' OR genre = $s.genre) }`,
and spliced with `sql { SELECT count(*) FROM books WHERE @{matching(s, pattern)} }`. The splice is put in
parentheses, so `a AND @{p(x)}` keeps an `OR` inside `p` together; arguments are positional and evaluated once,
left to right; a body sees only its parameters (pass anything else as an argument), its `$` and `$(…)`
values are checked and its columns resolved against the block's database where it is spliced, and a path used
twice binds one parameter. A predicate is one condition (no `;`, balanced parentheses), isn't a value, may use
other predicates but not itself, and belongs to its own module: `export predicate` is refused, so a module that
needs it declares its own. `fastc explain sql` shows the spliced text; `fastc symbols` lists predicates.
Transactions (ADR 0083 DB5, experimental): `transaction db as tx { … }` runs its body in one transaction through
`tx` (every statement goes through `tx`, never `db`) and commits at the end; `fail`, a `?` passing an error or a
failed commit rolls everything back and passes the error on, as if written with `?` (`catch` after the block
handles it instead). Its last line is its value, `n = transaction db as tx { tx.run(…)? }`, unless the block is
on a line of its own. `transaction read db as tx` refuses writes (`PRAGMA query_only`; a write written in it is
refused when compiling); `transaction serializable` is `transaction` in SQLite (one writer). On PostgreSQL (ADR 0084
PG3a) each form is an isolation level: `transaction` READ COMMITTED, `transaction snapshot` REPEATABLE READ (allows
write skew), `transaction serializable` SERIALIZABLE (fails a conflicting one with retryable `SerializationFailure`),
`transaction read` REPEATABLE READ READ ONLY, `transaction read serializable` SERIALIZABLE READ ONLY DEFERRABLE
(waits for a safe snapshot, then can't fail); SQLite runs `snapshot` as `transaction` and `read serializable` as
`read`. A connection lost during COMMIT fails with `CommitUnknown` (not retryable: it may have been kept). Row locks
(PG3b) are written in the SQL, `SELECT … FOR UPDATE [SKIP LOCKED | NOWAIT]`, and only inside a write `transaction` block
on PostgreSQL, written in the block itself (a helper taking `Db` can't lock); `NOWAIT` on a taken row is `Busy`. Limits
(PG3c) follow the handle's name: `transaction db as tx lock_timeout 2s statement_timeout 30s { … }`, a whole number
and `ms`, `s`, `m` or `h` with no space, 1ms to `24h`; PostgreSQL runs `SET LOCAL` (a lock wait past it is `Busy`, a
statement past it `Engine(code: "57014")`), and a nested block's are put back as the outer block had them when it ends;
SQLite takes `lock_timeout` as its busy timeout while the block is open and refuses `statement_timeout`. A block begun on
`tx` is a savepoint: `transaction tx as inner { … } catch e => …` undoes only the inner block. Refused when
compiling: `return`/`break`/`continue` leaving it, `?` on an optional in it, using `db`, `tx` escaping
(stored outside, given to a `mut` parameter, captured by a function value, returned as the value), `catch` on a
statement's error inside it, and a call that may suspend (one that reaches std.time's `sleep`) inside it.
When running: another handle on the connection fails with `InTransaction`, `exec(tx, "COMMIT")` too, and after a
failure a helper caught, the commit fails with `TransactionAborted(first:)`. `retryable(e)` is true for `Busy`;
Fastc never retries by itself. Table records (ADR 0083 DB6, experimental): `type Book(id: int, title: str)
table books` binds a record to a table of its module's database, checked against the migrations' schema
(every field a column, the key one column that can't be NULL, a field per key). `db.get[Book](id)?` gives
`Book?`, `db.require[Book](id)?` a `Book` (`NoRow` when absent), `db.insert[Book](title:, …)?` the key (leave
out only DEFAULT, generated and rowid-key columns; a nullable one is named, `note: none`),
`db.update[Book](id, title: t)?` and `db.delete[Book](id)?` whether a row had the key; an update sets only the
fields named. They work through `tx` in a transaction block and `explain sql` shows each statement. std.net: `listen(addr, port) -> Listener`, `port(l)`,
`accept(l) -> Conn?` (none: nothing waiting), `connect(addr, port) -> Conn`, `read(c, max) -> [byte]?`
(none: nothing yet; empty: peer closed), `write(c, bytes) -> int` (may be partial), `poller()`,
`watch_listener(p, l, token)`, `watch(p, c, token, write, read: true)` (`read: false` stops reporting a socket you aren't reading), `wait(p, timeout_ms) -> [Event]`; numeric
addresses only; sockets are non-blocking and close when dropped; failures are `NetError`.
`fastc docs std.net --json` lists the signatures.
std.process (ADR 0074): `args() -> [str]`, the arguments after the program's name (`./app a.txt` gives
`["a.txt"]`), failing with `ArgError` (`NotUtf8(index)`) for one that isn't UTF-8; empty under `fastc test`.
`env(name) -> str?` reads an environment variable (`none` when unset, `""` when set to nothing), failing with
`EnvError` (`InvalidName(name)` for an empty name or one holding `=` or NUL, `ValueNotUtf8(name)`); `env_secret(name)`
gives a `Secret[str]` for a password, token or key, so it isn't printed or logged. Don't declare `getenv` in an `extern`.
ADR 0099: `o: Options = options()?` reads them into a record (`options_from(argv)` reads a list, for tests):
`--port 9000` or `--port=9000` for field `port` (`max_workers` is `--max-workers`, a `json(rename …)` key is
used), a `bool` field is a flag (`--verbose`, `--verbose=false`), an array field may repeat (`--tag a --tag b`),
other arguments go to a field `args: [str]`, `--` ends the options; defaults and `check`s apply as in
`decode_form`. Unknown, repeated or valueless options, short options (`-v`) and stray arguments fail with
`OptionError(option, message)`, `option` as written (`--port`) or `""`. `--help` fails with `option` `"--help"`
and the usage text as `message` (print it on stdout for that option), unless the record has its own `help` field;
`usage[Options]("app")` is that text, made from the fields (types, defaults, flags, required ones). A record holding
a `Secret` is refused at compile time: arguments are visible to other users, so secrets come from the environment
or a file.
std.fs (Preview, ADR 0074; Linux): `read(path) -> [byte]`, `read_text(path) -> str`, `write(path, bytes)`,
`write_text(path, text)`, whole files only (`write` creates or empties the file; `"/dev/stdin"` reads a pipe);
all fail with `FsError` (`NotFound(path)` ENOENT, `NotDirectory(path)` ENOTDIR, `Denied(path)` EACCES,
`IsDirectory(path)` EISDIR, `NotUtf8(path)`, `Other(path, code)` any other errno, 22 (EINVAL) for a path holding NUL); `fs.code(e)` is the errno
(0 for `NotUtf8`) and `fs.describe(e)` the system's text ("No such file or directory").
`import std.fs.{FsError}` brings the variants for a `match`. ADR 0094:
`entry(path) -> Entry` (`RegularFile`, `Directory`, `SymbolicLink`, `Special`) follows links, so a link to
nothing is `NotFound`; `link_entry(path)` gives `SymbolicLink` for the link itself; `exists(path) -> bool`
is false on any failure; `canonical(path) -> str` is `realpath` (absolute, links, `.` and `..` resolved; the
path must exist). POSIX only; no listing or making folders, metadata, streaming or exit status yet (the environment is `std.process.env`). `fastc examples line-count` reads each file named
on the command line and reports the errors.

std.http: `serve(listener, handler)` runs an HTTP/1.1 server forever; `serve_count(l, n, handler)` returns
after n answers. `serve_workers(address, port, workers, setup)` serves from worker processes (0: one per
core); `setup: fn() -> fn(Request) -> Response` runs in each worker, so open databases there, not in main: std.postgres refuses one opened before, std.sqlite one with a
transaction or `rows` loop open or in exclusive locking mode.
Workers share no application state. SIGTERM or SIGINT stops them and the call returns.
For request tasks (experimental), use `serve(l, app, max_in_flight: 64, handler_timeout_ms: 2000)`.
The same options work on route tables, `serve_count`, `serve_workers` and `serve_workers_on`.
Each worker permits 1–1024 parked handlers (default 1024). The handler timeout defaults to 30000 ms.
A resumable handler reserves its largest sequential frame chain before entry. Defaults are
`max_frame_bytes_per_request: 1048576` and `max_worker_frame_bytes: 67108864`.
Timeouts and byte ceilings must be positive. These limits exclude buffers and application data.
Insufficient room or an unbounded recursive suspension chain gives 503 with `Retry-After: 1`.
Expiry while parked cancels the handler and attempts a 504 before closing. Running steps cannot be interrupted.
A timeout does not undo effects. Never retry a write solely because the client received a timeout.
A panic in a handler (and, in release builds, a stack overflow) answers that request 500 and ends its
process (ADR 0121): `serve(routes: …)` and `serve_workers` start the worker again at once (after a wait growing to
1 s when it keeps ending within 10 s of starting, and with restart lines logged at most once a second), but its other
connections are closed; a one-process `serve(l, handler)` or `serve_count` ends. Fail with an error, not a panic, for bad input.
A worker holds at most 64 MiB of requests read and answers unsent, for all its connections: past it a request is
answered 503 with `Retry-After: 1`, also when its answer (a large JSON body) would not fit, after its
handler ran (a `file()` answer is sent from the file and never counts); while it is mostly held, connections that stop reading or sending are dropped, largest first.
Parked slots are shared by every route of a worker: clients that keep 1,024 slow requests parked get
others 503 until the handler timeout ends them, so a public server sets a short `handler_timeout_ms`
and limits clients in front of it.
A port in use fails with `AddressInUse`, from `listen` or `serve_workers`; no other process can share the port. To bind before serving, for example to learn the port chosen for port 0 or to report a taken port before opening anything, `w = listen_workers(address, port, workers: 0)?` binds the workers' sockets, `port(w)` gives the port, and `serve_workers_on(w, setup)` or `serve(routes: …, state: …, errors: …, listener: w)` serves them; don't probe a port by binding and closing it first, which races another process. `handler: fn(Request) -> Response`, usually a lambda reading your state:
`serve(l, r => app(db, r))`. `Request(method, path, query, headers: [(str, str)], body: [byte])`, header
names lowercase, `header(r, name) -> str?`; `Response(status, headers, body)`, or `text(status, s)` /
`json(status, value, only: fields)` (any data value encoded; a `str` is JSON text; `only` keeps the named keys). Route with a table of `get(…)`, `post(…)` and the rest (see Routes, experimental), or
by matching `r.method` and `r.path.split("/")` in a plain handler, which can't fail: map errors to
statuses. Use std.json for typed encoding and decoding; see the JSON examples above and discover signatures with `fastc docs std.json --json`. For an API,
serve a route table: `serve(routes: …, state: …, errors: …, port: o.port, workers: 0, address: "0.0.0.0")`,
with the port read by `process.options()` (default 8080) rather than written into the program,
`workers` 0 meaning one process per core, each making its own state; recipe `library_api` is a
complete one with SQLite, options and tests (it sets `exec(db, "PRAGMA journal_mode=WAL")` once
before serving, so workers read while one writes), and `fastc docs std.http --source` shows how serving works.
C functions are declared in `extern "header.h" link "lib" { fn name(x: c_int) -> c_int }` blocks
and called like fastc functions, by position. Boundary types: i8..u64, c_int, c_uint, c_long, c_ulong,
size_t, ssize_t, c_double, bool, cstr (a str argument; a cstr result is [byte], cstr? gives none for NULL),
[byte] (data and size_t length) and `mut [byte]` (C may write; pass a mut variable, e.g. [0].repeat(n)).
int, float and str are refused there. Handles: `type Db = ptr sqlite3 drop sqlite3_close` or
`type Fd = c_int drop close`, closed after their last use; `out Db?` becomes an extra result:
`(code, db) = sqlite3_open(path)`. `const NAME: c_int` reads a C constant. Nothing in an extern block
can be exported; wrap it in fastc functions and records. run and build report a declaration the header
disagrees with.
Projects with packages are experimental (ADR 0051): `fastc new app` makes `fastc.toml` and `main.fc`; `fastc add json --git <url> [--rev <commit>]` or `--path <dir>` pins a dependency in `fastc.toml` and `fastc.lock`; `import json.{parse}` loads the package's `lib.fc`, `import json.value` its `value.fc`. `fastc run`, `build` and `check` with no file use `main.fc`; `fastc sync` fetches what the lock pins, `fastc verify` checks hashes. Only `export`ed names are visible, and a package imports only its own dependencies.
Do not assume a package registry, async/await, or stable concurrency APIs exist.
Use fastc --help for actual command signatures.
Generated programs can have side effects; inspect source before running.

## Offline examples
Run `fastc examples` to list names. Run `fastc examples expense-report` to print source, or redirect it into a new file and check it. Examples are embedded from the repository at build time.

## Semantic inspection (experimental)
Use `fastc symbols app.fc --json` for checked declarations, or append `--locals` for inferred local types, mutability, binding kinds and `"region"`, the innermost region a local is declared in, or `null`. A generic function is listed as declared, with `"type_parameters"` (each `name` and its `bounds`) and parameter types like `[T]`; a generic type is listed once. A module file gives its own declarations, checked with what it imports; `fastc symbols . --json` (a project's folder or its `fastc.toml`) gives every module's, in `"modules"`, each with `"module"` (`shop.cart`), `"file"` and `"revision"`; `--calls` and `--related-types` take a file without imports. Local IDs are function-local HIR indices, not stable across edits; the output is not a lexical scope map and may include compiler-generated bindings. On failure use `fastc check app.fc --json-v1` for structured diagnostics.

Symbol responses now include a status and, for checked source, a revision of the exact UTF-8 bytes read. The revision uses FNV-1a 64 plus byte length, a non-cryptographic change detector only. Never use it as proof of identity or permission to apply edits. Source errors include structured diagnostics; invocation and I/O failures include error_code. Exit codes match check JSON v1.

## Resource inspection (experimental)
Use `fastc explain resources app.fc` to list each retain, release, copy-if-shared check and new managed value in the generated C, by line, with its reason; `--json` gives schema `fastc.resources.v1`, and `--facts` the ownership facts (parameter modes, aliases, escapes, last uses, for each `for` over an array whether it needs a snapshot and why, for each last use whether it moves and why not, for each pipeline ending in a reduction whether it runs as one loop and why not, and for each `map` or `filter` whether it writes into its source's storage and why not). It explains the C `fastc build` compiles and changes nothing. A function that can reach std.time's `sleep` is compiled to a frame that suspends there (ADR 0107 slice C1, no syntax; in a std.http handler the request is parked and the worker serves others, slice C2): the report gives it `execution: resumable`, the calls that reach the sleep and the frame's bytes (`"execution"` in `--json`), and marks the releases that run only if the task is cancelled while suspended. A `sync fn` that can reach `sleep` is refused.

Loops (ADR 0067 O2, `fastc examples loops`):
- A loop that only reads its array, a parameter, local or field (`for x in order.lines`), reads it in place: no retain or release. The report shows `no snapshot` and the reason.
- A loop that changes the array it walks (push, append, pop, assignment, writing the record it comes from) walks a snapshot: it sees the array as it was when it began. So does a loop that calls C (except with only numbers, `bool`s and strings, such as std.log's calls), sleeps, or calls a function that may, and a loop over a temporary.
- Aliases share storage; changing one copies first (copy-on-write), so the other keeps its value. Writing an alias inside the loop doesn't change the array being read.
- To compare, run the report as is and with `FASTC_OWNERSHIP_BORROW=0`, which keeps every snapshot and marks those O2 removes `[removable: O2]`. `--debug` builds check that a loop without a snapshot never sees its array freed or changed in place; a failure there is a compiler bug.

Index loops (ADR 0118; no syntax, nothing in the report):
- Write numeric loops as `for i in a..b` over arrays declared before the loop, indexing with the loop variable, literals, ints declared before it that the loop doesn't assign, and immutable ints bound in the body (`xs[i]`, `xs[i - 1]`, `xs[n - 1 - i]`, `xs[2 * i + 1]`, `z[k * n + i]`, `i = y * w + x` then `g[i + w]`). One test before such a loop proves every such index in bounds, and the `+ - *` written in the index free of overflow, and the loop runs without those checks; when the test fails it runs with every check, so it panics where it always would.
- A loop whose body is only `s += xs[i]` (int sums) adds in blocks and checks each block once; results and overflow panics (message, line, addition) are unchanged.
- A loop writing arrays of numbers while reading others (`out[i] = a[i] + b[i]`) is told to the C compiler as free of aliasing after one overlap test before it, so many arrays in one loop still vectorize; keep such loops free of calls and index arrays directly by local name (not `r.xs[i]` or `m[i][j]`) to get it.
- Since ADR 0124: a loop nest (`for k { row = k * n; for j { z[row + j] … } }`) whose inner indices are affine in both variables is tested once before the outer loop; an index masked into range (`counts[code & mask]`, or `counts[code]` where every assignment of `code` in the loop is `… & mask`) is trusted once `mask` is tested; `counts[i] += 1` (positive literal increments) adds unchecked after one pass over the elements shows they have room, when the array is no longer than the loop.
- Kept checked: an index read from data (`xs[idx[i]]`), changed in the loop, the square of the loop variable, a multiplier the loop assigns or reads from data (`xs[i * idx[0]]`), arithmetic in a name bound in the body, an array the loop resizes or reassigns, and any loop calling a function of the program. `--debug` builds verify each check left out; a failure there is a compiler bug. `FASTC_BOUNDS_AFFINE=0`, `FASTC_OVERFLOW_BLOCKS=0`, `FASTC_NOALIAS=0`, `FASTC_LOOP_NEST=0`, `FASTC_BOUNDS_MASK=0` and `FASTC_ELEMENT_COUNTERS=0` turn them off to compare, `FASTC_RANGE_LOOPS=0` turns them all off outside the loop nests `FASTC_LOOP_NEST` copies, and `FASTC_RANGE_FACTS=0` keeps the checks left out on integer ranges and float bounds.

Moves (ADR 0067 O3, `fastc examples moves`):
- Write ordinary code; there is no move syntax and no move semantics. A program means what it meant, and every binding can still be read until its last use. Only the counts change.
- Where a local string, array or map (holding only strings, scalars, arrays and maps) is stored, returned or used as a map key for the last time (`return xs`, `out.push(Item(name: name))`, `ys = xs`, `m[key] = v`), the compiler hands its value over instead of retaining it and releasing the local later. The report shows a `move` operation (`"kind":"move"` in `--json`), and `--facts` lists each last use as `proven` or `not moved` with the reason.
- No move for a parameter (the caller owns it; arguments to calls are always borrowed, and a `mut` argument is passed by address, ADR 0073), a record, tuple, sum, optional or anything holding a handle, a binding a loop iterates or a pattern binds into, a binding used twice in the statement, or a use inside a loop the binding isn't defined in. The report gives the reason on the retain (`not moved: …`).
- To compare, run the report as is and with `FASTC_OWNERSHIP_MOVE=0`, which keeps every retain and marks those O3 removes `[removable: O3]`. `--debug` builds check every read of a binding that may be moved; a failure there is a compiler bug.

Pipelines (ADR 0067 RI1, `fastc examples chains`):
- Write ordinary chains; there is no new syntax, and results, effects and failures don't change. A chain of `filter` and `map` ending in `sum`, `count`, `reduce`, `any`, `all` or `find`, over an array of any element type, runs as one loop with no temporary array per stage when every `filter` and `map` lambda only reads its parameter, its fields, captured bindings and literals, and combines them with comparisons (numbers and strings), `and`, `or`, `not`, `if … then … else`, float arithmetic and `&`, `|`, `^`. A map may give a scalar or a string field it borrows.
- Kept, stage by stage: a `filter` or `map` with integer `+`, `-`, `*`, `/`, `//`, `%` or shifts, an index or key lookup, `?`, a conversion, a call, a new value (string interpolation, an array, a record), a `match` or `catch`, or a map giving a new string or record; also integer chains ADR 0018 fuses its own way. In these, an element-by-element loop could fail in a different place, or run what a stage calls in a different order. The end of the chain may fail or call anything: `sum` overflows at the same element and line either way.
- The report shows a `fused` operation (`"kind":"fused"` in `--json`), and the arrays of a kept chain as `a stage's array, kept: the map (step 1) can fail at *`. `--facts` lists each chain as `fused` or `kept` with the reason. Run with `FASTC_PIPELINE_FUSION=0` to build every stage's array; the report marks those RI1 removes `[removable: RI1]`. Chains ending in an array (`xs.filter(…).map(…)` kept as a value) still build each stage's array.

Reuse in place (ADR 0067 O4, `fastc examples reuse`):
- Write ordinary code; there is no new syntax and no result changes. A `map` or `filter` over an array of ints, floats or bools writes into its source's storage instead of a new array when the source's value is dead after the statement: `xs = xs.map(f)` or `xs = xs.filter(p)` (the statement replaces `xs`), or `ys = xs.map(f)`, `return xs.filter(p)` at `xs`'s last use (a proven move, as O3 reports it), with the result's element type `xs`'s.
- When the program runs, the storage is reused only if nothing else holds it: an alias (`before = xs`), a slice of 64 bytes or more (a view), or a loop's snapshot makes it copy, as copy-on-write does, so those keep their old values.
- Not reused: a parameter, strings, records or nested arrays, a different element type, a source that occurs again in the statement (`xs = xs.map(x => x + xs[0])`), a binding a loop or pattern defines, or a use that isn't the last. Chains ending in an array (`xs = xs.filter(p).map(f)`) aren't reused yet.
- The report shows a `reuse` operation (`"kind":"reuse"` in `--json`), the array built only when the source is shared, and a rejected candidate's array as `a new array, not reused: …`. `--facts` lists each candidate as `reused` or `not reused` with the reason. Run with `FASTC_OWNERSHIP_REUSE=0` to build every new array; the report marks those O4 removes `[removable: O4]`. `--debug` builds check no loop is reading the array without a snapshot when it's reused; a failure there is a compiler bug.

Borrowed parameters (ADR 0067 O2b, Preview, `fastc examples borrow`):
- `fn total(items: borrow [Expense], category: borrow str) -> int` asks the checker to prove the function only reads the parameter, which the compiler already infers. `borrow` changes no meaning and no generated C: removing it from a program that compiles changes nothing. There are no lifetimes; a value that must outlive the call is retained, as without `borrow`.
- `borrow` is a keyword only starting a parameter's type with a type after it; `borrow` stays an ordinary name elsewhere. It goes on a function's or a type module's function's parameter, generic or not.
- Refused when the function may return it or part of it (including a value built by a built-in from it, such as `xs.map(f)`, `xs.join(s)` or an element), raise it, capture it in a returned function, pass it to C or to a function that keeps it, change storage it may share (`mut ys = xs` then `ys.push(…)`), call C with anything but numbers, `bool`s and strings (C reaches only what it is given, so std.log's calls and `abs(n)` are fine), or sleep. The error is at `borrow` and names the line: `` `xs` may be part of the result returned at line 16, so the caller's value outlives the call through it ``. A generic function is checked in each copy the program uses, so `borrow T` may pass for `int` and be refused for `str`.
- Refused positions: a record field, a function type (`fn(borrow T)`), a C parameter, an interface's function, and a type that is copied (`borrow int`, a record of scalars).
- `fastc symbols --json` gives each parameter `"borrow": true|false`; `fastc explain resources` and `--facts` print `param xs: read (borrow)`, and `--json` adds `"borrow"` to each parameter.

`mut` parameters (Preview, ADR 0073, `fastc examples mut-parameters`):
```fastc
type Parser(pos: int, nodes: [int])

fn add(p: mut Parser, node: int) -> int {
    p.nodes.push(node)
    p.pos += 1
    p.nodes.count() - 1
}

fn main() {
    mut p = Parser(0, [])
    add(p, 7)
    last = add(p, 9)
    print(p.pos, p.nodes, last)
}
```
Expected output: 2 [7, 9] 1
- `name: mut T` makes the parameter the caller's variable: the function reads it, changes it (fields, elements, `push`, or a whole new value) and the caller sees the change when the call returns, including changes made before the function fails. Nothing is copied, so state passed through many calls (a parser's position and node array) is changed in place instead of copied on every change.
- The argument is a `mut` variable of the caller, written as a plain name (`add(p, 7)`, `p.add(7)`), or a `mut` parameter passed on. Values stay values: a copy taken before the call (`before = p`) keeps what it had.
- Refused: an argument that isn't a variable (`add(b.items, 1)`, a literal), a variable that isn't `mut`, the same variable also given to another argument of the call (an argument reading it into an `int`, `float`, `bool` or field-free sum, like `p.pos` or `parse(p)?`, is fine: it is computed first), a lambda changing a captured variable, a function with a `mut` parameter used as a function value, a variable older than the region the call is in (the callee's new storage would be freed with the region), `mut` with a default, on a record field, in an interface's function, on an `async fn`, and on a `Block[T]` (use it up and return it instead).
- `fastc symbols --json` gives each parameter `"mut": true|false`; `fastc explain resources` and `--facts` print `param p: read, mutated (mut)`, and `--json` adds `"mut"` to each parameter.

Regions (ADR 0067 O5, Preview, `fastc examples region`):
- `region name { … }` is a statement: every value made while it runs, in the block or in the functions it calls, comes from the region's memory and is freed at once when the block ends by any path (end, `return`, `break`, `continue`, a caught failure). Counts are still kept, because copy-on-write needs them; what goes away is the allocator call and the free for each value. `region` is a keyword only followed by a name and `{`; it stays an ordinary name elsewhere.
- Values that need no freeing (`int`, `float`, `bool`, records of scalars) leave freely. `value.copy()` is the way to take anything else out: a deep copy, made outside the region the binding it is stored in is older than. `.copy()` works anywhere, and is refused on handles, function values and opaque C types (`a Db can't be copied: it holds a handle`).
- Refused, at the region's name with the line: changing a binding declared before the region whose type needs freeing (`x = …`, `x += …`, `x.f = …`, `x[i] = …`, `x.push(…)`, `x.pop()` …) unless the value is exactly `….copy()`; `return v` of such a value (write `return v.copy()`); `fail`, or `?` passing on, an error that needs freeing; passing such a value to C, to a function value, or to a function that keeps it; and any call that may suspend. Example: `` `longest` is older than region `step` and is changed at line 20: its new value would be freed with the region ``.
- Debug builds give each value in a region its own block, freed when the region ends, so AddressSanitizer reports a use after the region.
- `fastc explain resources` prints a `region` line where each region starts and a `copy` line for each `.copy()`, saying where the copy is made; the summary counts both.

Owned blocks (ADR 0067 O6, experimental, `fastc examples blocks`):
- `import std.memory` and `import std.memory.{Block}`. `memory.alloc(byte, 4096)` gives a `Block[byte]` of 4,096 zeroed elements; the element type is the first argument, an integer type of any width, `byte`, `float` or `bool`. A negative count panics; exhausting memory is fatal. `memory.free(b)` frees it. `b[i]`, `b[-1]` and `b[i] = v` (on a `mut` binding) are bounds-checked; `b.count()`, `for x in b`, `for (i, x) in b.enumerate()` (on a binding) and `memory.to_array(b)` (a new array; the block stays owned) read it; inside either loop the block can't be freed, handed on or replaced. There is no count of references and no copying. `fastc docs std.memory --json` lists the module; `fastc docs Block --json` lists a block's methods.
- Every path must use each block up exactly once: `memory.free(b)`, `return b`, assigning it to another binding (`mut c = b`, a move), or passing it to a parameter of type `Block[T]`. A `borrow Block[T]` parameter reads without taking it. A block can't be a `mut` parameter (ADR 0073): write `mut out = b` to change elements of a block you were given, then return `out`.
- Refused when compiling, naming the binding and the lines: a block still held when the function ends, returns, fails, `?` passes an error on, a loop is left, or its scope ends (`` `b` still holds a block when the function returns, at line 6: it would never be freed ``); held on some paths only (`` `b` may still hold a block … it is freed at line 6 on some paths only ``); using or freeing it again (`` `b` is used at line 6 after it was freed at line 5 ``); using it up inside a loop without giving it a new block before the loop repeats; assigning over a held block; freeing, moving or returning a borrowed one; a block made and dropped (`memory.alloc(byte, 4).count()`); a block chosen by `if`, `match` or `catch`; printing one, writing it in a log, or passing it to C.
- Also refused: a block inside a record field, array, map, tuple, optional or function type; captured by a lambda; a function value that would take or give one: a lambda with a `Block[T]` parameter (`(b: Block[byte]) => …`) or giving a block, and a function taking or giving one used as a value (`g = size`), since a block's one owner is followed through bindings and calls only (call a named function directly instead); given to a generic function's type parameter; `.copy()`; elements other than integers, `float` or `bool`.
- Blocks come from the heap, never a region, so a block made in a `region` may leave it.
- Debug builds track live blocks: freeing one twice panics with "ownership fact violated (compiler bug)", the tracker reports a leak and AddressSanitizer a use after free, should the check ever be wrong.
- `fastc explain resources` prints a `block alloc` and `block free` line for each, and a `move` line for each block assigned, returned or handed on; `--facts` adds each block's state at every way out of each function.

Record layouts and byte order (ADR 0069, experimental, `fastc examples wav-header`):
- `type Header(magic: u32, version: byte, size: u64) layout(c)` keeps C's field order, alignment and padding, and promises it never changes; `layout(packed)` has no padding. The clause goes after the fields, where `sealed` goes, written once. A layout record's fields are integers of any width, `float`, `bool` (one byte) or other layout records. Refused, naming the field: `str`, arrays, maps, optionals, sum types, handles, blocks and records without a layout (`` field `name` of a layout record can't be a `str` ``); `layout` on a sum type or a generic record.
- On `[byte]` (and slices of one): `data.read_le(u32, at)` and `data.read_be(T, at)` give a value; on a `mut` binding, `data.write_le(at, value)` and `write_be` overwrite in place, and `data.push_le(value)` and `push_be` append. `T` is `i16`, `u16`, `i32`, `u32`, `int` (8 bytes), `u64` or `float` (8 bytes); a single byte is `data[i]`. `Block[byte]` has the reads and writes, not the pushes.
- A layout record is read and written with the `_le` methods: its fields in its layout, each little-endian, padding written as zeros; a `bool` reads as true for any byte but 0. `read_be` of a record is refused: read a big-endian format's fields one at a time. `memory.size(Header)` (from `std.memory`) is its size in bytes, a constant.
- Out of range panics, with one check per value: `index 6 out of bounds (count 6)`, naming the first byte past the end.
- `fastc explain layout FILE [Type] [--json]` (FILE may be a library module, for `explain resources` and `sql` too) prints each record's fields with offset, size and padding; records without a layout say "compiler's choice (not a contract)". The generated C asserts the C compiler agrees with every offset.

## Built-in API discovery (experimental)
`fastc docs std.MODULE --json` lists a std module's exports, overloads included, each with its signature and the
comment above it; `fastc docs std.MODULE --source` prints the module's source as this compiler ships it, the
Fastc file and then its C shim, each under a `==> std/NAME.EXT <==` line. Read it before guessing at a behavior.
Use `fastc docs map --json` for method names and `fastc docs map --json --signatures` for concrete signatures on a `{str: int}` map. The latter derives types from the checker's shared map signature resolver and has checker regression fixtures. Other receivers have partial signature coverage.

Non-map receivers also accept `--signatures`. Numeric and string queries retain their existing subset labels. Array queries report `registered_method_names`: every method in the selected receiver's registry has a signature (`array` names its element type `T` and says what each method needs of it: `sort` an orderable `T`, `flatten` an array), including `take(count: int)` and `[byte].to_str() -> str fails InvalidUtf8`. Higher-order types are symbolic; this is not a complete language API inventory. The two special signatures are checker-tested projections, not shared type resolvers.

Text signature parameter names describe their roles (for example `needle`, `start`, `old`, `new`, `separator`); these are documentation labels, not named-call syntax.

SL1.1 (consult the installed compiler and current validation records): float methods `round`, `floor`, `ceil`, `trunc` return float; round ties away from zero, floor toward negative infinity, ceil toward positive infinity, trunc toward zero. Native C math lowering; no new heap allocation. Discover with `fastc docs float --json --signatures`; runnable example `fastc examples rounding`. No syntax change, editor grammar and formatter unaffected. Repository-wide claim audit and performance validation pending.

## SC1 typed failure and named constructor shorthand

Use `fn parse(text: str) -> int fails ParseError` for an explicit error set, or
bare `fails` to infer it. Unit-returning functions use `fn work() fails Error`.
Use `fail ParseError(text:)` to leave with a typed error; `catch fail Error(...)`
and `catch error => fail error` are jump handlers. `name:` in a named record
constructor means `name: name`; the local must exist and have the field type.
These lower to the existing typed HIR and native ownership machinery. Legacy
`!` and implicit error returns remain accepted only while SC1 source migration
is in progress: a record or sum value returned from a function that can fail,
or on its last line, is raised as its error, and refused when the function
can't fail with its type. Write `fail` for an error; `_ = value` keeps a value
on the last line of a function that returns nothing as a statement. Other SC1 syntax proposals are not implied by this checkpoint.

A `catch` handler is a value, a jump (`return …`, `continue`, `break`,
`fail …`), or a block (Preview, ADR 0082). `catch e { … }` names the error
and runs the block when the call fails; the block leaves (`return`, `fail`,
`break`, `continue`) or ends with the value, as a `{ … }` match arm does. As a statement, whose value
nothing reads, the block is plain statements: `save(x) catch e { eprint("{e}") }` (ADR 0094).
Where an optional is expected, the handler may give `none`: `n: int? = parse(t) catch none`.
`catch _ { … }` when the error isn't used:

```fastc
type Bad(at: int)

fn parse(n: int) -> int fails Bad {
    if n < 0 {
        fail Bad(at: n)
    }
    n * 2
}

fn main() {
    for n in [3, -4, 5] {
        v = parse(n) catch e {
            eprint("skipping {e.at}")
            continue
        }
        w = parse(n - 10) catch _ {
            eprint("below ten")
            0
        }
        print(v + w)
    }
}
```

`catch e => { … }` is refused ("a `catch` handler after `=>` is one
expression, not a block": drop the `=>`), and `catch { … }` without a name is
still a map value. In the head of an `if`, `while`, `for` or `match`,
`x catch y {` reads `y` as the fallback and `{` as the body; put the
expression in parentheses for a block there: `if (f() catch e { … }) > 0 {`.

A `match` arm may be a jump directly: `2 => continue`, `_ => fail NotFound(n)`,
`0 => return sum`, `-1 => break` (ADR 0082; a `{ … }` arm ending in one still
works). A `catch` handler may also be a `match` whose `{ … }` arms end with
their value (ADR 0075); arms can't stand straight in a `catch e { … }` block:

```fastc
n = parse(t) catch e => match e {
    Empty => 0
    Bad(text) => {
        print("bad input: {text}")
        -1
    }
}
```

If that `match` gives no value it is refused ("this `match` gives no value, so
it can't be the `catch` handler's value"). A `match` whose every arm leaves
(`return`, `fail`, `break` or `continue`, also through both branches of an
`if`) is a handler too: the statement after it runs only when the call
succeeded.

`fastc docs std.MODULE --json` lists every export with its full signature and,
when the std source has one, the comment written above it as `doc` (for
example, std.json's `encode` notes it fails only for a NaN or infinite float).
`--signatures` is accepted for modules too and prints the same listing.

## Offline agent workflow

Start with `fastc capabilities --json`, `fastc --help`, `fastc agent topic start` and `fastc agent recipes`.
Retrieve only relevant recipes and API signatures; `fastc docs std.MODULE --source` answers what a doc doesn't. Treat experimental features
as version-dependent; proposed ADR syntax is not an available API.
Check each edited entry point with `fastc check FILE --json-v1` before running
its tests. Do not fetch dependencies or execute side-effecting programs without
permission. For memory-sensitive code compare resource reports with canonical
lowering; O2 removes proven-safe array snapshots, O3 proven-safe retains at a last use, RI1 the temporary arrays of proven-safe pipelines ending in a reduction, and O4 the new array of a `map` or `filter` that replaces a dead, unshared array, not arbitrary allocations.
`borrow` parameters (ADR 0067 O2b), `region` blocks (O5) and `mut` parameters (ADR 0073) are Preview; owned blocks from `std.memory` (O6) and record layouts with the byte-order methods (ADR 0069) are experimental.

## Experimental: declarative views

Views (`view Name(params) { … }`) are experimental; [ui-grammar.md](ui-grammar.md)
describes the accepted grammar and its limits. Properties go in parentheses
and children in a trailing block, one per line. Interactive views declare
`state`, handle `on.click: { … }` on buttons and `bind` fields; their state
travels in the URL and every handler runs natively on the server, so pages
work without JavaScript. Because of that, a server view refuses to `bind` the
`value` of a `type: "password"` input (or one with `autocomplete:
"current-password"`, `"new-password"` or `"one-time-code"`): bind it in a
client view, or send it in a POST form or action. Render pages with `html.ui_document`, pass
`request: html.ui_request(query)` to the top view, and redirect to
`html.ui_settled_url(…)` after an event. A `client view` (ADR 0076) instead
runs in the browser after the server's first rendering: the same program
built for WebAssembly (`fastc ui assets --client FILE`, needing clang and
wasm-ld for wasm32), with local state that never enters the URL, `int`,
`bool` or `str` parameters written into the page, no output or C calls, and
`script-src 'wasm-unsafe-eval'` in the page's CSP. Use `fastc ui facts FILE
--view NAME` for the compiler's facts about state, events, guards, bound
fields and the boundary, rather than inferring them from the source.

## Editor and resource analysis (experimental)
Use `fastc lsp` for versioned unsaved-document diagnostics and lexical keyword completion on admitted open documents. Completion is not semantic API discovery. Use `fastc capabilities --json`, `fastc docs <receiver> --json --signatures` and `fastc symbols app.fc --json --locals` for compiler-backed discovery. Use `fastc explain resources app.fc --json` and `--facts` for ownership observations on saved source. O1 observations are not optimization guarantees; verify actual resource changes with RI0. Never infer availability of planned distributed packages from the roadmap.

For compact machine-readable command discovery, use `fastc agent --json` (experimental schema `fastc.agent.v1`). It projects the embedded capability registry; it does not inspect or execute a project. The plain `fastc agent` reference remains available. Use `fastc agent query SECTION` for a single registry section: `commands`, `features`, `std_modules`, `formats`, `diagnostics`, or `status_levels`. The response schema is `fastc.agent.query.v1`; unknown sections exit 2. These queries do not inspect source.


Selective reference (experimental): `fastc agent topics` lists topic IDs; `fastc agent topic resources` retrieves only the resource inspection section. Other topics include syntax, mistakes, boundaries, examples, symbols, apis, errors, workflow and offline. Unknown IDs fail with exit 2; no filesystem lookup or execution occurs. O3 remains proposed, not available.

### Selective checked symbols (experimental)

`fastc symbols app.fc --json --name reconcile` selects exact checked function
and type names. Add `--locals` before `--name` to include inferred locals.
The entire standalone file is checked; only the output is filtered. A missing
name yields empty functions and types, not a source error. Multiple matches
are preserved; tests are omitted in selected output. This is not lexical
scope resolution, project-wide navigation, or a bound on compiler memory.
The source revision remains the revision of the whole file.

Exact capability lookup: `fastc agent query commands check` or `fastc agent query std_modules sqlite` returns only the selected registry entry, with its section and key. Unknown entries exit 2. Status is authoritative for the installed compiler; this is not an API signature query.

`fastc agent topics --json` (experimental) returns schema
`fastc.agent.topics.v1` with each topic ID, heading and UTF-8 section byte
length. The length excludes the printed Markdown heading prefix and final
newline; it is not a model token count. Use it to select relevant sections
before retrieval. The catalog is derived from the same embedded guide.

For bounded offline reference retrieval, `fastc agent context 8192 workflow resources`
returns `fastc.agent.context.v1` JSON with complete selected guide sections in
request order. Budget is 128–262144 UTF-8 bytes including the final newline and
JSON escaping. Unknown or duplicate topics, empty requests and insufficient
budgets exit 2 without partial stdout. It is experimental and does not inspect project source or estimate model tokens.

### Related checked types (experimental)

`fastc symbols app.fc --json --name reconcile --related-types` includes
transitive record and sum definitions referenced by the selected signature,
including typed failures. Add `--locals` before `--name` to include local
variable types. Traversal follows checked type identities, not text matching.
This is standalone-file type context, not a call graph, handle inventory,
resource proof or project-wide dependency graph. No output budget is imposed
by this flag. The ordinary exact-name query remains unchanged.

### Checked call dependencies (experimental)

`fastc symbols app.fc --json --name reconcile --related-types --calls`
adds a `calls` array to the checked symbol response. Each row has a HIR
function ID, name, specialization instance, direct target IDs, foreign
function names and an indirect-call marker. Direct targets are followed
transitively; recursive edges terminate through a visited set. IDs are
local to this checked snapshot. Lambda bodies and conditional branches
are included even if not executed. This is a static HIR dependency graph,
not a runtime trace, complete indirect-target resolution or effect proof.
Builtins are not graph nodes. Standalone files only; no output budget yet.

`fastc symbols app.fc --json --locals --name reconcile --related-types --calls --budget 8192`
requests checked semantic context with a final output limit (128–262144 UTF-8
bytes including newline). Successful projections and source diagnostics that
exceed the budget exit 2 with stderr and no partial stdout. Invocation and IO
errors retain their existing small JSON responses. This limits output only,
not checking time or peak memory. Call edges describe checked HIR references,
not guaranteed runtime execution; indirect calls remain explicitly unknown.

### Callee contracts (experimental)

The `--calls` projection includes checked parameter names and types, return
types and typed failure contracts for each reachable direct HIR callee,
including specialized instances. `errors: null` denotes no declared typed
failure, not freedom from panics or foreign effects. IDs are local to the
checked program revision. Indirect calls remain unresolved; this is a static
HIR dependency graph, not a runtime execution trace. Use `--budget` last to
bound the serialized response, not the cost of checking or traversal.

When `--related-types` and `--calls` are combined, related record and sum
definitions also cover signatures of transitively reached checked functions.
With `--locals`, their local types are included as well (not their local
symbol listings). Indirect and foreign calls remain explicit boundaries;
this is not a complete runtime call graph or an effects proof. Example:

```sh
fastc symbols app.fc --json --locals --name reconcile --related-types --calls --budget 16384
```
