# fastc language — design (draft 1)

Development is governed by the [foundational principles](principles.md).

Historical syntax notice (SC1, 2026-12-10): error examples using `!` and
`return Error(...)` below record the draft. Current code should use `fails` and
`fail Error(...)`; see syntax-consolidation.md. The table below that keeps
SQLite drivers out of the compiler was superseded by ADR 0043, which ships
`std.sqlite` with the compiler.

Status: **proposal for review**. Nothing here is implemented. Working name **fastc**, file
extension `.fc`. Compiler written in **Rust**; generated code is C; the runtime is the C
library already in this repo.

Draft 1 is draft 0 rebuilt after a full read of Helix: its 65 ADRs, reference, audit and
sweep findings, memory and performance docs, `emit_rust`, tooling and agent studies. Every
rule taken from Helix cites where Helix learned it, so the reasoning isn't lost. §14 lists
what was deliberately left behind.

---

## 0. The pitch

A language that **reads like Helix, checks like Rust, and runs like C.**

- **No memory code.** No `free`, lifetimes, `&` or `Box`. Values behave like values, the
  compiler inserts reference counting, and it frees each value at its last use.
- **One semantics.** There is a single compiler to C, with no interpreter, VM or JIT that
  have to agree. Helix's largest bug class (three engines disagreeing) can't happen.
- **Fully static.** Every type is checked before the program runs, and there is no `Unknown`
  escape hatch. Missing values, errors and `match` cases are all checked.
- **No undefined behaviour, ever.** Every failure is a clean panic with file:line, never a
  segfault, a SIGFPE or silent C UB. This is checked and tested, not proved: the checker
  and the C compiler are trusted ([threat model](threat-model.md)).

```
## Most common words in a text.
## >>> top_words("b a b", n: 1)
## [("b", 2)]
fn top_words(text: str, n: int) -> [(str, int)] {
    mut counts: {str: int} = {}
    for w in text.words() {
        k = w.lower()
        counts[k] = (counts.get(k) catch 0) + 1
    }
    counts.pairs().sort_by(p => (-p.1, p.0)).take(n)
}

type Shape = Circle(r: float) | Rect(w: float, h: float)

fn area(s: Shape) -> float = match s {
    Circle(r)  => PI * r * r
    Rect(w, h) => w * h
}

fn load(path: str) -> Config ! IoError | ParseError {
    text = fs.read(path)?
    port = text.field("port")?.to_int() catch return ParseError(line: 1, msg: "port must be a number")
    Config(port: port, debug: port == 8080 and not is_prod())
}

## Count words in a file.
fn main(path: str, top: int = 10) {          # parameters become the CLI; this comment is --help
    text = fs.read(path) catch e => exit("cannot read {path}: {e}")
    for (word, count) in top_words(text, n: top) {
        print("{count:>6}  {word}")
    }
}
```

## 1. Goals, each with a check that can fail

From Helix: *a claim without a measurement is a claim nobody checked*, and *a guard that has
never been seen to fail is itself just a claim*. Every gate below is demonstrated to go red by
breaking the thing it guards before we trust it.

| Goal | Check |
|---|---|
| C speed everywhere | Helix's `bench/kernels` k1–k9 ported. Output must be byte-identical to C, allocator and huge-page settings matched, and `%CPU` reported. Target: ≤ 1.5× C on every kernel, including k7 wordcount. |
| Linear accumulation | **n vs 4n complexity tests** on the four shapes that were quadratic in Helix: bare accumulator, collection in a record field, dict in a record field, string built in a field. The ratio must be about 4, not 16. |
| No leaks | Every test and example runs under `Tracker`. One leaked byte fails the build. |
| No UB | Generated C is compiled with `-Wall -Wextra -Werror` and run under ASan + UBSan. Any report is a compiler bug. |
| Never crash on bad input | A "stranger" fuzzer (like Helix's `scripts/stranger.py`) feeds malformed programs. The compiler must never crash, must be deterministic, and must always produce a diagnostic. |
| Small output | Hello world < 50 KB stripped. |

**Not goals for v1:** classes and inheritance, exceptions, macros, `async`/`await`, implicit
conversions, operator overloading (narrowed by ADR 0120, experimental: a record or sum type's own module may give it `+ - * / %` and unary `-` through functions named `add`, `sub` and so on; no new operator symbols, no redefined `==`, no implicit conversions), `null`, a garbage collector, a REPL, auto-parallelism,
`-ffast-math`.

## 2. Syntax

**Kept from Helix**, already validated there with evidence (Stefik; Helix
`docs/syntax-and-dx.md`):

- words instead of symbols: `and` / `or` / `not`, and `if … then … else` as an expression
- no truthiness: conditions must be `bool`
- `#` comments, and `##` doc comments with `>>>` doctests
- no semicolons, but explicit braces (Helix rejected significant indentation for copy-paste safety)
- immutable by default, `mut` to opt in
- methods always take `()`
- one verb per concept, with no aliases: `count()`, never also `len()`/`length()` (Helix ADR 0005 §4)

Typing a symbol from another language is a compile error that names the fix. For example,
`&&` gets "use `and`" (Helix ADR 0062).

```
x = 42                    # immutable, inferred int
mut total = 0             # mutable
name: str = "Ada"         # optional annotation

label = if x > 10 then "big" else "small"
for i in 0..10 { }        # half-open: 0 to 9
for i in 0..=10 { }       # inclusive
while total < 100 { total += 7 }
```

**Binding rule:**

- `name = value` declares `name` if it isn't in scope, and assigns if it's a `mut` binding in
  scope.
- Assigning to an immutable binding in scope is an error, so there's no accidental shadowing.
- Unused bindings are errors (prefix `_` to keep one), so a typo like `totl = 1` can't slip
  through.

**Top-level names are resolved order-independently and per file.** Declarations can appear in
any order. Helix ADR 0027 learned that "when does a shadow take effect" splits engines.

**Strings:**

- `"hi {name}"`, with format specs `"{x:.2}"`, `"{n:>6}"` and `"{n:06}"` (zero padding), and `{{` for a literal brace.
- Raw strings `"""…"""` (for regex and paths); as implemented, [ADR 0114](adr/0114-raw-strings.md).
- **No string `+`**: build strings with `push`, interpolation or `join`. That keeps string
  building linear, as in Helix. Positions are byte offsets: `s[a..b]`
  ([ADR 0010](adr/0010-string-api.md)). Slices and pieces of 64 bytes or more share
  their source's bytes, and shorter ones copy ([ADR 0050](adr/0050-string-views.md)).

## 3. Types

| Type | Meaning |
|---|---|
| `int` | i64. `+ - *` **panic on overflow**; `+% -% *%` wrap explicitly. Helix wrapped silently and its own audit flagged it (audit #4, AGENTS footgun 2). |
| `float` | f64, IEEE. |
| `i8`…`u64` | Exact widths for C interop. (`f32` was planned here and doesn't exist; [ADR 0064](adr/0064-numeric-foundations.md) proposes it.) No implicit conversions: `x.to(i32)` checks the range, `x.wrap(i32)` truncates. |
| `bool`, `byte`, `str` | `str` is immutable UTF-8 stored in one allocation (header plus bytes, small strings inline). Helix's k7 spent 80% of its time in `Rc<String>`'s double allocation. |
| `[T]`, `{K: V}`, `(A, B)` | Array, map, tuple. Maps iterate in **insertion order**, deterministically. Helix's maps (Helix ADR 0020) are sorted and O(log n); see [ADR 0003](adr/0003-maps.md). |
| `T?` | Optional. `none` is the absent value. |
| `T ! E` | Result (§6). |
| `fn(A) -> B` | Function. Passed to a function parameter, it is specialized at the call (§7). Stored, it is a tagged value whose tag picks the lambda (ADR 0008). |
| `Never` | Type of `panic`/`exit`. It disappears when combined with another type, so `x catch panic("…")` has `x`'s type. |

**Numbers:** these are Helix's final rules, after its reversals. Division is
settled in [ADR 0009](adr/0009-division.md).

- `/` **always** returns a float, and is IEEE: `1/0` is `inf` (Helix ADR 0048).
- `//` is integer division and `%` is the remainder, both **euclidean**. An integer divide by
  zero panics, and dividing by a literal `0` is a compile error.
- `MIN // -1`, out-of-range float-to-int conversions and shift amounts outside the type's
  width are checked. They're undefined behaviour in C, so we never emit them unchecked.
- Bitwise operators `& | ^ ~ << >>` work on integers only, with Python's precedence
  (`x & 1 == 0` is `(x & 1) == 0`); `<<` drops bits and `>>` keeps the sign. Literals can be
  hex (`0xFF`) or binary (`0b1010`). See [ADR 0011](adr/0011-bitwise-operators.md).
- Ordering has **one comparator** shared by `<`, `sort`, `min` and `max`:
  - tuples compare lexicographically, which gives multi-key sorts: `sort_by(p => (p.team, -p.score))`;
  - `sort` puts NaN last regardless of sign;
  - `<` with a NaN operand panics, because that's the one place a NaN silently becomes a wrong
    answer (Helix ADR 0025, 0036);
  - `bool` and arrays are not orderable.

**User types are nominal**, and every type has a writable name from the day it exists. Helix's
`Unknown` grew each time a type was added without one.

```
type Point(x: float, y: float)                              # record
type Shape = Circle(r: float) | Rect(w: float, h: float)    # sum type
type Pair[A, B](left: A, right: B)                          # generic, [] not <>

p = Point(x: 1.0, y: 2.0)
q = Point(...p, y: 5.0)        # spread; a field given twice is a compile error
```

**Inference** is local and bidirectional, as in Helix's checker, so errors point at the actual
mismatch rather than at a distant unification failure. Function parameters and exported
return types are written out; everything inside a body is inferred.

## 4. Functions and methods

```
fn add(a: int, b: int) -> int { a + b }
fn square(x: int) -> int = x * x

fn price(base: float) -> float = base * (1.0 + rate)
    where rate = 0.2                         # `where` on expression bodies (Helix ADR 0035)

fn greet(name: str, greeting: str = "hello") { print("{greeting}, {name}") }
greet("Ada", greeting: "hi")                 # named arguments: any `fn`, as a method or across modules (ADR 0055); builtins and C take position

evens = xs.filter(it % 2 == 0)               # `it`: exactly one implicit parameter
totals = xs.reduce(0, (acc, x) => acc + x)   # two or more parameters are always named (Helix ADR 0005 §2)
```

**Method calls on any function (UFCS), resolved by the receiver's type, never by name.** Helix
learned this the hard way in ADR 0045. `x.f(a)` resolves in this fixed order:

1. a method of `x`'s type;
2. a function-valued field of `x`;
3. an exported function of the module declaring `x`'s type, or a type inside it (`[Route]`,
   `Route?`), imported or not;
4. a free function `f(x, a)` visible here. Steps 3 and 4 finding different functions is an error
   (ADR 0055, implemented).

UFCS *is* the pipe, so there's no `|>`. A dot always means a real module or a real method (Helix ADR 0017).

**Mutation is explicit at both ends**, since values never alias:

```
fn add_all(mut xs: [int], ys: [int]) { for y in ys { xs.push(y) } }
add_all(mut nums, [3, 4])
```

**`fn main(...)` is the CLI.** Its parameters become flags and arguments, and its doc comment
becomes `--help` (Helix ADR 0037).

## 5. Patterns and `match`

A pattern looks like the literal it matches. The full form ships on day one: Helix grew
destructuring three times in a week (ADR 0046 and 0053).

```
[first, ...rest] = xs            # wrong length panics; use match to branch instead
(a, b) = pair                    # new names declare; existing `mut` ones and places assign
(a, b) = (b, a + b)              # every value first, then the assignments (ADR 0102)
mut (lo, hi) = (0, n)
Person(name, years) = person    # every field by position (ADR 0055)
Person(age: years) = person      # some fields by name, with rename; never both
for (i, x) in xs.enumerate() { }
for Person(name, _) in people { }

fn status(code: int) -> str = match code {
    200..300        => "ok"            # half-open range patterns, so bands tile
    301 | 302       => "redirect"
    c if c >= 500   => "server error"
    _               => "other"
}
```

- `match` must be **exhaustive**, which Helix lacked, and an arm that can never match is an
  error. Both are one check (Maranget's usefulness), so nested patterns are judged exactly:
  `Pair(a: true)` and `Pair(a: false)` cover every `Pair`.
- Variant and record patterns name their fields: `Rect(w, h)` binds `w` and `h`,
  `Rect(w: width)` renames, `Rect(w: 0.0)` is refused (floats can't be matched exactly; use a
  guard), and fields left out aren't checked. `Dot` alone matches any `Dot`.
- A lowercase name in a pattern always makes a new binding, so it can't reuse a name that's
  already declared; comparing against a variable is a guard: `v if v == limit => …`.
- Arms go one per line. In a `match` used as a value, a `{ block }` arm gives its last line
  or leaves (Preview, ADR 0075); a `match` on its own line is a statement.
- Optionals unwrap with `if let u = find(id) { }`, `?`, `catch` or `match`. In a `match` on
  a `T?`, `none` is the absent case and any other pattern (a binding too) matches a present
  value.
- `x == none` is a compile error with a fix: use `if let`, `catch` or `match` (Helix ADR 0001's
  "never `== missing`").

**Indexing:**

- `xs[i]` is bounds-checked.
- Negative indices are allowed **only as literals** (`xs[-1]`), so a variable index never pays
  for a sign branch.
- Strings slice as `s[1..3]`, `s[2..]` and `s[..4]`, by byte offsets, using the same half-open ranges as loops and patterns; negative bounds are refused. Arrays slice the same way, counting elements ([ADR 0049](adr/0049-array-slices.md)).

## 6. Errors

Helix's `try` caught *every* runtime error as a `{ok, value, error}` string record. Its own
ADR 0004 wanted `Result` and `?` and never shipped them. We ship them.

**Expected failures are typed values:**

```
type ParseError(line: int, msg: str)
type IoError = NotFound(path: str) | Denied(path: str)

fn read_port(path: str) -> int ! IoError | ParseError {
    n = fs.read(path)?.trim().to_int() catch return ParseError(line: 1, msg: "not a number")
    if n < 1 or n > 65535 {
        return ParseError(line: 1, msg: "port out of range")
    }
    n
}

port = read_port("app.conf") catch 8080
port = read_port("app.conf") catch e => match e {
    NotFound => 8080
    Denied => 8081
    ParseError(line:) => 8000 + line
}
```

**Two operators, for absence and failure alike.** `?` passes a `none` or an error up to the
caller; `catch` handles it here. There is no `??`, `?.`, `unwrap` or `try`: `x ?? y` is
`x catch y`, `a?.b` is `a?.b` inside a function that returns an optional, and an unwrap is
`x catch panic("why it can't be absent")`, which says why.

- **A failure can't be stored, passed on or forgotten.** A call that can fail must be
  directly under `?` or `catch`; anything else is a compile error ("this can fail, so its
  result must be handled"). So there is no result value to check twice, wrap, or drop.
- **`catch` handlers:** a value (`catch 0`); a jump (`catch return E(…)`, `catch break`,
  `catch continue`); `catch panic(…)`; or a `match` whose every arm returns. `catch e =>`
  names the error.
- **Errors are records or sum types.** A function returns one with `return E(…)`, or by
  ending with a value of an error type. The ok type can't also be in the error set.
- `-> T ! E1 | E2` names the error set; `-> ! E` fails with nothing to return. `-> T !`
  infers the set from the body: every function is checked again until no set grows. (Once
  modules exist, exported functions must name theirs.) An inferred set that stays empty is
  an error: the `!` is wrong.
- `?` passes up only what the function declares, and the message says what to add:
  "`f` can't fail with X; add it: `-> T ! A | X`". A function that fails can't pass `none` up
  (absence isn't an error); turn it into one: `x catch return Missing(…)`.
- `catch e` on several errors gives a union; `match e` over it checks every member is
  handled, like any `match`.
- **Error-return trace.** `main` can be declared `-> ! E`. An error that reaches its end
  prints `error: <value>`, then where it was returned and every `?` that passed it on, and
  exits 1. The trace is written only when something fails, so the success path pays nothing.

**Representation.** A function that can fail returns `struct { uint32_t tag; union { T ok;
E err; } u; }` by value: no allocation, no unwinding, no boxing. Several errors are a tagged
union, and `?` converts between sets with a switch. A `T?` is a tag and the value, except that `str?`, `[T]?` and `{K: V}?`
are the pointer alone, NULL for none (ADR 0080, L4). Every gap the C compiler would pad is a
declared member, so no byte of a value is padding of one union member and data of another
(ADR 0080 amendment, v0.2.1).

**Why not the others' way.** Rust needs `From` impls or a boxed `dyn Error` to combine error
types and has no trace without a crate; here sets combine and are inferred, and the trace is
built in. Go's `if err != nil` is repeated at every call, errors can be ignored, and
`errors.As` finds a type at run time; here `?` is one character, ignoring is a compile error,
and `match` on the set is checked when compiling. Helix caught every runtime error as a
string; here bugs still panic and only declared errors can be caught.

**Bugs panic.** Out-of-bounds, overflow, `panic(msg)` and broken invariants stop the program
(or the task) with file:line, plus a `help:` line when there's a known fix. A panic can't be
caught.

## 7. Memory model

### The rule

**Every value behaves as if copied on assignment, passing and return.** There are no
references in the language.

### Making it fast: Perceus, plus the fixes Helix's history demands

Helix's root performance problem was that it had no last-use analysis. The final read of a
binding cloned its `Rc`, so `acc.concat([x])` copied every time, and 256k appends took 6.6 s
(Helix ADR 0029). Pattern-matching fixes covered some shapes and missed others. A dict in a
record field still took **71 s** at 128k. We solve it at the root:

1. **Precise reference counting with move on last use** (Perceus, from Koka). Values are freed
   right after their last use, deterministically, with no GC.
2. **Drop specialization and field moves.** When a uniquely-owned record is updated
   (`st = State(...st, xs: st.xs.push(e))`), its fields are *moved* out instead of copied, so
   the inner collection stays unique and is updated in place. Without this we'd reproduce
   Helix's 71 s cliff, so it's a gate (§1), not an optimization.
3. **Borrow inference.** Read-only parameters cost no count changes. Aliasing must still be
   seen: in `xs.push(xs)` the argument holds a count, so the push copies. This case has a
   dedicated sanitizer test.
4. **Reuse.** A value with one owner is mutated in place, so `push` in a loop is amortized O(1).
5. **Escape analysis.** Values that never leave a function live on the stack or in a per-call arena.
6. **Specialize higher-order functions on the lambda.** Helix measured passing a function as a
   value at **72×** slower than inlining it (ADR 0026), and a C function pointer won't inline.
   Each lambda has its own type and `map(xs, f)` is monomorphized per lambda.
7. **Fuse** pure `map`/`filter`/`reduce` chains into one loop in the IR, with no intermediate
   arrays. Helix measured 25–270× and flat memory (`vectorized-kernels.md`), and gcc can't do
   this across heap arrays.

### No cycles, as a written invariant

With value semantics, a value can only contain values that already existed when it was built,
so the heap is always a DAG and reference counting frees everything.

**Invariant: the runtime never shares a mutable buffer between two logical values.** Helix's
only cycle leaks came from an optimization that broke exactly this (shared append buffers
behind `RefCell`; `d.insert("self", d)` went 103 → 375 MB). Any future optimization that
shares buffers needs an ADR and a reachability guard.

### Robustness (Helix ADR 0024: "a total runtime, no host panics")

- **Iterative free.** Drop code uses a worklist, never recursion, so freeing a million-deep
  list can't overflow the stack. Helix hit this (`src/deep.rs`).
- Stack overflow becomes a clean panic (guard page plus handler), not a segfault. Done for
  release and `--fast` builds on Linux and macOS, x86-64 and AArch64 (runtime/src/stack.c,
  next-batches 6.8, 2026-12-19); debug builds report it through AddressSanitizer.
- Collection growth is checked against a size cap and panics cleanly instead of aborting.
- Printing, equality and hashing over shared sub-values are linear, not exponential, in DAG
  sharing.
- The allocator is chosen and configured deliberately, and benchmark claims state it. Helix
  found a 10× mimalloc cliff at 512 KiB, and a 4.4× huge-page effect that had faked a "beats C"
  result.
- Floats are reproducible: `-ffp-contract=off`, never `-ffast-math`.
- A loop that never ends runs for ever: `-fno-finite-loops` where the C
  compiler has it (GCC 10, Clang 12), since C lets it assume otherwise.

Graph-shaped data (trees with parent links, entity graphs) uses `Pool[T]` with
generation-checked handles. That comes after v1.

## 8. Effects (what code is allowed to touch)

Helix's capability sandbox labels every builtin with an effect (`fs.read`, `fs.write`, `net`,
`process`, `env`), and `helix effects` reports what a program can reach. A compiler can check
this statically instead:

- The compiler **infers** each function's effects from its call graph. `fastc effects app.fc`
  prints them, with the call path that causes each one.
- A signature can **declare** them, `fn load(p: str) -> Config ! IoError uses fs.read`, and the
  compiler holds the body to that.
- `fn main() uses fs.read, net` sets the **ceiling** for the whole program. A dependency that
  quietly opens a socket is then a compile error, not a surprise.
- Calling C is the loud effect `ffi`, because the guarantee ends at the C boundary.
- Effect polymorphism for higher-order functions (`map` has whatever effects `f` has) is
  inferred and never written by users.
- Output, clock and randomness are effects but not authority, so they're never gated (as in
  Helix).

Inference and `fastc effects` arrive in M4. Declarations and ceilings are designed now so that
adding them later doesn't break signatures.

## 9. Concurrency

Nothing aliases, so tasks can't race. That's the guarantee Rust gets from `Send`/`Sync` and
lifetimes, here falling out of value semantics.

```
pages = par for url in urls { http.get(url)? }    # structured: all tasks finish here
t = spawn crunch(chunk); result = t.wait()
(tx, rx) = channel[str]()
```

- **Sharing is marked at run time, at the boundary** (as in Lean 4). When a value crosses
  `spawn`/`par`, its object graph is flagged shared once, and only flagged objects use atomic
  counts. That's simpler and more reliable than proving it statically through generics and
  closures. Cost: one branch on each decrement, measured on k7 before we accept it.
- Parallelism is always explicit, never automatic. Helix's numeric kernels were memory-bound,
  and its one "win" over C used 4× the CPU.
- No `async` colouring. v1 runs tasks on a thread pool.

## 10. Modules, packages, C interop

From Helix ADRs 0013, 0019 and 0040, nearly unchanged:

- `import a.b.c` maps to `a/b/c.fc`. Imports use identifier segments only, so they can't escape
  the project. `import geometry.{Shape, area}` checks the names at the import and says when a
  name exists but is private.
- A dot after a module name reaches any export: `shapes.area(s)`, `x: shapes.Shape`,
  `shapes.Circle(r: 1.0)`. Importing a type by name brings its variants; a variant can't be
  imported alone (ADR 0041).
- **Private by default; `export` to expose.**
- **Modules contain definitions only.** Importing never runs code; only the entry file has side effects.
- The module contract, with name resolution, another module's `main`, private `extern`s and the
  loader's limits, is [ADR 0113](adr/0113-module-contract.md); local modules are Preview.
- `fastc.toml` plus a generated lockfile. Resolution happens at `add`, never at install;
  `sync` and `verify` only fetch and check sha256. Packages are **source only, with no build
  scripts**. The hash, not TLS, is the trust boundary. Implemented, experimental:
  [ADR 0051](adr/0051-packages.md).
- Workspaces (one level) come later.

**C interop** is the day-one ecosystem: SQLite, libpq, zlib, BLAS and so on.

```
extern "sqlite3.h" link "sqlite3" {
    fn sqlite3_libversion() -> cstr
}
```

- [ADR 0042](adr/0042-c-interop.md) narrows this: no raw pointers cross at
  all. Scalars, borrowed strings and buffers, and handles with a destructor
  do.
- `export fn … with c` emits a C header, so fastc code drops into C projects.

## 11. Tooling: one binary, and every question answerable by it

| Command | Notes (Helix origin) |
|---|---|
| `fastc run app.fc` | Compiles to a cache, then runs. The `.fc` may be omitted; it's appended, never substituted. |
| `fastc build -o app` | Native binary. `--debug` links `Tracker` and adds ASan/UBSan. |
| `fastc check [--json]` | The fast front-end loop. JSON from day one, for editors and agents. |
| `fastc fmt` | **Token-based**: re-emits the source bytes and changes only whitespace. No options, no `fmt: off`. Formats files that don't parse. Wraps lines past 100 characters (sum types, method chains, argument, parameter, field and list groups; docs/next-batches.md B3.4). Property test: `lex(fmt(s)) == lex(s)` (Helix `src/fmt.rs`). |
| `fastc test` | Runs `test "name" { … }` blocks written beside the code, each in its own process, under the sanitizers by default. `assert` shows both sides of a comparison. Finding no tests fails. Preview ([ADR 0052](adr/0052-tests.md), ADR 0070); `assert … fails` and test cases ([ADR 0093](adr/0093-test-failures-cases-output.md)) too. Doctests are not planned yet. |
| `fastc doc`, `describe`, `search` | Every public name has a signature, one sentence, a CI-executed example, and `notes` for surprises. `search` matches what a function *does* ("repeated header" finds `get_all`). A guard test fails if any builtin lacks an entry. |
| `fastc effects` | §8. |
| `fastc new/add/sync/verify` | §10. |
| `fastc run --watch` | Re-checks on save; a failed check keeps the old build running. |
| `fastc explain-c FILE` | Shows the C emitted for a program, replacing Helix's `jit-explain` (the draft named a function; the command takes a file). |
| LSP | v1.x. It's a thin layer once `check --json` and `describe` exist. |
| `record` / `replay` | Post-v1: tape every effect call for deterministic crash replay (Helix black box). |

**Diagnostics** follow Helix's `src/error.rs` and `src/suggest.rs`:

```
error: `sum` is not a function
  --> stats.fc:2:7
2 | print(sum(xs))
  |       ^
help: `sum` is a method: `xs.sum()`
```

- Format: `error:`, then location, then the source line with a caret, then **at most one**
  `help:` line, and no help line at all when there's no hint.
- Suggestions apply three rules in order:
  1. a table of other languages' spellings (`null`/`nil`/`None` → `none`, `&&` → `and`,
     `println` → `print`);
  2. function ↔ method crossings;
  3. near matches within one edit, with **no fallback**. A wrong suggestion is worse than none:
     Helix's `nil` once suggested `pi`.
- All message text lives in **one table**, so fixing a message is one edit, not 41.

**Made for agents** (Helix ADR 0062): fresh agents build real programs with only the binary and
`AGENTS.md`, and every mistake they make is treated as a defect. Fix it at the most reliable
level:

1. make the guess work;
2. refuse it with the fix;
3. lint it.

Documentation is the last resort. `AGENTS.md` examples are compiled in CI.

## 12. The compiler (Rust)

```
crates/
  syntax/    lexer, parser (lossless CST, error-tolerant), formatter
  check/     name resolution, bidirectional type inference, exhaustiveness, effects
  ir/        typed IR; desugaring of every derived form into one core
  opt/       Perceus RC insertion, borrow/reuse/escape, lambda specialization, fusion
  emit_c/    C emission with #line directives back to .fc sources
  cli/       the `fastc` binary (§11)
runtime/     the C library in this repo today (allocators, Tracker, arena, str, vec, map, panics)
```

- **One core, many spellings desugared.** `where`, `do`, spread, ranges, `it`, `sort_by` and
  `for` all lower to a small core IR before any analysis. Helix's rule, with the reason it
  exists: every "two spellings, one concept" eventually diverged.
- The runtime gains RC/copy-on-write strings, arrays and insertion-ordered maps, plus
  iterative drop and size caps. The existing `Vec`/`Map`/`Str`/`Tracker`/arena are the starting point.
- Generated C is readable, keeps source names, and maps back to `.fc` lines through `#line`,
  so gdb and sanitizer reports point at your code.

## 13. Process gates, from day one

Helix built these after being burned. We start with them:

1. **One gate script** (`scripts/gate.sh`) with checked exit codes, run before every commit,
   and the same script in CI. Helix's CI was red on 4 of 6 jobs for two months and nobody saw it.
2. **Every fix ships with a regression test seen failing on the old build.**
3. **Golden outputs are written by hand**, never blessed from the compiler's own output. An
   oracle that shares code with the thing it checks is blind ("all three engines agree because
   all three are equally wrong").
4. **Differential testing** across `-O0`/`-O2` and gcc/clang. There's no second engine. If a
   reference interpreter is ever added, it's a test oracle only.
5. **Stranger fuzzing** with a never-crash oracle, plus "generated C is warning-free".
6. **ADRs** (`docs/adr/`) for every semantic decision. **Semantics are settled before
   shipping**: Helix changed `/`, `std` and bare-name resolution after release.
7. **A deprecation path** exists before 1.0, so wrong behaviour can be fixed without silent breakage.
8. **Release notes are a program**: each claim in them is executed before tagging.
9. Benchmarks have a single source of truth for numbers. Docs quote it and nothing else.

### Code hygiene: where Helix's code got messy, and the rule that stops it here

Measured on Helix at v0.14.0-18 (120k lines of Rust in 153 files, one crate):

| In Helix | Rule here | Enforced by |
|---|---|---|
| Three engines that must agree. The tests assert "engines disagree" or "tree-walker and VM disagree" ~80 times, and also check that their error messages match. | One engine (generated C), so there is nothing to keep in sync. | Architecture (§12) |
| `main.rs` is 4,404 lines with 79 functions (CLI, doc rendering, JIT explain, packages, Python). Six more files are over 3,500 lines. | No source file over 1,000 lines. Split by concern before adding. | `gate.sh` |
| 56 dependencies and 127 `cfg(feature)` sites. The build is a different program per feature set. | The compiler uses only `std`. The runtime uses only libc. No feature flags. | `gate.sh` (Cargo.lock) |
| 29 `HELIX_*` environment variables (`NOJIT`, `NOVM`, `DF_ENGINE`, `BOX`, `FOLD_DUMP`, …) silently change behaviour. | Three settings (`CC`, `FASTC_CACHE`, `FASTC_STRICT`), all listed in `fastc help`. A new one needs a reason in this doc. | `gate.sh` |
| Comments as changelogs: 749 "ADR n", "used to" or "was X s" references in `src/`. 25–33% of the big files are comments, and benchmark essays live in source headers. | Code comments say what the code does and why. History goes in git and ADRs, and numbers go in one benchmark file. | Review |
| Errors are raised in each engine separately. 17 tests exist only to catch "error-message divergence" between them. | One panic function, `fc_panic`: one format, exit 101, used by generated code and by the runtime itself (out of memory, tracker). | `runtime/tests` checks the exit status of every panic path |

The first version of this repo already had problems of the same kind. All are fixed:

- **Two products in one directory.** `runtime/` carried the earlier general-purpose C
  library (arenas, maps, vectors, `Result`, `let`/`var` macros), which the compiler never used.
  It now holds only what generated code calls. The old library is preserved in git at
  `7d29464`.
- **Two panic paths.** Runtime-internal failures went through a second function that
  `abort()`ed (exit 134), while language panics exited 101. Now there is one, `fc_panic`.
- **Debug checks that slowed down with program size.** Every free walked the tracker's whole
  live list. Now the header sits at a fixed offset, so each check is O(1).
- **Unprefixed names.** `Allocator`, `heap`, `min`, `panic`, `let`… would have collided with
  user C code once `extern` arrives (M4). Every runtime name now starts with `fc_`/`Fc`/`FC_`,
  apart from the `i64`/`u64`/`usize`/`f64` typedefs.

## 14. Left behind from Helix, and why

| Helix feature | Decision |
|---|---|
| Tree-walker + VM + JIT, `test --engines` | **Gone.** One compiler means one semantics. This removes Helix's biggest bug class. |
| `missing` with three-valued logic (`missing + 1 = missing`) | Replaced by checked `T?`. Kleene `==` needed an AGENTS warning and a second equality relation. |
| `try` catching all runtime errors as strings | Replaced by typed `T ! E`, `?` and `catch`; bugs panic. |
| `Unknown` / permissive gradual typing | **Gone.** It weakened with every new type. |
| Silent integer wrapping | Checked arithmetic, with explicit wrapping ops. |
| Implicit `acc` in `reduce`, `let … in`, `@col` sigil, predicates-as-values in core | Gone. Library territory or redundant. |
| Load-time constant folding, call-site re-typing, automatic memoization | Gone. Static types plus gcc cover these, and memoization was audit bug #1. |
| Auto-parallel kernels, explicit SIMD | Gone. Parallelism is explicit; vectorization is left to gcc. |
| DataFrames, tensors/autodiff, bio formats, Postgres/SQLite drivers, HTTP server, Python bridge, UI apps/markup, charts, mobile OS, `emit rust` | **Not in the compiler.** Libraries later, via packages or C. Helix's own adoption review: "depth on ONE focus area"; the compiler binary is the language and its tools, nothing else. |

## 15. Milestones

The original language milestones below retain their historical numbering.
The engineering roadmap separately tracks M8, the [agent-native semantic
engine](agent-native-semantic-engine.md), with SE0–SE8 acceptance milestones.
It extends tooling without changing language semantics or executable contracts.

| | Scope | Exit check |
|---|---|---|
| **M1: core** | Cargo workspace; lexer, parser, `fmt`; `int`/`float`/`bool`/`str`; functions, `if`/`while`/`for`/ranges, arrays, `print`, interpolation; emit C; `run`, `build`, `check --json`; gate script | Hand-written goldens pass; leak, ASan and warning gates green; fib and loop benchmarks ≤ 1.2× C |
| **M2: data** | records, spread, sum types, exhaustive `match`, destructuring, `T?`, `T ! E`, maps, tuples, built-in generics, diagnostics with suggestions, `test` and doctests | wordfreq ported; the four n-vs-4n accumulation tests are linear |
| **M3: speed** | borrow, reuse, escape, lambda specialization, fusion, string SSO | Helix kernels k1–k9 ≤ 1.5× C |
| **M4: scale** | modules, packages, user generics, `extern`/`export`, effects inference, `doc`/`describe`/`search` | A real program using SQLite through `extern`; `fastc effects` correct on examples |
| **M5: concurrency** | `spawn`, `par for`, channels, shared marking | TSan clean; parallel kernels beat single-threaded C on wall time *and* report CPU |

**M1 status (2026-12-06):** scope done, and the gate is green: 19 goldens
(debug + release, gcc + clang, `-Werror`), leak and ASan gates, and sabotage
runs showing the gates fail when ownership is broken. Benchmarks: loop 1.00×,
sieve 2.3×, fib 3.1×. **fib misses the 1.2× exit check.** The cause is the
checked `+` blocking gcc's recursion-to-loop rewrite. Unchecked `+` matches C,
so meeting the target means either loosening the target for checked
arithmetic or finding cheaper overflow checks. This is listed as an open
question.

**M2 status (2026-12-06):** records are done. They compile to C structs
held by value; a record's runtime descriptor (`FcType`, kind `FC_T_REC`)
drives its release, retain, equality and printing. Assignments through a
path (`p.xs[i].y += 1`) change the variable in place: each array on the
path is made unique first, so `st.xs.push(e)` is O(1) amortized.
`st = State(...st, n: …)` followed by `st.xs.push(e)` is linear too
(checked at 50k and 200k): the assignment releases the old `st`, so `xs` is
unshared again before the push. Field moves (§ "Making it fast",
point 2) would still save the retain/release pair.

Sum types and `match` are done. Records and sum types share one table: a
record is a type with one variant. A sum compiles to a `uint32_t` tag and a
union of one struct per variant, and its descriptor (`FC_T_SUM`) lists the
variants, so the runtime's release, retain, equality and printing handle
both kinds through one helper (`fc_fields_of`). A `match` copies its
scrutinee once and binds names as views into that copy (a variable that
can't change is used as it is).

`T?` and `T ! E` are done, as §6 describes. Optionals, error unions and
results are C structs named on first use (`opt0_t`, `errs1_t`, `res2_t`);
every type's release and retain are generated for that type, so dropping a
value never walks a descriptor. On the error benchmark (200k inputs, 20%
failing, errors passed up two levels, 50 rounds) fastc is 1.0× hand-written
C with status codes, Rust is 0.8× and Go is 8.7× (each error is a heap
allocation, and `errors.As` is a run-time search). Rust's lead comes from
its integer parser and from fastc's slower number formatting while building
the inputs; the error path itself measured as fast as C's. `to_int`
skips per-digit overflow checks for up to 18 digits, which can't
overflow.
Next: tuples, maps and wordfreq.

**M3 status (2026-12-06):** Helix's k1 to k5 and k9 are ported with
their C, Rust and Go sources, and all run within 1.2× C with every check
in place (k1 0.44×, k2 1.01×, k3 1.00×, k4 1.19×, k5 0.99×, k9 0.96×;
sieve 1.00×). k5 needs [ADR 0012](adr/0012-proven-checks.md): comparisons
of values that can't be NaN, and counters checked once before their loop.
k7 (word count, phase 2) runs at 1.49×: building each word and two map
lookups per word, with C's 2.2 MB peak (`bench/hashing.md`).
Bounds checks are hoisted by emitting the innermost qualifying range loop
twice behind one guard, for an array's reads and its stores
(`xs[i] = v`, ADR 0096 section 9), and since ADR 0118 for indices affine
in the loop variable (`xs[i - 1]`, `g[y * w + x + w]`, `z[k * n + i]`), whose
values at the loop's two ends the guard checks, along with the arithmetic
written in them, which that copy then computes unchecked; in that copy, a body of only `s += xs[i]`
checks its overflow once per block of additions, and arrays a loop writes
are tested once for overlap with the others it names, then accessed through
`restrict` pointers (ADR 0118). Since ADR 0124 a two-level nest of such
loops is tested once before the outer loop, indices masked into range
(`counts[code & mask]`) and literal increments of array elements (after one
pass over the elements) lose their checks, and the copies with `restrict`
pointers become helper functions with `restrict` parameters. Loops that call
functions are left alone, since the copy cost gcc's inlining more than the
checks (30% on errors).
Copy-on-write checks are hoisted for arrays a loop can't share. On Linux,
blocks of 2 MiB and more are huge-page mappings that grow by `mremap` to a
2 MiB-aligned address, so their huge pages move whole; k1's lead over C is
that, and C with glibc's huge-page tunable runs k1 in about 120 ms.
Reserving capacity before a pushing loop measured no further gain once
growth was cheap, and a local write cursor would save about one cycle per
push, so neither is done. k7 needs maps, so it isn't ported yet.

**Roadmap phase 0 status (2026-12-06):** tuples, sized integers, lambdas
and `for (k, v)` are done, as [ADRs 0005–0007](adr/) settle them. A tuple is
an unnamed C struct (`tup0_t`). A sized integer is its C type with its own
checked operations (`fc_add_i32`). A lambda never exists at run time: the
array builtins become loops with its body inside, and a function with a
`fn(…)` parameter is compiled only as copies, one per distinct function
passed to it, which receive what the lambda reads as extra parameters.
Recursion that passes its parameter on reuses its copy; a call that would
need copies without end is a compile error. wordfreq's shape, counting
into an array of `(str, int)` and sorting by `(-count, word)`, is a golden.

## 16. Open questions

1. **Name**: rename, still undecided. It should be simple and unused, and source files use
   the full name as their extension (`main.<name>`). Checked on 2026-12-06: every short
   English word tried (quill, wren, flint, reed, …) is taken on crates.io. Free on crates.io,
   with no programming language using them on GitHub: Lirra (24 repos match), Orvo (181),
   Olka (285), Vinto (417), Kerkis (Greek, 6), Tuppu (Akkadian, 25), Edubba (Sumerian, 22),
   Ostrakon (Greek, 23).
2. **Relation to Helix**: a separate language, or eventually Helix's compiled backend? The
   overlapping syntax makes the second possible.
3. **fib benchmark vs checked arithmetic**: fib is 2.8× C because the overflow check on
   `+` blocks gcc's recursion rewrite. Either relax the M1 target for checked code, or look
   for a cheaper check (e.g. widen to 128-bit and test once per function).
