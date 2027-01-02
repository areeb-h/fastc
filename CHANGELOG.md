# Fastc changelog

## Unreleased

### Changed

- `fastc fmt`, wrapping a line past 100 characters, puts plain elements
  next to each other on one line while they fit: `report(` … `b, start,
  end,` instead of three lines. An element with brackets, a name or a
  type keeps its own line. Code that is already wrapped isn't changed.

### Fixed

- A route whose handler takes a `[byte]` body and returns nothing made
  generated C the C compiler refused. It answers 204, as one without a
  body does.
- A string, an array or a map whose last use is in a tuple (`return (xs,
  s)`) is moved into it. It was counted once more and then released
  (ADR 0067).
- A program's C no longer differs from run to run when a loop writes two
  arrays, each at two forms of index (`a[i]`, `a[i + n]`): their tests and
  pointers came in the order of a hash set (ADR 0118).
- Decoding an array of records builds only the fields the program reads,
  as decoding one record does (ADR 0079). Since ADR 0080 every field was
  built. Decoding `bench/json/select.fc`'s 20,000 orders takes 18.0 ms
  instead of 24.7.
- A decoded record's field that the program only changes in place, with
  `.truncate(n)` or `write_le` and its like, is built (ADR 0079), and so
  is a record with a layout that is only written as bytes. They were left
  empty.
- `==` and `!=` between two decimal constants of one type, in another
  constant's value (`const SAME = RATE == 0.075d`), were computed as if
  the two always differed. They compare the values now, as a running
  program does (ADR 0116, golden `decimals`).
- `.copy()` of a type declared `opaque` (ADR 0062), std.auth's `Secret`
  included, was refused as holding "a function value": the refusal
  meant for the function values the compiler makes had caught every
  opaque type since ADR 0062. An opaque record copies as any record
  does, out of a region too (golden `region`).
- `write_le`, `write_be`, `push_le` and `push_be` work on a place of a
  `mut` binding (`packet.data.write_le(0, x)`, `rows[i].push_be(x)`),
  as `push` does (ADR 0069, amendment of 2026-12-22). They were refused
  as "`[byte]` has no method `push_le`", with a help naming another
  method that exists. An array reached through a field or an element
  is copied first when another value shares it (golden `layouts`).

### Research

- Self-hosting: decimals (ADR 0086) and module constants (ADR 0116) in
  the checker port (ADR 0097 §§32-33). No file is skipped for either.
- Self-hosting: lambdas with typed parameters (ADR 0116) and
  `assert … fails` (ADR 0093) in the checker port (ADR 0097 §34).
- Self-hosting: routes, guards, CORS origins and `openapi` calls (ADR 0057)
  in the checker port (ADR 0097 §35).
- Self-hosting: clashes in route tables, the first pass after the bodies
  (ADR 0097 §36).
- Self-hosting: copies of generic functions and types (ADR 0097 §37).
- Self-hosting: the JSON, row, option and property conversions the compiler
  writes, and the fields nothing reads (ADR 0097 §38).
- Self-hosting: functions passed as arguments, std.par's workers and
  function values, the passes that leave no function type in a program
  (ADR 0097 §39). A specialized copy's label in the generated C is now a
  hash of the compiler's own text for its functions.
- Self-hosting: what each function may do and wait for, `sync`, and each
  `std.memory` block used up once on every path, checked on the finished
  program (ADR 0097 §40).
- Self-hosting: who holds each value, `borrow`, regions, and what the
  generated C may leave out: snapshots, counts, arrays and loops
  (ADR 0097 §41).
- Self-hosting: the first part of the C generator, the C of every type and
  its helpers, byte for byte the Rust one's (ADR 0097 §42,
  `scripts/self-host-emit.sh`).
- Self-hosting: the C generator writes a program's whole C, with every
  optimization off, byte for byte the Rust one's (ADR 0097 §43).
- Self-hosting: the C generator's optimizations. The port writes the C a
  build writes (ADR 0097 §44).
- Self-hosting: `compiler/` is a package of its own, its large modules split
  and its drivers and benchmarks in folders (`compiler/README.md`).
- Self-hosting SH4f, fifth step: logs and panic holes (ADR 0097 §27).
  The checker port now checks std.log's calls (the message and its
  fields, `event:`, the `Log` constraint along each field path, one set
  of fields per event) and the holes of `panic` messages, and checks
  `assert` as Rust's parser rewrites it, with a side that isn't pure
  bound once. No function is skipped for panic holes or log calls any
  more: 41,427 functions are checked at parity, up from 40,264.
- Self-hosting SH4f, sixth step's first part: layouts and bytes
  (ADR 0097 §28). The checker port now checks `layout(c)` and
  `layout(packed)` and computes each layout record's offsets, and
  checks `read_le`, `read_be`, `write_le`, `write_be`, `push_le`,
  `push_be`, `[byte]`'s `to_str` and `.copy()`. 43,255 functions are
  checked at parity, up from 41,427; std.memory's blocks and regions
  are the step's next parts.
- Self-hosting SH4f, sixth step's second part: std.memory's blocks
  (ADR 0097 §29). The checker port now types `Block[T]` and checks
  `memory.alloc`, `free`, `to_array` and `size`, a block's count,
  elements and walks, and every refusal of a block held in another
  value, captured by a lambda, made a function value or a `mut`
  parameter. No graph is skipped for holding std.memory: 46,798
  functions are checked at parity. The check that each block is used
  up exactly once is SH5's, with the ownership facts.
- Self-hosting SH4f, sixth step's last part: regions (ADR 0097 §30).
  The checker port checks `region name { … }` as a block whose name it
  keeps, so no function is skipped for a `region`: 46,870 functions
  are checked at parity. What may leave a region is checked on the
  checked program, with SH5's facts.
- Self-hosting SH4f, seventh step's first part: explicit type
  arguments (ADR 0097 §31). The checker port now checks calls written
  with type arguments, `empty[str]()`, `json.decode[Order](text)`,
  `xs.first_or[int](0)` and `m.f[T](…)`, with every refusal Rust
  makes. No function is skipped for them: 47,170 functions are checked
  at parity, up from 46,870.

## 0.3.3 — 2026-12-30

A security release. Rebuild servers that use std.json's `check:` functions,
servers of several workers that use a database, and programs built with
Clang. Where no versions are given, take every earlier release that has
the feature to be affected.

### Security

- std.json: std.http handlers that wait in a `json(check: …)` function each
  keep the elements of the array they are decoding to themselves. Affects
  0.2.10 to 0.3.2.
- std.json: decoding an array inside a `json(check: …)` function no longer
  disturbs the array its value belongs to when that array's elements aren't
  a multiple of 8 bytes, such as records of one `bool` or `i32`.
- std.postgres: a connection opened before `serve_workers` is refused in the
  workers: open it in each worker's `setup`.
- std.sqlite: so is a connection with a transaction or a `rows` loop open
  before `serve_workers`, or in exclusive locking mode.
- A loop that never ends is kept when Clang is the C compiler.
- A local or parameter can't be named `panic`: a function given under that
  name was taken for the built-in, and the program went on without a value.
  Choose another name for it.

### Better

- std.log writes a line in less time: std.http's access log builds each line
  where it waits instead of copying it.

## 0.3.2 — 2026-12-30

A security release. Programs that use `Secret`, `std.auth` or `std.action`
should be rebuilt with it: 0.3.0 and 0.3.1 are affected by the first item.

### Security

- `?` on a call whose result or error holds a `Secret` passed on an error
  that had already been wiped, so the program crashed or saw another error
  of the set than the one that failed. The error is now copied first, in
  functions and in `transaction` blocks.
- A failed `assert` comparing with a revealed secret shows neither side: a
  failed `!=` printed the other side, which was equal. What `assert …
  fails` prints of a call given a secret no longer shows its result or its
  error's text.
- A missing map key's panic shows a number or `bool` key and no other,
  since a text key may come from a client, and a slice that cuts a
  character names the character's bytes, not the character.
- The rule for what a `panic` or `assert` message may show follows an
  index, a slice, `?`, `catch` and `with`, and looks into branches and the
  arrays, tuples, maps, records and variants written in the message. A
  message refused by this names the value first: `value = p.xs[0]`, then
  `{value}`.
- Text interpolated from a revealed secret is wiped when it is freed, as
  the results of string methods are.

### Fixed

- Building a record that holds a `Secret` no longer walks everything else
  in it, which was slow for a record with much data and could take
  exponential time for one sharing its parts. Leaving a `region` no longer
  scans every live secret.
- A line of the access log takes 55% fewer instructions to write.

## 0.3.1 — 2026-12-26

### Added

- `fastc agent cheatsheet`: a compact (~4.4 KB, ~1,100-token) one-page reference
  designed so small and fast AI coding models can hold the entire Fastc mental
  model in working memory, with a 5-step verification loop, 20-row
  do-not-write / write-instead table, complete tested mini-system (records,
  `fails`, `decimal[18, 2]`, `Secret[str]`, unit and property tests), and a
  task-to-recipe picker.
- Two new verified embedded recipes (`fastc agent recipe`): `secure_ledger`
  (double-entry postings with `decimal[18, 2]` + `HalfEven`, `Secret[str]`
  operator keys via `std.crypto.same`, typed `LedgerError` failures, and a
  property test verifying balance conservation) and `parallel_stats`
  (deterministic `std.par.map_reduce` and `par.sum` with unit and property
  tests), bringing the embedded catalog to 26 recipes.

### Improved

- Diagnostics now give exact Fastc replacement hints for 14 additional
  cross-language mistakes commonly written by both humans and coding assistants:
  top-level and statement `//` comments (`#`), `let mut x = …` (`mut x = …`),
  `fn f(mut x: T)` (`x: mut T`), `struct` (`type Name(field: T)`), `enum`
  (`type Name = A | B`), `trait` (`interface Name { … }`), `class`, `try { … }`
  (`expr catch …`), `switch` (`match`), `elif` / `elsif` (`else if`), `x -> …`
  and `() -> …` lambdas (`=>`), `.length` / `.len` / `.size` field access
  (`.count()`), and 3-segment `import std.module.Symbol` (`import std.module.{Symbol}`).

## 0.3.0 — 2026-12-25

### Security

- Compiler- and runtime-enforced `Secret[T]` zeroization: `Secret[T]`
  and any record, sum, optional, tuple, error set or closure holding one
  wipes stack slots, by-value parameters, temporaries, borrowed bindings
  and resumable task frames via an un-eliminable `fc_wipe` barrier, and
  tracks heap allocations so drop, resize, COW clone, slicing, `region`
  exit and task cancellation erase secret memory before release. Debug
  builds (`--debug`) assert zero live secret allocations at exit, and
  failing `assert` comparisons touching a `Secret[T]` (including through
  `.reveal()`) redact the secret side instead of printing its value.
  Derived subkeys in `std.auth` and `std.action` are wrapped in
  `Secret[[byte]]`, and `std.process.env_secret` wraps raw environment
  bytes in `Secret` before UTF-8 decoding. Browser/WASM builds wipe
  linear memory with volatile byte stores (WASM value stack and JS host
  copies remain outside it).
- `std.auth` hardens `sign` expiry addition with 64-bit saturation,
  validates `unsign` tag length before HMAC, caps `phc` input at 256
  bytes before splitting on `$` or `,`, and wraps `key_of` decoded bytes
  in `Secret` before checking length so rejected short keys are wiped.
- `std.http` streams file responses without buffering whole files,
  counts file-sending descriptors against connection limits, defaults
  `http.redirect` to same-site paths unless `external: true` is passed,
  and refuses HTTP/1.1 requests without a valid single `Host` header
  (400, RFC 9112 section 3.2).
- `std.postgres` decides its target before connecting, refuses service
  files, and no longer treats `localhost.` or `127.1` as local.
- Raw Unicode bidirectional control characters in source are refused
  (write them with `\u{…}`). `sleep` is refused inside `transaction`
  blocks and functions containing a `region`. Every manifest reader
  (including `fastc test DIR`, `fastc add` and the LSP) enforces the
  manifest trust rule and refuses manifests writable by other users.
- `assert load().email == "x"` follows the rule for what a panic may
  show: with a call in it, a field its type keeps from logs was printed.
  So do an `assert`'s own message, `assert ok, "bad {p.value}"`, and a
  message that is only a field, `panic(p.value)`.
  An `assert` inside a side of another no longer takes its names, which
  refused valid programs with "`_assert_left` is immutable".
- `std.auth`'s `unsign` cuts what it is given in at most three parts;
  text of many dots made a string for each before it was refused.

### Changed

- On a file response, `res.body` is empty; read the whole file with
  `res.body_bytes()`.
- `http.redirect` allows same-site paths only unless the caller passes
  `external: true`.
- A client that sends HTTP/1.1 requests by hand must send `Host`.
- Spreading a record into another type, `Row(...view)`, is refused when
  it takes a field with a `visible:` rule and `Row` has no rule for it:
  the rule was dropped without a word. Give `Row` a rule, or write the
  field out where showing it is meant.
- `.copy()` now accepts `opaque` types (including `Secret[T]`), while
  refusing handles, blocks and function values even through generic type
  arguments.
- `write_le`, `write_be`, `push_le` and `push_be` now accept any mutable
  place (`packet.data`, `rows[i]`), evaluating indices first and
  preserving copy-on-write uniqueness on nested shared arrays.

### Fixed

- `[float].sum()` past the largest float is an infinity; it was NaN, for
  an array and for a pipeline run as one loop.
- std.http reads every `Connection` header, not the first alone: `close`
  in any of them closes.
- A project with a `[log]` table builds again when it uses `std.par`,
  std.sqlite or another module with C of its own: the log defaults were
  written before the lines the driver reads, so the thread pool and the
  library weren't linked.
- `x: T? = f() catch none` is accepted: the error becomes `none`, in a
  `catch e =>`, a `catch e { … }` block, and an `if` or `match` handler
  too. A `transaction` block's value is checked against the type written
  for it: `s: str = transaction … { … ; "" } catch …` was refused.
- A test's `assert a.balance == 5` may read a field of a record that
  isn't written in logs, like one with `visible:` rules; a value that
  isn't written in logs itself, like a `Secret`, is still refused.
  Elsewhere the message talks of an `assert`, not of a log line.
- `fastc explain layout`, `resources` and `sql` read a library module,
  one with exports and no `main`; `layout` writes a generic type's
  arguments (`Secret[str]`); `sql` says a nested `transaction` block
  begins with `SAVEPOINT`, where it said `BEGIN IMMEDIATE`.
- The help for `push_be` and `write_be` of a layout record says how to
  write its fields; it showed a read.
- `decode` refuses a JSON number past the largest `float`, like `1e400`,
  as out of range. It gave an infinity, which `encode` then refused, so a
  route answering what it was sent gave 500 instead of 400. Forms and
  command-line options too, and a route's float query parameters.
- A decimal compares with an integer variable (`price * qty > qty`), and
  an integer or negative literal is read where an optional decimal is
  expected.
- A property test's input holds at most 5,000 elements, characters and
  containers, so a type that holds many arrays of itself no longer runs
  out of time.
- std.json's errors show at most 64 bytes of a value they refuse; a 400
  could be as long as the number sent.
- `routes.allow(rule)` no longer hides a table from `openapi`, `fastc docs
  --openapi` and the check for routes that clash: the document lists the
  route with its 403, and two routes for one method and path behind
  `allow` are refused when compiling, where the second was never served.

### Added (ADR 0086 DE2, JSON)

- Exact decimals in JSON (experimental): `encode` writes a decimal as a
  JSON number with all its digits, `"net":149.90`, and `decode` reads a
  number's text, never through a float: `1.5e2` is 150, and a number the
  type can't hold exactly is an error at its position, not rounded.
  Forms, `json(…)` clauses, `process.options()` and `std.http` bodies,
  answers and query parameters take decimals the same way; OpenAPI gives
  a number with the type's range. A JSON string isn't read as a decimal.
  SQL parameters and rows still refuse them.

### Added (ADR 0086 DE1)

- Exact decimals (experimental): `decimal[P, S]` holds P digits, up to
  38, S of them after the point. `0.075d` is an exact literal, and an
  unsuffixed one is exact where a decimal is expected. `+`, `-`, `*` and
  comparisons are exact, their result types wide enough for every value;
  a result past 38 digits is refused when compiling. `/` is refused:
  `.round(scale:, mode:)`, `.div(b, scale:, mode:)` and `.checked_div`
  name how to round (seven modes, no default), `.fit(P, S)` and
  `.checked_fit` narrow, `text.to_decimal(P, S)` reads text without
  rounding, and `to_float`, `units`, `abs`, `min`, `max` and an array's
  `sum` complete them. Floats never convert to decimals. SQL, `extern` and
  std.memory blocks refuse decimals for now (JSON: next entry).
  Property tests generate them, and `assert` and std.log show them
  (a log field is their exact text). `scripts/decimal-differential.py` compares generated
  programs with Python's `decimal`. New recipe `invoice`; new
  capability `exact_decimals`; `fastc docs decimal`.

### Added (ADR 0101 P1)

- Property tests (experimental): a test with parameters, `test
  "reverses" (xs: [int]) { … }`, runs on 100 generated arguments in one
  process, small values first and edges often (0, -1, each type's ends,
  `""`, `[]`, `none`, characters of two to four bytes, `-0.0`; never NaN
  or an infinity). Numbers, `bool`, `str`, arrays, tuples, maps,
  optionals, records and sums can be generated; functions, handles,
  memory blocks and sealed or opaque types are refused where they're
  written. A bare `return` skips an input, and skipping more than 90%
  fails. A failure shows `input: xs = [3, 1]` and `after 12 inputs;
  replay with --seed S`; `fastc test` gains `--seed n` and `--inputs n`,
  `--json` gains `"seed"` and `"input"`, and `fastc symbols` lists a
  test's `params`. The generator (SplitMix64 seeding xoshiro256**) is
  checked against the published reference outputs; `std.property`
  holds it and can't be imported by programs. Shrinking is P2: the
  input shown is the first that failed. `panics` on a property is
  refused for now, and a `u64` is generated up to `i64`'s maximum.
  Containers get shorter as they nest, so a type of trees stays small,
  and `property` stays free for a program's own names. The
  self-hosted parser and loader ports read parameters and add the
  import the same way. New VS Code snippet `testproperty`.

### Changed

- `--debug` builds check every fact ADR 0012 leaves a check out on: integer
  ranges, floats that can't be NaN, and a range loop's plain indices (also
  into std.memory blocks) and counters. A wrong one is reported as a
  compiler bug. Release builds keep the same checks. The research switches
  `FASTC_RANGE_FACTS` and `FASTC_RANGE_LOOPS` turn them off, and
  docs/optimization-inventory.md lists every kind of check left out and
  what guards it (ADR 0129 C0).

## 0.2.14 — 2026-12-23

### Security

- Resumable functions (ADR 0107): one cancelled while a call inside the
  lambda of a `map` or `filter` that writes into its source's storage is
  suspended releases the array being written, and one cancelled while a
  later argument is computed frees a std.memory block made for the call.
  Both were leaked.
- A std.memory block written in a std.log message (`log.info("{b}")`) or
  field is refused, as one written into a string is; the compiler stopped
  with an internal error when it built such a program.
- The width and precision of a string hole's format spec are at most
  65535, refused past that when compiling.
- Copies of generic types are built from a list instead of recursively.
  A program needing more than 10,000 copies, or copies whose type
  arguments have more than 1,000,000 parts together, is refused once, at
  the type whose copy went past, so a short program can't exhaust the
  compiler's stack or memory with them.
- std.log's request context keeps its own copy of the route label: its
  first 255 bytes, cut at a character.

### Changed

- A C call given only numbers, `bool`s and strings leaves `borrow`
  parameters alone, so a function with one may log or call `abs(n)`, and
  a loop doing so needs no snapshot. A call given a `[byte]`, a handle or
  other C values, and std.time's `sleep`, still count as changing them
  (ADR 0067 amendment).
- An argument after a std.memory block may hold jumps that stay inside
  it: `?` or `return` in a lambda, `break` or `continue` in its own loop.
  They were refused as leaving before the call.

### Fixed

- A panic in a lambda is reported at the lambda's file and line.
- `match` arms written straight in a `catch e { … }` block are reported
  as such, once, with the form to write (`catch e => match e { … }`),
  instead of as a lambda of unknown type or a missing line break.
- The help for `fails` on a function whose result is a failing function
  says where it belongs: `-> (fn…) fails E`.

### Documentation

- `fastc docs std.NAME --json` describes every export of every module; 87
  had no description. A test keeps it so.
- The agent guide shows `if let` and `FASTC_LOG_FORMAT`, and no longer
  says `transaction` blocks are SQLite's only.
- A threat model and trust base are published (docs/threat-model.md).

## 0.2.13 — 2026-12-22

### Security

- std.memory blocks (O6, experimental): the linear check hands a block
  passed to a call over when the call is made, after every argument. A
  later argument that frees, replaces or passes the same block again was
  accepted, and the call then received a block that was freed twice; one
  that leaves first (`?`, or a `catch` that returns, fails, breaks or
  continues) leaked it. Both are refused now, and an argument that only
  reads the block (`consume(b, b[0])`) is still accepted.
- std.memory blocks made inside a lambda's body (`map`, `filter`,
  `reduce`, the other array builtins and function values) are followed by
  the linear check: a use after `memory.free`, a second free and a block
  never freed are refused there as in a function's own statements. A
  resumable function cancelled while a call inside such a lambda is
  suspended frees the blocks the function owns.
- A loop over a slice of an array that the loop body writes reads the
  slice's own elements: the copy-on-write check placed before a loop no
  longer treats a slice as a loan, so a write copies first while the
  slice may share the array's storage.
- A std.par work lambda with the wrong number of parameters
  (`par.map(xs, (a, b) => a)`) is refused; it was accepted unchecked.
- std.http buffers: a worker holds at most 64 MiB
  (`FASTC_HTTP_BUFFER_BUDGET`) of requests read but not yet answered and
  answers not yet sent, for all its connections together, including the
  request of a handler that has suspended; past it a connection with more
  to read is answered 503 and closed. What is left of a connection's
  input or output is counted with the storage it keeps and copied out
  when less than half of it is used. While more than half the budget is
  held, a partial request making no progress for 1 s, or arriving under
  64 KiB/s after 2 s, is dropped. A worker serves at most 65,536
  connections (`FASTC_HTTP_CONNECTION_CEILING`).
- std.http responses: `.cookie(…)` refuses a name that isn't a token, a
  value that isn't RFC 6265 cookie octets (a value may be in double
  quotes) and a path, domain or `same_site` holding `;` or a control
  character; a header value holding any control character but HTAB, or a
  header name that isn't a token, is refused too. Such a response is
  answered 500, also where `If-None-Match` would have made it a 304. A
  value taken from the request could add cookie attributes before.
- Printing, interpolating or comparing a `layout(packed)` record reads
  each field through its bytes; the runtime loaded misaligned fields
  through typed pointers, which is undefined behavior in C.
- Limits on the size of types and values, so a short program can't make
  the compiler use gigabytes or emit C that overflows the stack:
  - a value whose type would have more than 10,000 parts is refused,
    counted before the type is made (tuples and generic copies), and the
    types of all a program's values may have 1,000,000 parts together;
  - a value may hold at most 10,000 values in place in its records,
    tuples, optionals and sums. A record, sum or generic type declared
    larger, or written for a parameter, result or variable, is refused
    where it is written; so are copies of generic functions, the values a
    function value captures, and those a std.par work lambda captures
    ("captures too much": capture an array instead, or pass them as
    parameters);
  - a type containing itself through a type argument is refused as
    containing itself, and one naming a copy of itself whose type
    argument grows (`type R[T](v: T, a: [R[(T, T)]])`) as having types
    without end;
  - sizes are worked out once per declaration as formulas in the type
    arguments' sizes, so checking stays linear in the program's size and
    the result doesn't depend on declaration order; a program whose types
    are too large to check at all is refused once, as a whole;
  - the C backend works out each type's zero value once, and the
    self-hosted checker (compiler/check) refuses the same declarations.
- `uuid.parse_urn` gives `Form` for a 45-byte text whose first nine bytes
  aren't `urn:uuid:`; one with a multi-byte character across the ninth
  byte panicked.

### Changed by these fixes

Programs that relied on the following no longer compile or are answered
differently:

- passing a std.memory block to a call whose later argument frees,
  replaces, passes again or can leave before the call (bind the result of
  the later argument first);
- std.http cookie values with spaces, `"`, `,`, `;`, `\` or bytes above
  126 (encode them, for example as base64url), and header values with
  control characters other than tab: answered 500;
- values, types and captures past the size limits above.

### Added: `chunk:` and `threads:` for std.par (ADR 0117 amendment, experimental)

- Every std.par call takes `threads: t`, to use at most t threads for
  that call (the calling thread included): `par.map(xs, f, threads: 3)`
  for a memory-bound pass that is slower on every core. Below 1 panics
  where the call is; more than the pool has uses them all.
- `par.map`, `par.map_indexed` and `par.tabulate` take `chunk: c`, the
  fewest elements per piece of work, as `reduce` and `map_reduce` did.
  With `chunk:`, a call splits once it has two pieces rather than at
  8,192 elements, so `par.tabulate(2000, i => simulate(i), chunk: 1)`
  spreads 2,000 slow elements over every thread; before, it ran on one.
  A reduction's `chunk:` also sets its cutoff to two leaves now.
- Neither changes a result: a map's output, and a reduction's tree, are
  the same at every value and every thread count.

### Fixed

- `print` with two or more arguments evaluates each argument once, in
  order: an interpolated argument read early because a later argument
  has effects ran its effects a second time when the line was written.
- A float formatted with a precision is written in full: `"{1e300:.2}"`
  gave only its first 63 characters.
- A pattern of a capitalized name and a `.` with no name after it, as
  while typing `Shape.` in a `match` arm, is reported ("expected a variant
  name"); the parser stopped with an internal error, which ended
  `fastc lsp` and `check-buffer`.
- `fastc build -o PATH`, `fastc build-modules … -o PATH` and the `fastc ui`
  outputs write into an existing device, FIFO or socket (`-o /dev/null`)
  instead of renaming a new file over it, and stage the output in the
  temporary directory rather than beside it. Before, with root's rights,
  `-o /dev/null` replaced `/dev/null` with an ordinary file, and without
  them it failed to create its stage in `/dev`. A new or regular file is
  still replaced atomically, and a symlink is still replaced.
- `fastc fmt` puts a line that closes a block or list inside a call and
  goes on (`}, 5)`, `], b)`) level with the line that opened it; it
  indented it one level deeper before. Seven golden tests are
  reformatted accordingly.
- A record or sum value on the last line of a function that can fail, or
  returned from one, is raised as its error; when the function can't fail
  with its type (`fn main() fails TimeError { … parse(text) catch e { …; t } }`),
  the error now says so, and that `_ = …` keeps it a statement, instead
  of only "`main` can't fail with Time".
- `fastc docs array --json --signatures` writes the element type as `T`
  (`filter(predicate: fn(T) -> bool) -> [T]`) and lists `sort` and
  `flatten` with what they need of `T`; it wrote `bool` in its place
  before. `sort` returns `nothing`, as the other in-place methods say.
- std.io's error variants (experimental) are `InputInvalidLimit`,
  `InputTooLarge` and `InputInvalidUtf8`; 0.2.12 named two of them
  `InputInputInvalidLimit` and `InputInputInvalidUtf8` by mistake. A
  program that matched those names must use the new ones.
- `module.Dot(1)`, a fieldless case written with parentheses, is told
  to write `module.Dot`, not a bare `Dot` that may not be in scope.
- A sum type's name used as a value (`Mark.Dot`) now has help: `Mark`
  is a type, and its cases are written on their own, like `Dot`.
- A function named like a type or a case is refused: "`Fast` is both
  a case of `Mode` and a function". A call could never reach it, since
  the name is the constructor's, and a module graph already refused it.
  A case named like a type ("case `Red` of `Color` has the same name as
  the type `Red`"), two types sharing a case ("`Red` is a case of both
  `Color` and `Shade`") and a type named `InvalidUtf8` ("already a
  type every program has") now get a module graph's messages in one
  file too, where all three said "`Red` is declared twice".
- In a module graph, an error in a type's parameters (an unknown
  constraint) is reported in the type's own file. It was reported in
  the importing file, at an unrelated location. Graph messages about a
  record without fields, a field given twice, a type containing itself
  and lowercase type or case names now read as in one file, a case is
  reported at the case in a type defined there, and two types defined
  in one module that share a case are no longer told to import one of
  them as a module.
- The help for two imported types sharing a case names the module as
  it is imported (`import modlib.flags`), not by its file name.
- The "did you mean" for an unknown type suggests only types in scope;
  in a module graph it could suggest another module's type that wasn't
  imported.
- `shapes.area` or `shapes.Dot` written as a type says "`shapes.area`
  is a function, not a type" or "`shapes.Dot` is a case of `Shape`; use
  that type", and the "did you mean" for `alias.name` suggests only
  names of the kind wanted there: a type for a type, a function for a
  call, a constructor for a construction. It could suggest a function
  where a type was needed.
- A format spec with a leading zero pads numbers with zeros, after any
  sign: `"{7:05}"` is `00007` and `"{-42:06}"` is `-00042`. It printed
  spaces before. A zero spec on anything but a number (`"{name:06}"`) is
  refused, as is a width starting with `0` after an alignment
  (`"{n:<06}"`).
- A loop nest whose outer body declares an array that an inner loop
  indexes (`for i in 0..n { mut row = [0].repeat(n); for c in 0..n {
  row[c] = i } }`) builds again: 0.2.12 generated C that named the array
  before its declaration, and the C compiler rejected it. Such an inner
  loop keeps its own bounds test, as in 0.2.11 (ADR 0124 section 1).
- A `reduce` call (`xs.reduce(init, f)`, `par.reduce`, `par.map_reduce`,
  and a `filter`/`map` chain ending in `reduce`) whose later argument
  changes a variable an earlier argument reads (a call with a `mut`
  argument, an in-place method such as `xs.pop()`, or C writing into a
  lent `mut [byte]` buffer) now gives the
  earlier argument's value from before the change, as every other call
  does: arguments are read left to right. Builtin calls such as
  `xs.contains(xs.pop())` also count in-place methods as changes now
  (goldens `par_argument_order`, `extern_argument_order`).
- A local bound in a block inside an argument (a `catch` handler, a
  block arm) is no longer moved there when another operand of the same
  expression reads it too: `total(d, f() catch _ { ys = d; ys.count() })`
  keeps `d` for the call (golden `move_in_argument_block`).
- Named arguments written in another order than the parameters, and a
  record spread (`Box(...b, k: …)`), are read in the order written too:
  a later argument changing a variable no longer changes or frees an
  earlier one's value; a method's receiver is read before them. Giving
  one `mut` variable to a `mut` parameter and to another parameter is
  refused with named arguments in any order, as it is positionally
  (goldens `named_argument_order`, `err_mut_params`).
- An index or key lookup reads what it indexes before the index
  (`a[0][f()]`, `m[k][f()]`), and a map key is read before the value
  stored under it (`{s: f()}`, `m[s] = f()`, `m[s] += f()`,
  `m[s].push(f())`): an index, key or value that changes a variable no
  longer changes or frees the part read before it (golden
  `index_key_order`).
- A range loop over `a..=b` that writes an array builds with GCC again:
  the `#pragma GCC ivdep` hint (ADR 0118) was placed before the `if`
  that skips an empty inclusive range rather than directly before the
  loop, and GCC rejected the C (0.2.11 and 0.2.12; Clang was unaffected).
  The hint now follows the `if` (golden `loop_inclusive_ivdep`).

### Changed

- On Linux, programs and the runtime are compiled with
  `-fstack-clash-protection` when the C compiler accepts it, so a stack
  frame larger than a page faults on the thread's guard page instead of
  passing it. GCC on Ubuntu already did this; Clang and other GCC builds
  did not. This matters most on std.par's pool threads, whose guard is
  one page (ADR 0117). The compiler is asked once and the answer cached;
  where it only warns (Clang on riscv64) or rejects the flag, it is left
  out, so `FASTC_STRICT=1` builds still work.
- std.par: a thread the pool can't start (a memory or thread limit)
  no longer ends the program with a panic. Calls run on the threads that
  did start, or on the calling thread alone, with the same result, and
  stderr says so once (ADR 0117 section 6.1).

### Research

- Self-hosting SH4e, first step: declarations over module graphs. The
  checker port now loads a file with imports or exports as `fastc
  check` does, resolves its modules, numbers functions and types across
  the graph, checks the type names each module sees, reads qualified
  types (`colors.Paint`) and collects every module's types, signatures
  and overloads, at parity with Rust for each graph the dumps reach.
- Self-hosting SH4e, second step: bodies over module graphs. The
  checker port now checks every function of a module graph in its own
  module's scopes, takes parameter and field defaults from the module
  declaring them, and gives a type the exported functions of its
  module as methods, with Rust's refusals when two modules own a
  method or an import also names it.
- Self-hosting SH4e, third step: qualified names. The checker port now
  checks `module.f(…)`, `module.Circle(…)` and `module.Dot` with every
  refusal Rust makes, so no function is skipped for modules.
- Self-hosting SH4f, first step: `extern` blocks (ADR 0097 §23, which
  also orders SH4f's steps). The checker port now collects handles, C
  functions and constants with their boundary types and every refusal
  Rust makes, and checks calls into C, lent buffers and handles in
  bodies and module graphs, so no file is skipped for `extern` and the
  std modules io, fs, math, crypto and net are checked.
- Self-hosting SH4f, second step: `builtin` marks (ADR 0097 §24). The
  checker port now resolves std's `builtin` marks through a copy of the
  compiler's registry that a test keeps equal to it, with every refusal
  Rust makes, writes the `panic` body of a function the compiler
  writes, and checks std.json's own calls (its scratch stack, its
  string scan and writers that only fail for a float), so std.json and
  std.log are checked and no file is skipped for `builtin`. The
  self-host dumps take a fixture std, to compare a std that disagrees
  with the registry.
- Self-hosting SH4f, third step: type clauses (ADR 0097 §25). The
  checker port now checks `sealed`, `opaque`, `literal`, `without` and
  `json` with every refusal Rust makes: where a sealed type is built or
  an opaque one looked into, what a type gives up and why a bound is
  missing, the JSON options and field rules with their viewers, `Uuid`
  and `literal` text written in the source, std.http's task calls and
  std.sql's renamed variant. `layout` and `table` wait for their own
  steps, a graph holding std.memory for the sixth and calls of std.http's
  route builders for the eighth. Porting it found and fixed a gap in the
  port: an `else if let` branch was dropped.
- Self-hosting SH4f, fourth step: interfaces and operator constraints
  (ADR 0097 §26). The checker port now declares interfaces and the
  operator constraints `Add` to `Neg`, checks that types satisfy them
  in declarations, generic calls and constructions with every refusal
  Rust makes, and calls a constrained type parameter's functions and
  operators through copies for the type, so no file is skipped for
  `interface` or `operator`. Merging main brought std.par's calls,
  operators across modules, qualified patterns and std.json's
  `Refusal` check into the port at parity.

## 0.2.12 — 2026-12-20

### Added: `std.par`, slices P0 and P1 (ADR 0117, experimental)

- `import std.par` gives `par.map`, `par.map_indexed`, `par.tabulate`,
  `par.sum`, `par.reduce` (with `chunk:`) and `par.map_reduce` over
  arrays of plain values, run on a pool of OS threads. Results, float
  sums bit for bit, and the failure reported (the lowest index's error or
  panic) are the same at every thread count: reductions split by the
  input's size alone (at most 4096 leaves of `ceil(n / 4096)` elements,
  or leaves of `chunk:`) and combine in one fixed pairwise tree; float sums use eight accumulators per
  block (ADR 0117 section 3.3), checked against a Python oracle.
- The checker refuses a work function that prints, logs, reads the
  clock, calls `extern` code, takes or returns a counted value (a
  string, array or handle), captures a function value, a `mut` variable
  or a region, mutates a capture, or calls `par` itself; each refusal
  has an error golden (`err_par_*`).
- `FASTC_THREADS` (1 to 1024) sets the threads per call; the default is
  the CPUs the process may use, capped by a cgroup v2 `cpu.max` quota,
  and 1 in a `serve_workers` child. An invalid value stops the program
  before `main` with exit 2. Inputs under 8192 elements run on the
  calling thread; `FASTC_PAR_CUTOFF=0` turns that off for tests.
- `serve_workers` called after a `par` call started threads returns
  `NetError.Other(code: 16)` with a message instead of forking a
  threaded process.
- A stack overflow inside a piece, on any of the pool's threads, ends the
  program as on the main thread (pending output, `panic: stack overflow`,
  exit 101) and a request handler's caller still answers 500. It isn't
  ordered by index: at several threads it ends the program before a
  lower index's failure that hasn't happened yet. Panic messages carried
  out of a piece are cut to 2,047 bytes.
- Programs that don't import `std.par` compile to the same C and the
  same binaries as before (`scripts/par-identity.sh`); the pool, its
  `pthread` link and its runtime build are used only by those that do.
- `scripts/par-tsan.sh` runs every par golden under ThreadSanitizer at
  1, 2, 3 and 8 threads; `make par-check par-tsan` in `runtime/` tests
  the pool alone under ASan, UBSan and TSan. `bench/par` compares K3
  (sums) and K4 (maps) with OpenMP and pthreads C.

### Added: operators for user types (ADR 0120, experimental)

- `a + b`, `a - b`, `a * b`, `a / b`, `a % b` and `-a` on a record or
  sum type call `add`, `sub`, `mul`, `div`, `rem` or `neg`, declared in
  the type's module (exported to be used outside it), taking and giving
  values of the type: `fn add(a: Complex, b: Complex) -> Complex`. An
  operator function may fail; `(a / b)?` then passes the error on.
  `x += y` and the other compound assignments work on variables and
  fields. Both operands have one type (`v * 2.0` is refused, with help
  naming a function to write); builtin numbers keep their operators,
  `==` stays fieldwise and records stay unordered.
- The constraints `Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` give a type
  parameter the operator: `fn sum[T: Add](xs: [T], zero: T) -> T` adds
  ints, floats and complex numbers alike. Each copy calls the type's
  function directly or, for numbers, uses the machine operation: a
  complex kernel written with operators compiles to the same arithmetic
  as one written on the fields, both inlined.
- The help of "unknown constraint" lists the operator constraints.

### Changed

- std.http answers a request whose handler panics (or, in a release
  build, overflows the stack) with `500 Internal Server Error` and
  `connection: close` before the process ends, instead of closing the
  connection unanswered (ADR 0121, slice P1). The panic is reported as
  before; `serve(routes: …)` and `serve_workers` start the worker again
  at once, and a one-process `serve(l, handler)` still ends. Recovering
  in the process is planned in the ADR.
- `s.upper()` and `s.lower()` follow Unicode 15.1's full case conversion,
  with no locale (ADR 0122): `"straße émile".upper()` is
  `STRASSE ÉMILE`, and a capital sigma ending a word lowers to `ς`.
  Byte counts can change. The new `s.ascii_upper()` and
  `s.ascii_lower()` (experimental) change ASCII letters only, for
  protocol text; std.http uses them, so its header, media type and
  `Bearer` handling is unchanged. ASCII text maps in one vectorized loop.
- A stack overflow in a release or `--fast` build ends with
  `panic: stack overflow` on stderr and exit status 101, after the lines
  already printed, instead of a bare SIGSEGV (next-batches 6.8,
  runtime/src/stack.c). Any other memory fault prints a line and keeps
  the signal's default action. `fastc test` names the overflow in debug
  builds too, where AddressSanitizer reports it.

### Added: tooling batch B3, B5 and B6 (docs/next-batches.md)

- `fastc fmt` wraps a line whose code passes 100 characters: a sum
  type's cases one a line, a method chain one call a line, or the
  outermost argument, parameter, field, tuple or list group one element
  a line, repeating until nothing changes. Conditions, strings and maps
  stay on one line. The self-hosted formatter does the same (B3.4).
- `fastc symbols DIR --json` and `fastc symbols fastc.toml --json`
  (experimental) list every module of a project with its own
  declarations (B6.9).
- Qualified patterns (experimental, ADR 0116): `geo.Circle(r)` matches
  another module's variant, and one error set can join `net.Denied` and
  `fs.Denied(path:)` (B6.6).
- A `json(check:)` function may return `json.Refusal?` to name the field
  it refuses; the `JsonError` then names that field (B6.11, std.json).
- The agent guide's Start here opens with a six-step small-app path (B5.1).
- The VS Code extension's README says how to turn off italics a theme
  adds; the grammar sets no font style (B3.6).
- Tests: the language server checks module files of a project without
  asking them for `main` (B3.1).

### Performance: loop nests, masked indices, element counters (ADR 0124)

- A two-level loop nest whose inner indices are affine in both loop
  variables is checked once before the outer loop (`FASTC_LOOP_NEST`);
  bindings like `row = k * n` at the top of its body lose their overflow
  checks too, which lets GCC unroll-and-jam.
- `xs[x & m]` and `xs[c]` with `c` only ever assigned `e & m` lose their
  bounds checks behind a test of `m` (`FASTC_BOUNDS_MASK`); `xs[i] += 1`
  histograms add without overflow checks after one pass over the elements
  shows they have room (`FASTC_ELEMENT_COUNTERS`).
- Loop copies with `restrict` pointers become helper functions with
  `restrict` parameters (`FASTC_LOOP_OUTLINE`), rows of one array proven
  apart get a pointer each (`FASTC_FORM_POINTERS`), integer overflow
  handlers recover their operands off the hot path
  (`FASTC_CHECK_RECOVER`), and if-chains of literal assignments get the
  default branch GCC needs for a lookup table (`FASTC_IF_CHAIN_ELSE`).
- `bench/loops/` (callgrind instruction counts): k-mer counting 2.1×
  fewer instructions under GCC (now fewer than C), 1.4× under Clang (level
  with C); prefix sums 1.29×/1.14×; Givens rotations 1.11× (GCC); the
  eigensolver loops within 1.5% of C. Debug builds report a wrong elision
  as a compiler bug; the debug message for elided arithmetic now reads
  `arithmetic proven not to overflow overflowed`.

### Fixed: interface constraints on types named in bodies

- A generic type whose parameter needs an interface, named with its type
  arguments inside a function (`held: [Holder[Circle]] = []`), now has
  its arguments checked against the interface, as in declarations.

## 0.2.11 — 2026-12-19

### Security

- A function value made from a lambda that reads a `mut` parameter
  (ADR 0073) read the parameter through the caller's variable instead of
  the copy taken when the value was made (ADR 0008 point 4), so a value
  stored, returned or kept in an array or map past the call that made it
  could read memory that no longer held the parameter. It now holds its
  copy, as for any other variable. Golden `fn_values_captures`.

### Changed: batch 5 of Preview, generics, interfaces and function values (ADR 0119, ADR 0070)

- 7 items are Preview: generic functions, generic types, explicit type
  arguments (`f[int](…)`, `x.f[int](…)`), interfaces, sets of errors as
  type parameters, function values and failing function values. Preview
  means a change needs an ADR revision and migration notes (ADR 0065).
  Parts acting through an experimental item follow its level: `Data`,
  `Encode` and `Decode` (std.json), `Log` (std.log), std.http's routes,
  std.sqlite's `rows[T]`, and typed lambda parameters (ADR 0116).
- ADR 0119 audits the 62 experimental entries against ADR 0070's bar and
  records, for each of the other 55, what it still lacks.
- ADR 0058's compile-time check is met: `bench/generics` builds 200
  types, each used with a generic type and three generic functions (800
  copies), against the same program written out by hand; within a bound
  of 1.5× fixed before measuring, the generic program checks in 0.68× the
  time and builds in 1.01× under GCC and Clang
  (`docs/performance/2026-12-19-generic-instantiations.md`).
- A type parameter standing for a set of errors takes only records, sums
  and sets as a type argument written out, as a `fails` clause does:
  `Step[int, int]` and `run_all[int, float](…)` are now refused with "an
  error must be a record or sum type, not int". This includes the
  experimental `std.http` route tables: `[Route[Db, str]]`, written for
  handlers that can't fail, is refused too. Migration: give the error
  types the functions fail with, or let the arguments decide them; for a
  table whose handlers can't fail, name any error record
  (`type Gone(id: int)`, `[Route[Db, Gone]]`).
- The language spec gains a section "Generics, interfaces and function
  values", and its evaluation order covers calls through function values:
  the arguments left to right, then the function.
- `fastc examples handlers`: a route table of stored function values.
- New goldens with no std module: `type_args.fc`, `err_type_args_core.fc`,
  `err_error_set_args.fc`, `fn_values_captures.fc`, `fn_values_order.fc`;
  a formatter test for generic types, type arguments and sets of errors.
- Constructors taking no type arguments (`Page[int](…)` refused since ADR
  0083 DB2) is recorded as a deviation in ADR 0058; no behaviour changes.

### Fixed: a handler lambda reading `mut` parameters

- A lambda given straight to `serve` or `serve_count` that reads a `mut`
  parameter and does more than call a function stopped the compiler
  ("a task's call takes no mut argument"). Its task now gets a copy of
  each value it reads, as a stored function value does.

### Fixed: generic functions in `fastc symbols`

- `fastc symbols FILE --json` lists a generic function as declared, with
  its line, parameter and return types naming its type parameters
  (`[T]`, `T?`) and a new `type_parameters` field with their interfaces.
  It listed an empty entry on line 0, then the compiled copies under
  internal names (`first__t1`, `fcgeneric_unused5`). A generic type is
  listed once, not once per copy, and `--related-types` follows a copy
  to its generic type.

### Fixed: an empty error set given to a generic type

- A generic type whose field is a function failing with `E`, given a
  function that can't fail (`Job(run: plain)` for
  `type Job[E](run: fn(int) -> int fails E)`), was refused as
  "expected fn(int) -> int fails , found fn(int) -> int". It now says
  what generic functions say: "`E` stands for the errors of what's
  given to `Job`, and none of it can fail", with help to give a function
  that can fail or say the errors (`x: Job[Bad] = …`, accepted). A value
  built so, matched later, no longer reports its function fields as
  unknown functions. Golden `err_ctor_empty_errors`; the self-hosted
  checker gives the same diagnostics.

### Added: exact-width constants (ADR 0116, amended 2026-12-19)

- A constant declared with an exact-width integer type is computed in
  that type: `const K: u64 = 13787848793156543929`, past `int`'s range,
  for hash multipliers. Its integer literals, and a literal beside an
  exact-width constant (`A + 1`), take the type; arithmetic is checked
  within the width, as at run time. An undeclared constant too large for
  an `int` says to declare its type. `fastc symbols` shows a `u64`
  constant's value as written. Goldens `constants_exact` and
  `err_const_exact`.

### Testing

- Every golden program is also built in release mode with its C and the
  runtime compiled by GCC with AddressSanitizer, and must meet the same
  expectations (`golden_release_asan` in `crates/cli/tests/golden.rs`,
  ignored by default; the security workflow's new `release-asan` job runs
  it on every pull request and on `main`). Only `union_padding` was built
  that way before. The guide's Workflow now says to run
  `fastc test --release` before shipping.

### Editor and install

- The release workflow builds the VS Code extension, `fastc-language.vsix`,
  with vsce 3.9.2 and its npm dependencies from
  `editors/vscode/packaging/package-lock.json` (integrity hashes, no install
  scripts, a fixed Node), and attaches it with its `.sha256` and a build
  attestation to the release.
- The extension's `auto` compiler search tries `~/.local/bin/fastc`, where
  the installer puts it, when no `fastc` is on PATH.
- With VS Code's `code` on PATH, `scripts/install.sh` prints the commands
  that download the extension, check it against its digest and install it;
  it installs nothing itself.
- `editors/vscode/test/version.test.js` fails when Cargo.toml's version has
  no extension release naming it (the newest `## X.Y.Z (with Fastc A.B.C)`
  section of the extension's changelog, X.Y.Z being package.json's version).

### Fixed

- A lambda taking a `std.memory` block (`(b: Block[byte]) => 1`) was
  refused with a message about a generated parameter `arg` "at line 0",
  and a function taking a block used as a value (`g = size`) the same at
  1:1. Each is now one error where it is written: a lambda can't take or
  give a block, and a function that takes or gives one can't be a
  function value, because a block's one owner is followed through
  bindings and calls only (ADR 0067 O6, amended). A lambda giving a
  block (`(n: int) => memory.alloc(byte, n)`), which was accepted
  though its written function type is refused, is refused too. Calling
  a local whose value was refused no longer adds "`f` is not a known
  function". Golden `err_block_fn_value`.

### Changed: faster numeric loops (ADR 0118)

- Reads and writes in a range loop at an index affine in the loop
  variable (`xs[i - 1]`, `xs[n - 1 - i]`, `xs[2 * i + 1]`, `z[k * n + i]`
  with `n` and `i` ints the loop doesn't assign, and `i = y * w + x`
  then `g[i + w]`) lose their bounds check where the
  loop's single test before it proves the index in bounds at the loop's
  first and last iterations, as `xs[i]` already did; when the test
  fails the loop runs with every check and panics as before. A
  five-point stencil over a flat grid runs 1.4× faster with GCC and
  2.3× with Clang, as fast as C and Rust (`bench/loops/`).
- The `+`, `-` and `*` written in such an index lose their overflow
  check when the same test proves, at both ends of the loop, that none
  overflows; otherwise the loop runs with every check and panics at the
  same operation. A dense symmetric eigensolver (`bench/loops/tql2`,
  rotating the columns of a row-major `[float]`) retires 2.2× fewer
  instructions and is now level with Rust.
- A loop whose body is only `s += xs[i]` over ints checks overflow once
  per block of up to 1024 additions instead of at each one, keeping a
  block only when no addition in it can have overflowed and running it
  again with every check otherwise, so an overflow panics at the same
  addition, with the same message and line. Summing ints runs 1.6×
  faster with GCC and 1.9× with Clang; it is still 1.6–1.9× Rust, which
  doesn't check overflow.
- A range loop that writes arrays while reading others now tests once,
  before it starts, that no written array's elements overlap another
  array it names, and then accesses their elements through C `restrict`
  pointers (and, for GCC, `#pragma GCC ivdep` when its iterations are
  independent, including loops over several rows of one matrix, after
  a test that the rows don't overlap). Row-rotation and eigensolver
  kernels now run level with or ahead of hand-written C with
  `restrict` and of Rust (`bench/loops/`). GCC no longer gives up vectorizing loops that touch many
  arrays: a loop writing three arrays and reading four runs 1.75×
  faster with GCC. `FASTC_NOALIAS=0` (research control) turns it off.
- `--debug` builds check every index a loop reads or writes without a
  bounds check (the existing ones too), every index operation computed
  without its overflow check, every block kept unchecked and every
  overlap test of a loop with `restrict` pointers,
  and report a failure as a compiler bug. `FASTC_BOUNDS_AFFINE=0` and
  `FASTC_OVERFLOW_BLOCKS=0` (research controls) turn the two off.
- A loop inside a loop reaching arrays through `restrict` pointers uses
  those pointers instead of declaring its own to the same elements, and
  `#pragma GCC ivdep` is left off a loop that writes a record field, a
  nested array or a `mut` record, or resizes an array, as a review of
  this change asked; GCC 13 and Clang compiled both correctly before.
  The research controls' sabotage value `all` is refused under
  `FASTC_OPT_PROFILE=canonical`, as `1` is.

## 0.2.10 — 2026-12-19

### Security

- An error reaching the end of `main`, or of a test through `?`, was
  reported with its fields written out whatever its type, so a type
  declared `without(Show)` or `without(Log)`, holding a `Secret`, with
  `visible:` rules, or opaque outside its module could have its fields
  printed on stderr. It is now reported as `assert … fails` reports it
  (ADR 0093 T2): written out when its type is `Show` and `Log`, named
  by its type otherwise, "a value of type T, which can't be shown",
  each member of a set of errors on its own (ADR 0063).

- The route clash check follows a table for a bounded amount of work:
  a table of more than 4096 routes, or one whose routes are copied too
  many times by mounts and locals, is refused with one error at its
  first route (ADR 0057, amended), as is a program whose tables
  together need too much work, so checking it ends promptly. Each
  clashing route is reported once, against the first it clashes with,
  and past 32 in a table the rest are counted in one error.

### Changed: points the checker proved unreachable stop the program

- The end of a function whose every path returns, and the default of a
  switch converting one error set's tags to another's, were marked
  unreachable for the C compiler. They now go through `FC_UNREACHABLE`
  (`runtime/include/fastc/core.h`): a debug build panics with the
  function's name, a release build traps, so a mistake in the proof
  stops the program instead of leaving its behaviour undefined.
- A program's own name or text spelled `FC_LOC` was rewritten in the
  generated C, where that word marks a source location: a field or
  local of that name failed to compile and `print("FC_LOC is {n}")`
  printed other text. Only the backend's own marker is replaced now.
- The int -9223372036854775808 was written in the generated C as a
  literal C has no signed type for, which Clang read as unsigned:
  comparisons with it gave wrong answers, and `FASTC_STRICT=1` refused
  the C. It is written `INT64_MIN` now.

### Added: module constants, import aliases and typed lambda parameters (ADR 0116, experimental)

- `const NAME = value` and `const NAME: T = value` at the top level of a
  module or file, and `export const`: an `int`, `float`, `bool` or `str`
  computed when compiling from literals, other constants and operators,
  with the running program's arithmetic, and used as the value in place.
  Reached as `m.NAME` or through `import m.{NAME}`. Overflow, division by
  zero, cycles and values that need running are refused at the
  constant. A chain of constants is computed in either order written,
  with no deeper stack; a text constant's uses share one copy of it,
  in the checker and the C; a constant can't be named like a case of a type
  visible in its module. `fastc symbols --json` lists `constants`.
- `import a.b as c` and `import a.b.{x as y}` (each member of a group
  too). A file imports a module whole, or an export, under one name.
- `(i: int) => i + 1`: every parameter of a lambda may carry a type (all
  or none), which makes it a function value without an expected type.
- A pattern names the variants of a sum type whose module is imported
  whole (`Circle(r)` against `shapes.Shape`), with the exhaustiveness
  check unchanged.
- ADR 0005 no longer claims tuple patterns in lambda parameters; they
  were never implemented.

### Added: a second target, AArch64, in CI

- `.github/workflows/aarch64.yml` builds and tests on GitHub's ARM
  runners: the runtime with GCC and Clang under ASan and UBSan (NEON
  string paths included), the scheduler components, Clippy, the
  compiler crates and the generated-program suites (goldens, record
  layouts and byte order, ownership, blocks, regions, std.fs, std.net,
  databases).
- Debug builds by GCC for AArch64 start with ASan's stack
  use-after-return check off: there it made a debug program 260 times
  slower. `ASAN_OPTIONS=detect_stack_use_after_return=1` turns it on.

### Changed: batch 4 of Preview, the module contract (ADR 0113, ADR 0070)

- ADR 0113 is the module contract audit the language spec asked for,
  and the spec has a "Modules" section. No compiler behaviour changed;
  what was unwritten is now decided as the compiler behaves: only the
  entry's `main` runs and another module's `main` is an ordinary
  function; importing runs nothing; `extern` declarations stay in their
  module; `m.f` isn't a value (`x => m.f(x)`); a name both defined and
  imported, or bound by two imports, is refused, and a local or
  parameter named like a module hides it in its scope; defaults are
  evaluated in their own module after the arguments written; a graph
  holds at most 256 modules, 4096 imports, a depth of 64 and 8 MiB of
  source, each limit an error, not a crash; links leading outside the
  project are refused.
- 6 items are Preview: local modules, grouped imports
  (`import std.{http, json}`), `sealed` and `opaque` types, `sealed
  literal` types, methods from a type's module and positional
  patterns in `for` and `=`. Named arguments
  through a module and the export rule of shared function names, parts
  of Preview items that waited for local modules, are covered too.
  Parts that act through an experimental item follow its level:
  importing an experimental std module, JSON for sealed and opaque
  types (std.json), `Sql` and `trusted` (std.sql), and function values.
  No migration is needed.
- `check-modules`, `run-modules`, `explain-modules` and `build-modules`
  stay experimental with no promotion planned: `check`, `run`, `build`
  and `test` cover module programs (ADR 0113 section 14).
- New goldens without std modules for each promoted item, ADR 0058's
  two-provider error, a formatter test for imports and exports, and
  `crates/cli/tests/module_contract.rs` (the loader's limits at their
  boundaries, links, determinism, the module commands' arguments and
  output).

### Added: positional patterns in `for` and `=` (Preview, ADR 0055 revision of 2026-12-18)

- A record pattern unpacks wherever a tuple pattern does:
  `for Point(x, y) in points`, `for (i, Point(x:)) in points.enumerate()`,
  `Point(x, y) = p`, `(Point(x, _), n) = …`, `mut Point(x, y) = p`, and
  test cases. By position or by name, under ADR 0055 section 1's rule;
  in `=` an existing `mut` name is assigned (ADR 0102), so
  `Point(a, b) = Point(b, a)` swaps. Each field is shared, not copied.
- Refused: a variant of a sum (`` `Circle` is one variant of Shape, so
  this pattern might not match ``), a literal or range inside, and a
  place inside a record pattern on the left of `=`. The help of "this
  pattern might not match" now names records.
- `positional_patterns` is promoted to Preview with batch 4 (ADR 0070,
  amended 2026-12-18): its exit checks are met.

### Changed: batch 3 of Preview (ADR 0070, amended 2026-12-18)

- 16 items are Preview:
  - byte literals, raw strings (now decided by ADR 0114, behaviour
    unchanged: no escapes or holes, the first `"""` closes it, every
    byte kept, a CRLF line end's `\r` included), `catch e { … }` block
    handlers, jumps in `match` arms, values from `match` block arms,
    tuple assignment to existing names and places, `mut` parameters,
    `assert … fails` and test cases;
  - `xs.truncate(n)`, `xs.contains(x)` and `x in xs`, `xs.first()`,
    `xs.last()` and `xs.flatten()`, `xs.sort()`, `a.min(b)` and
    `a.max(b)`, and `eprint`;
  - `std.fs`, on Linux.

  Preview means a change needs an ADR revision and migration notes (ADR
  0065). Each names its positive, negative and boundary fixtures in
  `docs/feature-matrix.md`, and its ADR records its exit checks. The
  generics family, interfaces and every other std module stay
  experimental, with their blockers in `docs/stability.md`.
- The language spec states the evaluation order of a method's receiver
  (before its arguments) and of `x in c` (`c` before `x`, as
  `c.contains(x)` has always evaluated it), raw strings, `assert …
  fails`, test cases and an array's ends.
- `docs/formats.md` documents `fastc.resources.v1` (`fastc explain
  resources --json`), now listed under `formats` in the capabilities
  file.
- `docs/stability.md`: a second target blocks std modules only for
  Stable, as ADR 0065 says; `export-classifier` and `lsp` have no
  promotion planned (ADR 0070 section 4).
- `fastc examples tuples` is new: tuple assignment in a gcd, a Fibonacci
  loop and a swap.

### Fixed

- `fastc docs std.NAME --json` gave every module `"stability":
  "experimental"`, std.net's Preview level included. It now gives the
  module's level from the capabilities file, as `docs/formats.md`
  says (`"supported"` for std.net and std.fs).

### Faster calls through function values with many functions (ADR 0008)

- A function type with five or more functions keeps, in each value, a
  pointer to that function's entry beside its tag, and a call through the
  value calls it, instead of a `switch` on the tag. A router through a
  `[fn(int) -> int]` of 20 handlers ran at 1.18× a plain `match` under
  Clang and now runs at 1.05× (0.96× under GCC). Types with fewer
  functions keep the `switch`. Programs without function values compile
  to the same C.
- `bench/function_values/run.py` is ADR 0008's exit check, under GCC and
  Clang; it is met (`docs/performance/2026-12-18-function-values.md`).
  `function_values` stays experimental until its promotion batch.
- Hardening: a call through a function value reaching a tag no function
  has traps in release builds and panics with its location in debug
  builds (a compiler bug); debug builds also check that a value's stored
  entry is its function's, and a function type's zero value holds an
  entry that panics instead of NULL. The exit check is still met
  (`docs/performance/2026-12-18-function-values.md`).

### Bounded HTTP request tasks (experimental, ADR 0107 C2)

- A worker can serve other clients while a handler sleeps. Handlers that
  cannot suspend still run directly. Disconnecting cancels waiting work.
- Both `serve` overloads, `serve_count`, `serve_workers` and `serve_workers_on`
  accept `max_in_flight` (1–1024, default 1024), `handler_timeout_ms`
  (30000), `max_frame_bytes_per_request` (1048576) and
  `max_worker_frame_bytes` (67108864). Byte limits cover live generated
  frames. An unbounded recursive suspension chain or insufficient capacity
  returns 503 with `Retry-After: 1` before the handler starts.
- A parked handler that reaches its deadline unwinds. The server attempts
  a 504 response and closes that connection. A running step cannot be
  preempted. `serve_count` reserves a response for each parked handler.
- The cloud benchmark in `bench/http/results-cloud-4cpu-c2.md` predates
  these limits. See ADR 0107 for the conditions and open qualification work.

### Changed (ADR 0061 hardening, experimental std.auth, std.crypto and std.action)

- `sign` derives its own key: its MAC is keyed with HMAC-SHA256 of
  `"fastc.auth.sign"` under the caller's key, not with the key itself,
  and std.action's session binding derives another with its own label.
  Values signed and form tokens made by earlier versions no longer
  verify: signed-in users sign in again and open forms are reloaded.
- std.auth `token(bytes:)` refuses fewer than 16 bytes with a panic,
  as `sign` refuses a short key, and std.crypto `random_bytes(n)` gives
  its own panic for a negative `n`.
- Argon2id refuses inputs over RFC 9106's limits (more than 2^32 - 1
  bytes of password, salt, secret, data or output, KiB or passes): in
  `std/crypto.c`'s parameter check, and in `argon2id` as a
  `CryptoError` saying so rather than that the memory couldn't be had.
- `verify_password` refuses a PHC string whose salt is over 64 bytes
  (as false), as it refuses one under 8.
- `scripts/test-crypto-diff.py` also checks Argon2id against 20 outputs
  recorded from the reference libargon2: odd lane counts, memory that
  isn't a multiple of 4 KiB per lane, outputs of 4 to 5000 bytes, with
  and without a secret and associated data. `crates/cli/tests/crypto_limits.rs`
  drives the C parameter check with lengths of 2^32 bytes and more.

### Fixed

- A default of a generic function's parameter may name the function's
  type parameters (`fill: [T] = []`); it was refused with "unknown type
  `T`". A call that leaves the argument out runs the default for the
  call's type arguments, as a generic type's field defaults already do.
- An argument that disagrees with a generic function's type parameter
  is reported once. `twice(5)`, with `twice[T](p: (T, T))`, gave three
  errors, the second and third repeating the first; the help about
  arguments that share a type parameter now appears only when the
  conflict is with another argument.
- A call of a name several functions share counts its first argument
  as an argument in messages: `area(c, 2.0)` says "`area` takes 1
  argument, but 2 were given", not "0 arguments after the receiver";
  `size(3, n: 4)` says "`n` is given twice", not "the value before the
  dot"; and an unknown label lists every parameter. When the functions
  call their first parameter by the name given, the call says it needs
  that argument by position.
- A lambda given to a generic function or constructor is checked after
  the other arguments, so `mapped(x => x * 2, [1, 2])` and
  `later(n => three(n)?, 4)` take the lambda's parameter types from
  the arguments written after it; both were refused with "can't tell
  this lambda's type".
- A lambda with the wrong number of parameters given for an open
  error set (`f: fn(int) -> T fails E`) says "argument 2 of `apply`
  takes a function of 1 parameter, but this one has 2", as for any
  other function parameter, not "can't tell this lambda's type".

### Research

- Self-hosting SH4c, sixth step, the first of ADR 0112's R1: calls of
  generic functions. The checker port now binds type parameters from
  the receiver, the arguments, a lambda's result and the expected
  type, runs the copy for them, and makes every refusal Rust makes;
  only calls of functions taking an open error set, and of overloaded
  functions, are still skipped.
- Self-hosting SH4c, seventh step: calls of functions sharing a name.
  The checker port now chooses among them by the first argument's
  type, by the first parameter's name, or by a method call's receiver,
  and refuses as Rust does; only calls of functions taking an open
  error set are still skipped.
- Self-hosting SH4d, second step: inferred error sets. The checker
  port now checks bodies in rounds as Rust does, widening each bare
  `fails` from its body until nothing grows, so functions with
  inferred error sets, recursive ones included, are checked at parity.
- Self-hosting SH4d, third step: open error sets. The checker port now
  binds a `fails E` type parameter to the errors of the function values
  and lambdas given for it, widens values failing with fewer, and makes
  every refusal Rust makes; with it SH4d is at parity and no function
  is skipped for failure.

### Documentation

- ADR 0112 (proposed): replacing the Rust compiler with Fastc. An
  inventory of every Rust component and its port, milestones from the
  checker to deleting `crates/`, each with its parity gate, the std
  gaps still open, a performance budget, the security review paths and
  when the Fastc compiler becomes authoritative.

### Added (ADR 0115)

- `std.math` (experimental): C's libm float functions under their C
  names (`sqrt`, `cbrt`, `exp`, `exp2`, `ln`, `log2`, `log10`, `pow`,
  `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`,
  `tanh`, `hypot`, `fma`, `copysign`, and `abs`, `floor`, `ceil`,
  `round`, `trunc` matching `float`'s methods), constants as functions
  (`pi()`, `tau()`, `e()`, `inf()`, `nan()`), and `is_nan`, `is_inf`,
  `is_finite`. Outside a domain a result is NaN or an infinity, as IEEE
  754 and C say, never a panic; accuracy is the C library's, and release
  and debug builds give the same results (the C compiler doesn't fold
  the calls). `math.log` is refused, naming `ln`; `sin` and the others
  used without an import name std.math.
- Wrapping integer arithmetic (experimental): `a.wrapping_add(b)`,
  `wrapping_sub`, `wrapping_mul` and `a.wrapping_neg()` on `int` and the
  sized integers give the result modulo 2^bits of the receiver's type,
  for hashes and random number generators; `+`, `-` and `*` still panic
  on overflow.

### Fixed

- When a call can fail in several ways, `assert … fails` reports the
  error it failed with by that error's own type: written out when that
  type is `Show` and `Log`, named otherwise.
- `Bad(_)` on an opaque type from another module is refused with help
  naming the pattern that works, `Bad`.

### Changed

- `scripts/install.sh` with `FASTC_VERIFY=attestation` and a GitHub CLI
  that can't run `gh attestation` (public from 2.49.0) says so and to
  upgrade an older gh, instead of blaming the archive.
- The gate's check that every environment variable the compiler reads
  is documented never ran (a quoting mistake made it pass). It runs
  now; `fastc help` documents `FASTC_WASM_CC`, `FASTC_WASM_LD` and
  `NO_COLOR` or `TERM=dumb`, and the optimization inventory the
  research controls `FASTC_LTO`, `FASTC_PARTITION_GROUP` and
  `FASTC_RESEARCH_FRAME_BOUNDS`.

## 0.2.9 — 2026-12-16

### Added (ADR 0110 A1)

- `xs.sort()` and `xs.sort(a..b)` (experimental) sort a `mut` array, or
  the elements at a up to b - 1, in place by `<`: no copy, not stable,
  the range checked once (outside the array it panics), and a NaN
  panics as it does in other float orderings. Each element type gets a
  typed introsort from the runtime, O(n log n) always. In the
  bench/kmer_sort program, per-bucket sorting takes 0.417 s against
  0.551 s for a hand-written Fastc quicksort, and a whole-array sort
  peaks at 41.7 MB against 229.7 MB with `sort_by` (best of 5; see the
  ADR). A function named `sort` that takes the array is still the one
  called. New recipe `bucket_counts`.

### Added (ADR 0111)

- Grouped module imports (experimental): `import std.{http, json,
  time}` and `import geo.{shapes, units}` import several modules under
  a namespace, `std` or a folder with no file of its name, as if each
  were on its own line; the loader writes them out, so checking,
  generated code and binaries are the same either way. After a module,
  braces still name its exports, with their old meaning and errors. One
  level only: nested groups and a root `import { … }` are rejected in
  the ADR, and aliases are not part of it. The Fastc loader port does
  the same, checked by `scripts/self-host-loader.sh`.

### Added (ADR 0099, amended)

- `--help` for `std.process.options()`: it fails with
  `OptionError(option: "--help")` whose message is the usage text made
  from the record (each option, its type, and whether it is a flag,
  repeatable, required or has a default), unless the record has its own
  `help` field. `usage[T](program)` gives the text. `fastc run` starts
  the program under its source's name, so the text says `app`, not the
  cache file's name. The `cli_options` recipe prints it on stdout.

### Security

- std.sqlite connections reach only their own database: each turns on
  defensive mode, stops trusting the schema, loads no extensions and
  refuses `ATTACH`, `DETACH` and `VACUUM INTO` while running, `trusted`
  text included; a name starting with `file:` opens as that relative
  file, not as a URI. The compile-time refusal of `VACUUM INTO` also
  covers `VACUUM schema INTO`. ADR 0083 amended.
- Releases: GitHub Actions are pinned by commit, the release compiler is
  built with a fixed Rust toolchain (1.97.0), and each archive gets a
  GitHub build attestation (`gh attestation verify
  fastc-linux-x86_64.tar.gz --repo areeb-h/fastc`). `scripts/install.sh`
  compares the archive's SHA-256 itself, refuses a malformed checksum
  file, checks the attestation with `FASTC_VERIFY=attestation`, and no
  longer runs another `fastc` found on `PATH` to print its version.
- A security workflow runs on every pull request and on main: workflow
  and dependency lint (`scripts/security-lint.py`), clippy, the runtime
  under ASan and UBSan, the ownership and boundary suites, and the HTTP
  parser fuzz.

### Fixed

- A `std.memory` block a loop is reading is freed when the task is
  cancelled while a call in the loop is suspended at `sleep` (ADR 0107
  C1); it leaked before. Golden `suspend_blocks`.
- `fastc explain sql` names a PostgreSQL database's engine in its text
  header (`database main: PostgreSQL (std.postgres)`) instead of the
  oldest SQLite version, which says nothing about PostgreSQL. JSON is
  unchanged.

## 0.2.8 — 2026-12-16

### Added (ADR 0108)

- `xs.first()` and `xs.last()` (experimental) give an array's first or
  last element as `T?`, none when it is empty, evaluating `xs` once;
  refused on `[T?]`, where none would mean two things. `xs.flatten()`
  joins `[[T]]` into `[T]`, one level. Route tables keep std.http's
  `flatten`, and a program's own function of these names is still the
  one called.

### Added (ADR 0084 PG3a)

- `transaction` blocks on std.postgres's `Db` (experimental), each form
  an isolation level, with ADR 0084 Revision 2's new words:
  `transaction` (READ COMMITTED), `transaction snapshot` (REPEATABLE
  READ), `transaction serializable`, `transaction read` (REPEATABLE READ
  READ ONLY) and `transaction read serializable` (SERIALIZABLE READ ONLY
  DEFERRABLE). Blocks on a block's handle are savepoints; a nested block
  asking for another isolation on the same connection is refused when
  compiling. SQLite accepts the new words (`snapshot` runs as
  `transaction`, `read serializable` as `read`). `explain sql` shows the
  statement that begins each statement's block (`isolation` in JSON).
- Row locks on PostgreSQL (ADR 0084 PG3b): `SELECT … FOR UPDATE`, `FOR
  NO KEY UPDATE`, `FOR SHARE` and `FOR KEY SHARE`, with `NOWAIT` or
  `SKIP LOCKED`, are accepted only inside a write `transaction` block,
  written in the block; refused outside one, in a `read` block and on
  SQLite. `explain sql` lists each statement's locks (`locks` in JSON).
- Per-block limits (ADR 0084 PG3c): `transaction db as tx lock_timeout
  2s statement_timeout 30s { … }`, each a whole number and `ms`, `s`,
  `m` or `h`, from 1ms to a day. PostgreSQL runs `SET LOCAL`, and a
  nested block's limits are put back as the enclosing block had them
  when it is released, so none outlasts its block. SQLite takes
  `lock_timeout` as its busy timeout while the block is open and refuses
  `statement_timeout` when compiling. `explain sql` shows them
  (`lock_timeout_ms` and `statement_timeout_ms` in JSON).
- std.sql's `SqlError` gains `CommitUnknown(message:)`: the connection
  was lost during COMMIT, so whether the transaction was kept isn't
  known. It isn't `retryable`.

### Added (ADR 0051, amended)

- `[package] entry = "src/main.fc"` in `fastc.toml` names the file
  `fastc run`, `build` and `check` use when given none (`main.fc`
  without it). It must be a `.fc` file inside the project.

### Added (ADR 0107, slice C1)

- Functions that can reach std.time's `sleep` through direct calls are
  compiled to stackless frames that suspend there, with no new syntax:
  every other function, and every program that never sleeps, compiles to
  the C it did before (Hello World stays 22,568 bytes; no task runtime is
  included). With one root task nothing else runs while it waits, so a
  program prints and waits exactly as before. A `sync fn` that can reach
  `sleep` is now refused, naming the calls. `fastc explain resources`
  gives each resumable function's execution class, the calls that make
  it resumable and its frame's bytes (`"execution"` in `--json`), and
  marks the releases that run only when a task is cancelled.
  `FASTC_FORCE_RESUMABLE=1|yield` (research controls) lowers every
  function this way; the golden suite prints the same under it with GCC
  and Clang, and cancelling at every resume point cleans up exactly once
  (`crates/cli/tests/resumable.rs`).

### Security

- std.http answers bad input instead of ending the worker: a path
  parameter whose decoded value could climb out of the folder a handler
  puts it in (a `.` or `..` segment, a leading `/`, a `\` or a control
  character) is 404, while `%2F` still decodes to `/` below it; `file`
  and `files` answer a path holding NUL with 404; a response whose
  header can't be sent (a line break from the request, as in
  `redirect(next)`) is replaced by a plain 500 with a line on stderr,
  and the worker goes on serving. Every std.fs function refuses a path
  holding NUL with `Other(path, 22)` instead of panicking. ADRs 0046,
  0057 and 0074 amended.
- std.http bounds what one connection can hold: it stops reading and
  answering a connection while more than 256 KiB of its responses are
  unsent, answers at most 64 of its requests per loop turn, gives a
  request 30 seconds to arrive whole and a silent new connection 10, and
  serves at most the descriptor limit less 64 connections per worker.
  std.net's `watch` takes `read: bool = true`, so a connection the
  server isn't reading isn't reported again and again, and `accept`
  keeps a reserve descriptor so a full table doesn't leave the listener
  readable. Throughput and latency were unchanged within noise on Linux
  (epoll); the macOS (kqueue) path isn't measured yet. ADRs 0044 and
  0046 amended.
- Packages: a hex `rev` must name the commit it starts, not a tag or
  branch of that name; the lock's `sha256` must be a lowercase SHA-256,
  which alone names a cache entry; builds and `fastc verify`
  check each locked package's own dependencies against the lock, as they
  do the project's.
- A security policy (SECURITY.md) and guidelines
  (docs/security-guidelines.md), with the paths whose changes need a
  security review, and a security roadmap.

### Fixed

- RI1 (ADR 0067): a float ordering comparison, which panics on NaN, is
  taken as able to fail, so a pipeline run as one loop can't skip or
  reorder that panic; such a stage joins the loop only before `count()`
  or a float `sum()`, which visit every element in order.
- std.postgres: a block's first failure in `TransactionAborted(first:)`
  reads as the same failure does through `failure()`, quoted parts
  blanked.
- The block check (ADR 0066 O6) follows a `while` condition before every
  iteration and at loop exit, a match guard's effects into later arms,
  and a block lent to a `for` loop for its whole body. Generated C is
  unchanged.
- `fastc check` with a broken manifest exits 1, as `run` and `build` do.
- The golden suite checks the research controls' refusals only in builds
  that have them, so it passes in the shipped configuration.

### Fixed (ADR 0052, amended)

- `fastc test main.fc` tests the project modules `main.fc` imports,
  directly or not, as ADR 0052 said, instead of skipping their tests.
  std and packages' modules aren't tested.

### Added (ADR 0074, amended)

- `std.process.env(name)` (experimental) reads an environment variable as
  `str?`, `none` when it isn't set, and fails with `EnvError`
  (`InvalidName` for an empty name or one holding `=` or a NUL byte,
  `ValueNotUtf8`) without quoting the value; `env_secret(name)` gives it
  as a `Secret[str]`. `todo_server` and the JSON and map benchmarks use
  it instead of declaring C's `getenv` (ADR 0042's count: 41).

### Added (ADR 0097)

- Self-hosting SH4c, first step: calls of the program's own functions
  (declared once, without type parameters, `fails` or function types),
  with arguments by name, parameter defaults, reordered names bound
  first and `mut` arguments, and every refusal, as the Rust checker
  gives them. The parity dumps print HIR `Inline`.
- Self-hosting SH4c, second step: method calls, for every method but
  those taking a lambda, `copy`, `to_str`, `through` and std.bytes'
  reads and writes: changing places, map reads, arrays, numbers, text,
  `to` and `wrap`, UFCS calls of the program's functions, "has no
  method" with every help, and `for (i, x) in xs.enumerate()`. Two
  gaps of the port found on the way are fixed: a parenthesized float
  literal and comparing with `none`.
- Self-hosting SH4c, third step: lambdas, for the array methods taking
  a function (`map`, `filter`, `reduce`, `any`, `all`, `find`,
  `sort_by`), with a lambda, `it` or a function's name; captured
  variables a lambda can't change; a function's name as a value; and
  every refusal.
- Self-hosting SH4d, first step: functions declaring their errors
  (`fails E | F`) and their calls, with `fail`, errors returned, `?` on
  calls and optionals, every form of `catch`, matching a caught error
  union, and every refusal; an inferred `fails` is still skipped. The
  port now refuses a lambda's `return`, as Rust does.
- Self-hosting SH4c, fourth step: function types. The checker port
  now checks specialized function parameters and their calls, function
  values in locals, fields, arrays, maps and results, calls through
  them, failing function types and lambdas, and every refusal.
- Self-hosting SH4c, fifth step: generic types and generic function
  bodies. The checker port now checks the bodies of generic functions
  and builds generic records and sum types, their type arguments taken
  from the expected type, a spread and the fields, with generic field
  defaults, and every refusal. The port's `unify` now treats an
  already reported value as Rust's does, so it no longer adds a second
  "can't tell what `T` is".

### Research

- ADR 0096 NB0 slices 5 to 8 (`crates/nir`, not used by the shipped
  compiler): strings, records, functions that fail with one record error
  type, and `map`, `filter`, `reduce`, `any`, `all` and printing several
  values, each lowered back to C and compared against the C backend.

## 0.2.7 — 2026-12-15

### Added (ADR 0106)

- `std.time` (experimental): `now()` reads the wall clock as a `Time`
  (nanoseconds since 1970, plain data), `monotonic()` the monotonic clock
  as an `Instant` (sealed and opaque: not read, made, sent as JSON or
  logged outside std.time), and `elapsed`, `since`, `plus` and
  `remaining` measure and set deadlines with a `Duration`. Durations are
  made with `nanoseconds` … `hours` and read with `as_millis`,
  `as_seconds` and `text` (`1h2m3.5s`). `t.rfc3339()` writes RFC 3339 in
  UTC and `parse` reads it strictly, with `Z` or an offset, failing with
  `TimeError`; `utc`, `from_utc` and `weekday` give UTC calendar fields;
  `sleep(d)` waits. Time zones other than UTC aren't included yet. Recipe
  `timing`; VS Code snippet `elapsed`.

### Added (ADR 0097)

- Self-hosting SH4b, fourth step: `compiler/check/bodies.fc` checks
  `match` and every pattern form (names, integers, ranges, bytes, bools,
  strings, `none`, variants and records by name, shorthand and position,
  nested, `|`, tuples), guards, arm types, valued and statement
  matches, and reports unreachable arms and the values a `match`
  misses, each refusal and help as the Rust checker gives it. The SH4
  skip rule walks a `match` instead of skipping it, on both sides.
- Self-hosting SH4b, fifth step: unpacking (`(a, b) = value`, `mut (a,
  b) = …`, `for (k, v) in …` over arrays and maps) and ADR 0102's
  tuple assignment to existing variables and places, with every
  refusal, as the Rust checker gives them.
- Self-hosting SH4b, sixth step: map literals, slices of strings and
  arrays, and the refusal of a range used as a value. That ports
  SH4b's constructs; a `panic` message with holes (and so an `assert`
  report) still skips, as its holes take the `Log` checks of SH4f's
  logs.

### Documentation

- ADR 0105 (proposed): position-independent generated C. One comment
  line moves every later line number in the C and forces a full GCC
  rebuild (8.3 s against 150 ms for `compiler/parse_dump.fc`); the ADR
  moves positions out of function bodies, then names modules by
  project-relative paths, then reuses compiled code below the whole
  program keyed by the exact C. It places the rest of the outside
  meta-optimizer proposals in ADR 0095's plan.

### Changed

- Stores into an array in a range loop, `ys[i] = v` and `ys[i] += v`, lose
  their bounds check in the loop's copy without checks, as reads already
  did (NB-D of ADR 0096, section 9). The loop's single test before it now
  covers the arrays it writes as well as those it reads; when the test
  fails, the copy with every check runs, so a store past the end panics
  as before. A loop computing `ys[i] = ys[i] + a * xs[i]` over floats runs
  1.9× faster because GCC can now vectorize it.
- Large release builds use every core (ADR 0104, NB-B of ADR 0096): when a
  program's own functions come to at least 1 MiB of C and the compiler is
  GCC, `fastc build` and `fastc run` optimize at link time with
  `-flto=auto`, which GCC spreads over the cores. The self-hosted parser
  builds in 3.5 s instead of 8.2 s on four cores and runs as fast as
  before; smaller programs, `--fast` and `--debug` are built as before.
  If the link-time build fails, the plain build runs and its result is
  reported. Splitting the C into parallel units was measured first and
  not kept: its programs ran 5–8% slower.

- `fastc agent topic start`'s task table gains rows for querying
  PostgreSQL (std.postgres, with what it refuses) and for `run --fast`.

### Changed (examples)

- The `library_api` recipe reads its options with `process.options()`
  instead of a hand-written loop. `todo_server` takes `--port`, else
  `PORT`, else 8080, and refuses a `PORT` that isn't a number (it used
  to serve on 8080 instead).

### Fixed

- `fastc check` of a library, a file that exports declarations and has
  no `main` (`fastc check shop/cart.fc`), checks it as the project's
  build checks its modules, in text, `--json` and `--json-v1`, instead
  of asking for `fn main()`. The project's entry (`main.fc` beside
  `fastc.toml`), a file exporting nothing and `fastc run` still ask for
  it; `check-buffer` never does.

- `cors(routes, origins)` called as a function reads its routes and
  origins as `routes.cors(origins)` does, instead of refusing the
  routes as origins; `cookie(res, name, …)` called as a function has
  its `__Host-` and `partitioned` attributes checked as
  `res.cookie(name, …)` does. Both read their arguments by the
  parameters' names and places.

- A table written inline under `.same_origin()`, `.cors(…)` or
  `.mount(…)` (`[get("/a", list)].same_origin()`) has the type the
  function returning it declares, as `same_origin([…])` does, so a
  handler that can't fail is taken instead of refused with "its
  route's errors aren't known". A method call of a function returning
  its first parameter's type gives its receiver the type the call is
  expected to have.

- A table written inline behind a guard named in `through`
  (`[get("/a", list)].through(signed_in)`, `through([…], signed_in)`)
  takes `[Route[T, E]]`, with `T` what the guard makes and `E` the
  errors of the table `through` is expected to make, so a handler that
  can't fail is taken instead of refused with "its route's errors
  aren't known". A handler failing otherwise is refused, its help naming
  the table that's written (`Route[Db, Missing | Gone]`).

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- A file in a project's subfolder checked alone (`fastc check
  shop/cart.fc`, `fastc check-buffer` as VS Code runs it from the file's
  folder, and the language server) resolves its imports from the
  project's root, the nearest folder at or above it with `fastc.toml`,
  as the project's build does, instead of from its own folder with false
  "no module" errors. The project's packages, databases and `[log]`
  settings come from that folder too. The "no module" help says where
  module paths start.

- `SqlError`'s old `Other(code: …)`, in a `match` or a call, says
  "`Other` was renamed: std.sql's SqlError has `Engine(code: str,
  message: str)`" with the new form as help, instead of "`Other` is not
  a variant" or "takes its arguments by position". Renamed std variants
  are one table in the checker. A call of an unknown name with labelled
  arguments says the name is unknown instead of calling it a built-in.

- An empty `[]` in an array literal takes its type from the first other
  element that says it, field by field: `[([], 0), ([1, 2], 2)]` is a
  `[([int], int)]`, and a test's cases `for (xs, n) in [([1], 1), ([], 0)]`
  check. Before, an empty `[]` failed with "can't tell the element type"
  unless an earlier element (or, in test cases, its own row) said it. An
  element that disagrees with the type is refused where it does, and a
  `[]` no element types is still refused, with help naming the fix. The
  self-hosted checker (`compiler/check/bodies.fc`) types them the same.

## 0.2.6 — 2026-12-15

### Added (ADR 0102)

- Tuple assignment (experimental): `(a, b) = (b, a + b)` assigns
  existing `mut` names, and `(xs[i], xs[j]) = (xs[j], xs[i])`,
  `(p.x, m[k]) = …` assign places; each part follows the rule of a
  single `=`, so new names are still declared, `_` discards and nested
  tuples unpack. The places' operands, then the right side, are
  evaluated before anything is assigned, left to right. `mut (a, b) =
  (0, 1)` declares mutable names. A name twice on the left, `mut` on an
  existing name or a place, `(a, b) += …` and targets that can't be
  assigned are refused with the fix. The self-hosted parser and the
  SH4 skip rule follow; `compiler/check/bodies.fc` uses it.
- `fastc explain resources` says "`a` takes a new value: its old one
  ends" for the release a reassignment makes, instead of "end of
  `a`'s scope", and no longer says there is nothing to release at the
  end of a scope when only an earlier value of the variable was moved.

### Changed (ADR 0100 U5: std.uuid measured and made faster)

- `bench/uuid/` compares std.uuid with Rust's `uuid`, Go's google/uuid and
  libuuid, 30 paired runs per operation; results in
  docs/performance/2026-12-15-uuid.md.
- v3 and v5 no longer build arrays (v5 751 to 211 ns per UUID).
- MD5 and SHA-1 run unrolled; SHA-1's schedule is computed in the rounds.
- Formatting a `Uuid` uses a digit-pair table (92 to 46–74 ns).
- `parse` reads without digit-dependent branches (238 to 187 ns). It is
  still 6× Rust's, because std's C can't borrow a `str` (ADR 0042).

### Added (ADR 0100 U4: `Uuid` in databases, experimental)

- SQLite: a `Uuid` in a `sql { … }` block is bound as its 16 bytes (a
  BLOB), and a `Uuid` field or scalar reads a 16-byte BLOB or TEXT
  holding canonical text, refusing anything else naming the column. The
  schema check refuses INTEGER and REAL columns, and a `Uuid` bound into
  a STRICT table's TEXT column; `explain sql` shows what is checked on
  every row.
- A `table` record's fields, the key included, may be `Uuid`s over a BLOB
  (or `UUID`) column; `insert` takes the key from the program,
  `db.insert[Order](id: v7(), …)?`. A TEXT column is refused there, since
  the record writes BLOBs.
- PostgreSQL: a `Uuid` is bound as its canonical text and reads only a
  `uuid` column.
- v7 keys sort in the order they were made in both engines.
- Recipe `uuid_keys`.

### Added (ADR 0100 U3: `Uuid` literals read when compiling, experimental)

- A string literal where a `Uuid` is expected,
  `fn admin() -> Uuid = "6ba7b810-9dad-11d1-80b4-00c04fd430c8"`, is read
  by the checker with `parse`'s rules and becomes the value: the C holds
  its two halves and nothing parses at run time. A literal that isn't
  canonical text is an error with `parse`'s message, naming the byte and
  character; a string with holes or a `str` value is refused there.

### Changed

- A `u64` constant past `int`'s range is written to C as `UINT64_C(…)`,
  never as a negative `INT64_C(…)` converted.

### Added (ADR 0100 U2: every std.uuid version, experimental)

- `v1()` and `v6()`: Gregorian time in 100 ns, a clock sequence and a node
  of 48 random bits with the multicast bit set, chosen once per process
  and again after `fork`, never a hardware address. Each one a process
  makes has a later time than the one before, by `v7`'s rule; `v6` sorts
  by time.
- `v3(namespace, name)` (MD5) and `v5(namespace, name)` (SHA-1), with
  `v3_bytes` and `v5_bytes` for a `[byte]` name, and the namespaces
  `dns()`, `url()`, `oid()` and `x500()`. MD5 and SHA-1 are in std.uuid's
  C only, tested against RFC 1321's and FIPS 180's vectors, and not
  offered as cryptography.
- `v8(b)?`: 16 bytes of the program's with the version and variant set.
- `u.time_ms()`: a v1, v6 or v7's Unix time in milliseconds, `none` for
  other versions; `time_v7(ms)?`, `time_v1(t)?` and `time_v6(t)?` make
  one for a given instant, for backfills and tests.

### Added (ADR 0099)

- `std.process.options()` and `options_from(argv)` (experimental) read
  command-line options into a record: `--port 9000` or `--port=9000`,
  `bool` fields as flags, array fields repeatable, other arguments into
  a field `args: [str]`, `--` ending the options, defaults and `check`s
  as in `decode_form`. Unknown, repeated or valueless options, short
  options and stray arguments fail with `OptionError(option, message)`.
  A record holding a `Secret` is refused at compile time. The
  `cli_options` recipe uses it.

### Added (ADR 0100 U1: std.uuid, experimental)

- `std.uuid`: `Uuid`, 16 bytes held by value (no allocation), `==` and
  map keys by its bits, `<` and `sort_by` by its bytes. `v7()` is
  monotonic within a process (RFC 9562 section 6.2, method 1: a counter
  seeded at random each millisecond, the timestamp moved ahead when it
  fills, and kept when the clock goes back); `v4()` is 122 random bits.
  Both draw from the operating system's random source in 256-byte
  batches, and a process made by `fork` starts its own state.
- `print`, interpolation, std.log and JSON write a `Uuid` as canonical
  text straight into their buffer; JSON reads only a string of canonical
  text, in either case. `parse` reads canonical text only, refusing
  braces, URNs and hyphenless text with a `Form` error naming
  `parse_urn` or `parse_hex`; also `from_bytes`, `nil`, `max`,
  `.version()`, `.variant()`, `.bytes()`, `.urn()`, `.hex()`.
- The runtime's type descriptors can name a C function that writes a
  value's text (`FcType.show`), and a record type the compiler knows can
  be ordered by its fields; `Uuid` is the only one of each.

### Added (ADR 0093 T3)

- Test cases (experimental): `test "adds" for (a, b, want) in [ … ] { … }`
  runs each element as a test of its own, named `adds [2]` and located at
  its row; a failing case shows `case: (2, 2, 4)`. `--filter` selects a
  test's cases or one case, `--json` adds `"case"`, and `fastc symbols`
  gives each test's `cases` count.

### Added (ADR 0093 T2)

- `assert value fails [pattern] [, message]` (experimental): passes when
  the call fails with an error matching the pattern, and otherwise
  reports what it returned (`returned: 3`, `returned: nothing`) or the
  error it failed with.

### Added

- `fastc run --fast` and `fastc build --fast` (experimental, ADR 0103):
  the quickest build while iterating. The C is compiled at `-O0` without
  sanitizers and linked against the cached release runtime; the program
  behaves exactly as its release build does, but runs slower. A cold
  build of `compiler/parse_dump.fc` with the runtime cached takes about
  1.8 s instead of 8.6 s. Refused together with `--debug`.


- Phase profile (ADR 0095): with `FASTC_TIMING_FILE` set, the compiler
  also records its checking and emission phases (`check.collect`, one
  `check.bodies` per error-set round, `check.generic`, `check.specialize`,
  `check.defunc`, `check.refusals`, `ownership.analyze`, `emit.proofs`,
  `emit.functions` and others), and module programs record
  `module_load`, `frontend` and `emit`. Off, nothing changes; on, the
  generated C is the same. Measurements and the staged plan are in
  `docs/research/meta-optimization.md`.
- `std.fs` paths (ADR 0094, experimental): `fs.entry(path)` and
  `fs.link_entry(path)` give an `Entry` (`RegularFile`, `Directory`,
  `SymbolicLink`, `Special`), following links or not; `fs.exists(path)`;
  `fs.canonical(path)` resolves links, `.` and `..` as `realpath`.
  Failures are `FsError` with the path. `FsError` now has one variant
  per errno: `NotDirectory` is new (`ENOTDIR`, which was `NotFound`), and
  `EPERM` and `EROFS` are `Other` (they were `Denied`); `fs.code(e)` and
  `fs.describe(e)` give the errno and the system's text.
- Self-hosting SH3c, pure part (ADR 0091, 2026-12-15): `compiler/syntax/modules.fc` parses module paths, orders and invalidates import graphs, and applies the std and package path rules exactly as `module_path.rs`, `module_graph.rs`, `std_library.rs` and `packages.rs` do: every line and word of every repository source taken as a path, edge cases, and 3000 generated graphs; gate stage "Self-hosted module paths" (`scripts/self-host-modules.sh`). Symbol resolution and the loader followed (below).
- Self-hosting SH3c, symbols (ADR 0091, 2026-12-15): `compiler/syntax/symbols.fc` resolves module-level names (definitions, overloads, exports, imports, lookups, stable keys) exactly as `module_symbols.rs` does, reading each module from the Fastc parser's tree with the hidden functions for defaults; gate stage "Self-hosted symbols" (`scripts/self-host-symbols.sh`) over every repository file's import graph and `tests/self-host/symbols`. Modules with views are skipped: view expansion is not ported.
- Self-hosting SH3c, the module loader (ADR 0091, 2026-12-15): `compiler/syntax/loader.fc` loads a project's module graph exactly as `module_loader.rs` does, on ADR 0094's `std.fs` paths: canonical paths inside the root, overlays, packages, the embedded std modules, budgets, cycles, and every error's text and located diagnostics; gate stage "Self-hosted module loader" (`scripts/self-host-loader.sh`) over every repository file as an entry and 47 fixture trees. Graphs and errors with views are skipped: view expansion is not ported.
- Self-hosting SH4, designed in ADR 0097 (2026-12-15): the type checker in seven sub-slices, with types interned as integers. SH4a, declarations: `compiler/check/decls.fc` collects one file's types and signatures exactly as the Rust checker does, every diagnostic in order; gate stage "Self-hosted declarations" (`scripts/self-host-decls.sh`) over every repository file and `tests/self-host/decls`. The checker's collection steps are now one function (`collected`) shared by `check_source` and a hidden `fastc_check::selfhost` dump; nothing it accepts or reports changes. SH4b, first step: `compiler/check/bodies.fc` checks the core of function bodies (literals, names, operators, `let`, changes, `if`, `while`, `for` over ranges, `return`, `print`, `eprint` and `panic`), giving the same typed bodies and diagnostics as the Rust checker. SH4b, second step: arrays, tuples, `none`, indexing (from the end, map keys), record and tuple field reads, assignment to places (`xs[i] = v`, `p.f = v`, `m[k] = v`, deeper paths), `for` over arrays and `if let`. SH4b, third step: building records and variants (positional with defaults, named, shorthand, spreads of the same or another record type, bare variants) and `with`, with every refusal; a function using anything later prints why it is skipped, on both sides by one rule (`compiler/check/slice.fc`). Gate stage "Self-hosted bodies" (`scripts/self-host-bodies.sh`) over every repository file and `tests/self-host/bodies`. The body rounds are now one checker method shared by `check_source` and the dump.

### Added (ADR 0084 PG1: std.postgres, experimental)

- `[database.NAME] engine = "postgres"` in fastc.toml, and std.postgres:
  `connect(url: Secret[str], database: "", insecure_local: false)`, then
  `exec`, `one`, `maybe`, `all` and `run`. The same `sql { … }` blocks
  run there, with `$1`, `$2`… parameters, and fail with std.sql's
  `SqlError`. libpq is linked only into programs that import it; its
  headers are found with `pg_config`.
- `connect` verifies the server (`sslmode=verify-full`, the only mode
  accepted) and logs in with SCRAM-SHA-256 only, so a server asking for
  `md5` or `password` is refused. `require_auth` and
  `channel_binding=disable` in the URL are refused. `insecure_local`
  allows a Unix socket or localhost without TLS and is refused for any
  other host. No message repeats the URL or its password.
- SQLSTATEs map to `Constraint`, `SerializationFailure`, `Deadlock`,
  `ReadOnly` and `Busy`, and anything else to `Engine(code, message)`.
  A data exception's message (SQLSTATE class 22) has the value it quotes
  blanked, since that may be a bound value.
  Columns decode by their PostgreSQL type, and `numeric` is refused as a
  `float`.
- Refused when compiling: `connect` on a SQLite database (including the
  implicit `main`), `open` on a PostgreSQL one, `table` records and
  `transaction` blocks on PostgreSQL, and `migrations`,
  `sqlite_minimum` or `exclusive` for a PostgreSQL database.
- Tested against a private PostgreSQL server with TLS and SCRAM, md5 and
  password roles (crates/cli/tests/postgres.rs); CI's full gate installs
  `postgresql` and `libpq-dev`.

### Added (map measurements)

- `bench/maps`: memory and time of small and large maps against Rust's
  `HashMap`, with results in `bench/maps/results.md` and the analysis in
  `docs/performance/2026-12-15-maps.md`. Measurement only; no runtime
  change.

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- Operands and arguments are evaluated left to right when the first can
  panic, as the language spec says. Before, in `a * a + b * b` with both
  products overflowing, a GCC build reported `b * b` and a Clang build
  `a * a`; and in `a * a + noisy(7)`, a function argument's
  `two(10 // zero, noisy(7))` or a method's `(a * a).min(noisy(7))`,
  `noisy` ran, and printed, before the panic that should have stopped it.
  An operand that can panic is now held in a temporary before the next
  one that can panic or act. Found by ADR 0096's NB0 prototype; golden
  tests `panic_operand_*`.
- A valued `match` whose arms are all `_`, and every `fastc test`, no
  longer fail the C compiler under `FASTC_STRICT=1`.
- An error in a `panic` message's hole, or in a pure side of an
  `assert`, is reported once instead of twice or three times.
- `x catch e { … }` on an expression that already failed to check (an
  unknown module or function) no longer also reports every use of `e` as
  undefined; only the real mistake is reported (ADR 0094).
- `f() catch e { … }` as a statement, its value unread, no longer
  requires the block to end with a value (ADR 0094).
- Under `FASTC_STRICT=1`, a program running a `sql` block failed to
  compile its C: GCC warned that the database-name lookup could index
  outside the table. The lookup is now bounded.

### Changed (ADR 0083 Revision 4: std.sql)

- `Sql`, `Value`, `SqlError`, `trusted`, `contains` and `retryable` are
  in the new module std.sql, shared by every database engine:
  `import std.sql.{Sql, SqlError}` beside `import std.sqlite.{Db, open}`.
  Importing them from std.sqlite is refused with help naming std.sql.
- `SqlError`'s `Other(code: int, message)` is now `Engine(code: str,
  message)`, the engine's own code as text; it gains
  `SerializationFailure` and `Deadlock`, which `retryable` accepts.

### Changed (ADR 0083 Revision 4, the engine seam)

- `fastc explain sql --json` gives each database's `engine`, and each
  statement's `engine`, `effect` (`read`, `write` or `unknown`, as the
  engine describes the statement) and `transaction`.
- A statement that changes the database is recorded as a write; it was
  `unknown` unless it was a `SELECT`.
- Refusing `BEGIN` in a block points to `transaction db as tx { … }`.
- Types in data messages are named as Fastc writes them: `byte`, not
  `u8`.
- Inside the compiler, blocks reach their database's engine, which
  builds the schema the migrations make; a test keeps std.sqlite's
  transaction statements equal to the engine's.

### Changed (ADR 0098)

- Smaller small maps: the map header is 64 bytes (was 112) and a map's
  first entry block holds 2 entries (was 8), growing to 4, 8 and on. A
  `{str: int}` of 1 or 2 entries takes 151 bytes (was 343), `{}` 88 (was
  135). Large maps use the same memory; operations on them run about
  10 more instructions each, with no resolved difference in time.
  Measurements in ADR 0098.
- `{}` allocates nothing: each map type's empty map is one shared static,
  and the first change gives a map its own (ADR 0098, second step). Maps
  find up to 8 entries by comparing keys and get their index at the 9th
  entry, where it was the 5th: a `{str: int}` of 5 to 8 entries takes 295
  bytes (was 375), of 9 to 16 entries 632 (was 695), an empty one only
  its 8-byte slot (was 88).

## 0.2.5 — 2026-12-15

### Added (ADR 0093 T1)

- `fastc test --verbose` (`-v`) lists every test with its time, then the
  three slowest. Without it the output is unchanged.
- `fastc test geo.shapes` runs a module's file, found as `import` finds
  it.
- ADR 0052's example compiles, and a test runs it from the document.

### Changed

- 15 items are Preview, the first (ADR 0070):
  - positional records, `borrow` parameters, regions, array slices,
    string views, tests and `assert`;
  - defaults and named arguments, `with`, shared function names and
    `without(…)`;
  - `fastc test`, `version`, `capabilities` and `check-buffer`;
  - `std.net`, on Linux.

  Preview means a change needs an ADR and migration guidance (ADR
  0065). Each item names its fixtures by path in
  `docs/feature-matrix.md`. Eight audited items stay experimental, each
  with its blocker in `docs/stability.md`.
- `fastc version` refuses arguments (exit 2) instead of ignoring them.
- `fastc --help` no longer labels the four commands experimental.

### Added

- `table` records (ADR 0083 DB6, capability `sql_table_records`,
  experimental): `type Book(…) table books` binds a record to a table
  its migrations make, checked when compiling (every field a column, a
  single key column that can't be `NULL`). `db.get[Book](id)` gives a
  `Book?`, `db.require[Book](id)` a `Book` or `NoRow`,
  `db.insert[Book](title:, author:, …)` the new key,
  `db.update[Book](id, title: …)` and `db.delete[Book](id)` whether a
  row had the key. Each is a statement the compiler writes, shown by
  `fastc explain sql`; an update sets only the fields it names, so two
  updates of different fields both survive. Refused when compiling: an
  update naming no field, the key or a generated column, an insert
  leaving out a column it must give, and a value of the wrong type.
- Transaction blocks (ADR 0083 DB5, capability `sql_transactions`,
  experimental): `transaction db as tx { … }` runs its body in a
  transaction through the handle `tx` and commits at its end; `fail`, a
  `?` passing an error or a failed commit rolls it back and passes the
  error on. `transaction read db as tx` begins a deferred transaction
  with `PRAGMA query_only` on, so the connection refuses writes;
  `transaction serializable` is `transaction` in SQLite. A block is an
  expression whose last line can be its value; one begun on a block's
  handle is a savepoint, rolled back by a caught failure. Refused when
  compiling: `return`, `break` and `continue` leaving a block, `?` on an
  optional in it, using the handle it began on, the handle escaping,
  catching a statement's error inside it (unless in a nested block), a
  redundant `?` after it and a write in a `read` block. Refused when
  running: a statement through any other handle on the connection
  (`InTransaction`), manual `BEGIN`, `COMMIT`, `ROLLBACK`, `SAVEPOINT`
  and `RELEASE` in a block (`InTransaction`), and anything after a
  statement failed and was caught (`TransactionAborted(first:)`).
  std.sqlite's `retryable(e)` is true for `Busy`, and its `transaction`
  function now uses the same runtime.
- Predicates (ADR 0083 DB4, capability `sql_predicates`, experimental):
  `predicate matching(s: Search, pattern: str) { … }` declares one SQL
  condition at the top level, and `@{matching(s, pattern)}` splices it
  into a `sql` block or another predicate, in parentheses, so its
  `OR`s stay together. Arguments are evaluated once, left to right; the
  body sees only its parameters; its values are checked and its columns
  resolved against the block's database where it is spliced. A `;`, a
  parenthesis that doesn't balance, a predicate using itself, an unknown
  or wrongly called predicate and `export predicate` (a predicate is
  used only in its own module) are errors. `fastc symbols` lists
  predicates, and the VS Code grammar highlights their bodies as SQL.
- Databases (ADR 0083 DB3, capability `sql_schemas`, experimental):
  `[database.NAME]` in `fastc.toml` with a `migrations` folder. The
  checker runs the migrations in a closed-off SQLite inside the compiler
  (no files, ATTACH or extensions; 10 seconds and 256 MiB) and checks
  every `sql` block against the schema they make: unknown tables and
  columns, result columns a field can't hold, missing, extra and
  repeated columns, and values a STRICT column can't hold are errors.
  What it can't prove (outer joins, UNION, expressions) is still checked
  on every row. `fastc explain sql` shows each statement's levels.
  `open(path, database:)` refuses a library older than the newest
  feature the database's SQL uses (`EngineVersion`); `sql NAME { … }`
  and a module's `database NAME` line pick a database, and a block run
  on another database's handle fails with `WrongDatabase`.
  `db.migrate()` applies the migrations built into the program under an
  exclusive lock, recording checksums; `db.require_schema()` fails with
  `SchemaDrift` naming each difference. `fastc db` validates, shows,
  reports on and applies them. SQL that SQLite refuses is now an error
  when compiling.
- `docs/formats.md` documents `fastc.symbols.v1`, the `fastc.docs`
  formats and `fastc.layout.v1`, listed under `formats` in the
  capabilities file.
- The language spec states the evaluation order
  (`tests/golden/evaluation_order.fc`).
- Views (experimental): `if c then a else b` works as a child, a URL
  property takes a string literal such as `"/todos/{id}"` (checked at
  compile time, holes percent-encoded), and an empty `class` is left
  out (`docs/ui-grammar.md`).

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- Views: the enhancement script (`fastc-ui-enhance-3`) no longer drops
  clicks silently. At most 32 server events wait for a slow server; it
  used to accept more clicks and discard them. Now, while 32 wait, the
  state form's event buttons are disabled, and they are enabled again as
  the queue drains; buttons the server disabled stay disabled
  (`crates/cli/tests/ui_enhancer.rs`, run under node).
- Generated C compiles again under Clang with `FASTC_STRICT=1` (`-Wall -Wextra -Werror`), as the golden suite's debug runs and `scripts/gate.sh` use it. Tests of whether an optional is empty, since the one-pointer optionals of ADR 0080 L4, and array membership loops wrapped a comparison in two pairs of parentheses, which Clang's `-Wparentheses-equality` rejects; GCC accepts it. 312 of the gate's Clang golden runs failed.
- A `with`, or a spread, that replaced every field of a record of
  scalars left its base unread in the generated C, which `gcc -Werror`
  (`FASTC_STRICT=1`) rejected. The base is still evaluated, for its
  effects, and is now marked used (`tests/golden/evaluation_order.fc`).
- A binding the program never reads, `_x = f()`, made the generated C
  fail under `FASTC_STRICT=1` (`-Werror` refused the unused variable),
  which the golden tests use. Ordinary builds only compiled it with a
  warning.
- More `serve_workers` workers could answer fewer requests (ADR 0048).
  After each pass a worker polled for 100 µs before sleeping, so a
  worker with little to do, or one of more workers than free cores,
  took CPU the load generator or busy workers needed: 8 workers on 4
  CPUs used 98 µs of CPU per request where 1 used 40. A worker now spins
  only when its last wait for work ended within 100 µs, and yields
  between polls. With kept-alive connections, 8 workers on a 4-CPU VM
  went from 78,608 to 115,814 requests a second (`ab -k`). With a new
  connection per request `ab`, one thread, stays the limit. Affects
  every release with `serve_workers`.

### Added

- Integers and floats have `a.min(b)` and `a.max(b)` (experimental,
  ADR 0092): `at.max(0).min(n)` clamps. Ties give the receiver and a
  NaN panics like `<`; `min(a, b)` is refused with a hint to the method.
- Arrays have `xs.contains(x)`, so `x in xs` and `x not in xs` work on
  arrays as on strings and maps (experimental, ADR 0090). Elements are
  compared with `==`, and types `==` refuses are refused here too.
- `std.http.listen_workers(address, port, workers)` binds the workers'
  sockets before serving them with `serve_workers_on(w, setup)` or
  `serve(…, listener: w)`, and `port(w)` gives the port: a program can
  print the port chosen for port 0, or report a taken port before
  opening its database, without binding a probe socket first (ADR 0048,
  "binding before serving").
- `sql { … }` blocks (ADR 0083 DB1, capability `sql_blocks`,
  experimental). `$name`, `$a.field` and `$(expression)` bind values,
  evaluated once where the block is written; the block is an `Sql` that
  owns them and can be stored, returned and passed on. Run it with
  `one`, `maybe`, `all` or `run`, the row type taken from the annotation
  (`books: [Book] = all(db, q)?`): a record's fields are read
  from columns by name, and a scalar from a single column. Refused when
  compiling: a Secret, record, sum or array value, SQLite's own `?`,
  `:name` and `$1` parameters, two statements, `BEGIN` and the other
  transaction statements, an empty block and a named database. A `u64`
  above the int range or a NaN fails with `SqlError.Range`. A block run
  straight away makes two allocations per query, against six for
  `query(db, text, [Value…])`. New `SqlError` variants: `Column`,
  `NoRow`, `TooManyRows` and `Range`. The `library_api` recipe and the
  todo examples use blocks; `fastc fmt` keeps a block's SQL as written,
  and the VS Code extension highlights it.
- Explicit type arguments (ADR 0058, capability
  `explicit_type_arguments`, experimental): `all[Book](db, q)`,
  `db.one[int](q)`, `decode[Todo](text)`. A type parameter used by
  neither the parameters nor the result is now allowed, and each call
  names it; constructors, extern functions, function values and built-in
  methods refuse type arguments.
- Typed rows are checked fully (ADR 0083 DB2): the result's columns must
  match the record's fields exactly, before any row is read, and a
  missing (even with a default), extra or repeated column fails with
  `Column` naming it; NULL into a field that isn't optional, a value out
  of a fixed-width integer's range and text that isn't UTF-8 fail naming
  the column. `for b in db.rows[Book](sql { … })? { … }` reads one row at
  a time, allocating nothing per row for a record of ints, and releases
  the statement on every way out of the loop; a write through the same
  connection inside the loop fails with the new `SqlError.CursorOpen`.
  `contains(text)` builds an escaped `LIKE` pattern.

### Changed

- Decoded arrays are allocated once, at their final size (ADR 0080 L3): the direct JSON decoder keeps an array's elements on a per-thread scratch stack and moves them into an exact-size array at `]`; an array past 64 KiB spills into an ordinary doubling array. `bench/json`: decode makes 239,534 allocations instead of 272,867 and allocates 13.54 to 12.62 MB, peak live bytes 25.51 to 24.71 MB, peak RSS of the decode stage 30.6 to 29.4 MiB (Rust 28.2), decode instructions 34.09M to 33.08M. Wall time and HTTP unchanged within noise. New `tests/golden/decoded_arrays.fc` and runtime `test_scratch_stack`.
- Arrays have a 40-byte header (ADR 0080 L2): `FcArr` is `{ h, et_tagged, len, cap, data }`, and `room` and `owner` move to a 56-byte `FcArrX` that only slices and arrays whose inline elements outgrew their room use; two low bits of the type pointer record the kind. `bench/json`: decode allocates 14.53 to 13.54 MB, peak live bytes 26.79 to 25.51 MB, peak RSS 31.9 to 30.6 MiB (Rust 28.2), decode instructions 34.75M to 34.07M. Wall time and HTTP `/orders` and `/db` unchanged within noise. New `tests/golden/array_kinds.fc` and runtime `test_array_kinds`.
- `fastc docs std.NAME` lists an opaque type without its fields, which
  are hidden outside its module (`type Sql sealed opaque literal`).
- A field with a default no longer stands in for a missing column when
  decoding rows (ADR 0083 section 6): name every field in the query, with
  `AS` if needed.
- A `literal` type may have fields after its `str` field when each has a
  default (ADR 0062), so `Sql` carries its bound values.
- `run(db, sql, params)` and `query(db, sql, params)` take `params`
  as an optional argument, `[]` by default.

- A new connection takes four system calls fewer on Linux: `accept4`
  sets it non-blocking and close-on-exec, and its first watch is an
  epoll add rather than a failed change (ADR 0044).
- `std.sqlite.open` opens the connection without SQLite's own mutex
  (`SQLITE_OPEN_NOMUTEX`): a fastc process runs one thread, so locking
  around every call only cost time, about 3% of a worker's CPU. Its
  flags are otherwise those of `sqlite3_open` (ADR 0045).
- The `library_api` recipe sets WAL mode once before the workers start,
  so workers read while another writes and a read makes three system
  calls instead of eight. `open` still leaves the journal mode alone:
  it is stored in the database file (ADR 0045, "Measured cost per
  query").

## 0.2.4 — 2026-12-14

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- A `Secret[str]` given where a `str` is wanted suggested `use interpolation:
  "{x}"`, which writes `Secret(…)`, not the value. The help now names
  `.reveal()` (golden `err_secret_reveal`).
- A program importing std.net or std.http didn't compile with a C
  compiler that has no Linux kernel headers, such as `musl-gcc -static`
  for a `FROM scratch` image (ADR 0068): 0.2.3's std.net included
  `linux/filter.h` for its workers' connection filter. The few
  definitions it needs are now in std.net itself. Affects v0.2.3.
- A generic function given nothing for a type parameter, such as
  std.sqlite's `transaction` with a body that returns nothing, produced
  C that the C compiler rejected, so the body had to return a value it
  didn't need. The copy now binds, passes and returns nothing without a
  value, each call still running in order; one that would keep nothing
  in an array, optional, map, tuple or record field is refused at the
  call, naming where (ADR 0058 section 4c). Affects every release with
  generics.

### Agent tooling

- `fastc agent topic start` opens the guide with a discovery checklist
  and a task-to-path table. The guide gains `tests` and `logging`
  topics and a raw-string section; its JSON examples use raw strings.
- New recipes `route_tests`, `cli_options` and `library_api`. Every
  recipe is now checked, run and tested by `embedded_examples.rs`, and
  `fastc agent recipes --json` reports `checked_run_tested`.
- `fastc docs std.MODULE --source` prints the module's shipped Fastc
  source and C shim (experimental).
- `fastc docs` lists each overload once, with its own signature
  (overloads such as the two `serve` functions were listed twice).
- `raw_strings` is listed in capabilities as experimental.

## 0.2.3 — 2026-12-14

### Security

- Another process run by the same user could take a share of a
  server's connections. `std.net.listen` set `SO_REUSEPORT`, for
  `serve_workers`, so a second server on the same port, such as an old
  copy left running, started without an error and the kernel split the
  connections between the two. `listen` no longer sets it, and a port
  in use fails with `AddressInUse`. `serve_workers` binds its sockets in
  the parent before any worker starts and holds them while workers
  restart. On Linux each worker keeps its own queue, and a BPF program
  hands connections only to these sockets, so a socket another process
  adds with `SO_REUSEPORT` gets none; elsewhere the workers share one
  socket. Affects v0.2.0 to v0.2.2.

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- An HTTP/1.0 client that asked to keep its connection, such as
  `ab -k`, waited forever: std.http kept the connection open but didn't
  say so, and such a client keeps a connection only when the answer
  carries `Connection: keep-alive` (RFC 9112, section 9.3). The answer
  now says so; an HTTP/1.0 request that doesn't ask still gets
  `connection: close`. Affects v0.2.0 to v0.2.2.
- A guard such as `_ if x == n => …` failed to parse: `n => …` was read as
  a function value. A name or `(…)` followed by `=>` at the guard's own
  nesting level now ends the guard. Affects v0.2.0 to v0.2.2.

### Added (experimental, ADR 0082)

- Byte literals: `'a'` is a `byte`, with the escapes `\n \t \r \0 \\ \'`
  and `\xNN`. They compare with bytes (`s.byte_at(i) == '{'`) and are
  patterns, alone or in ranges (`'0'..='9'`). One ASCII character only:
  `'é'` (two bytes in UTF-8), `''` and `'ab'` are refused with a fix, and
  there is no character type. They compile to the same integer constants
  as the codes they replace.
- `catch e { … }` (`catch _ { … }` when the error is unused): a block that
  runs when the call fails and leaves (`return`, `fail`, `break`,
  `continue`) or ends with the value, as a `{ … }` match arm does.
  `catch e => { … }` is refused with a fix, and `catch { … }` is still a
  map fallback. In the head of an `if`, `while`, `for` or `match`,
  `x catch y {` keeps its meaning (fallback `y`, then the body); write a
  block handler there in parentheses.
- A `match` arm may jump directly: `2 => continue`, `_ => fail E`,
  `0 => return v`, `-1 => break`, where 0.2.2 needed braces. The emitted C
  is the same as for the braced arm.
- Capabilities `byte_literals`, `catch_blocks` and `match_arm_jumps`, the
  VS Code grammar for byte literals and a `catchblock` snippet, the
  `byte_scanner` recipe, and the guide, spec and mistakes entries.

### Changed

- std.json, std.crypto's `unhex`, std.auth's base64 and the self-hosted
  lexer and parser (`compiler/`) are written with byte literals, byte
  patterns, arm jumps and no needless conversions: 1,270 to 1,223 lines in
  std.json, and 22, 102 and 50 `.to(int)`/`.to(u64)` conversions down to
  7, 14 and 9 in the lexer, parser and std.json. Their behavior and the
  self-hosted output are unchanged, and the self-hosted timings are the
  same within noise.

## 0.2.2 — 2026-12-14

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- A form with an empty value for a number, such as `qty=` from a blank
  input, crashed the program: `json.decode_form`, and so std.http's
  `r.form()`, panicked ("byte index 0 is out of range"), which ended a
  server on the first such request (exit 101). It is now a typed error,
  "expected an integer, found an empty value" (a 400 from `r.form()?`);
  optional fields already took an empty value as `none`. Affects v0.2.0
  and v0.2.1.
- `break` in an arm of a `match` on a sum type, inside a loop, left only
  the `match`: the loop went on with the next iteration. The arms compile
  to a C `switch`, and C's `break` there leaves the `switch`. From a
  `catch` handler's `match`, the program also went on with a zero value
  and released the error a second time. Such a `break` now jumps out of
  the loop after releasing what the iteration owns
  (`tests/golden/match_break.fc`: `for`, `while`, nested loops, and a
  `catch` whose error holds a string). Affects v0.2.0 and v0.2.1.
- `print` to a file or pipe was buffered in 4 KiB blocks by C's stdio,
  so a server's lines reached its log only after 4 KiB or at exit, and
  programs sharing a pipe split each other's lines. stdout is now written
  by the runtime according to where it leads (ADR 0081): to a terminal,
  each line when printed; to a file or pipe, in whole lines, before the
  program waits for anything (a request, input, a sleep, a child), before
  an `eprint` or a std.log event, at exit, and within 10 ms of running
  time otherwise. A pipe gets whole lines in writes of at most 4 KiB, so
  no line is torn. `FASTC_STDOUT=line` writes each line at once. Bulk
  output is also faster: 2,000,000 lines to a file take 0.045 s (0.122 s
  in v0.2.1) and to a pipe 0.068 s (0.184 s), with no allocation per
  line (v0.2.1: one per interpolated line) and 549 syscalls instead of
  8,045. The cost is size: Hello World is 22,568 bytes (17,520 in
  v0.2.1).

### Added

- `eprint(…)` (experimental, ADR 0081): writes a line to stderr, taking
  what `print` takes.

- A `catch` handler that is a `match` whose arms all leave with `break` or
  `continue` (for example `catch e => match e { Busy(k) => { … continue }
  Gone(w) => { … break } }` inside a loop) was refused as giving no value.
  Arms that end in `break` or `continue`, also through both branches of an
  `if`, now count as leaving, like `return` and `fail` did.

### Changed

- `fn main(args: [str])` now says `main` takes no parameters and shows how to
  read arguments with `std.process`.
- Programs with imports reported a bad type or case name as "invalid or
  conflicting constructor `X`" or "type names must start uppercase" with no
  location. They now point at the declaration, or at the name in the
  `import` that brought the type in, and say what clashes: for example
  "case `Busy` of `SqlError` has the same name as the type `Busy`" (std.sqlite
  has a `Busy` case), a case that is also a function, a lowercase type name
  (with the uppercase spelling), or a type named `InvalidUtf8`.

- A log hole reading a part out of a value that isn't `Log`, such as
  `{r.method}` of std.http's `Request`, is still refused (ADR 0063: taking a
  part out is a named step), but the help now shows the step with the
  program's own path: "name the part first, `method = r.method`, then write
  `{method}`", instead of a generic `id = value.id` and unrelated functions.
- A call to `print`, `eprint` or `panic` means the builtin even where a
  function of that name is (refused) declared, so the refusal is the only
  error.
- `fastc COMMAND --help` (or `-h`) prints that command's usage and exits 0
  for every command. Before, `check-buffer --help` and `lsp --help` waited on
  stdin, `run --help` looked for `--help.fc`, and `explain --help` exited 2.

- `f() catch Item(…).name`, where the fallback's field read was meant for
  the result, now says the fallback is everything after `catch` and shows
  `(… catch fallback).name`.
- `[a, b].mount("/api")` on route tables (and any method of one array called
  on an array of arrays) now says to join them first, `.flatten().mount(…)`,
  instead of suggesting `.count()`.
- An argument whose type is already an error no longer adds "can't tell what
  `E` is in this call" and "can't tell this lambda's type". For `first([])`
  the error is now "can't tell the element type of `[]`", at the `[]`.
- A `match` arm that doesn't parse, such as `_ => fail NotFound(n)`, is one
  error: the arms and declarations after it parse as before, instead of
  "only `fn`, `type`, `view` and `test` declarations are allowed at the top
  level" at the `match`'s closing brace. The self-hosted parser
  (`compiler/syntax/parser.fc`) recovers the same way.
- The agent guide (`fastc agent topic mistakes`) has a "Common mistakes"
  section: one checked program with `catch fail` on an optional, a `fail`
  arm, `json(…).header(…)`, `.flatten().mount(…)`, `(… catch v).field`, `/`
  and `//`, and `s.bytes()`, each with the message the wrong form gets. A
  test now checks every guide program with `fn main` and runs each one whose
  output the guide states.

## 0.2.1 — 2026-12-14

### Fixed

- `fastc docs --openapi` and `openapi(…)` follow route tables through
  `same_origin()` and `cors(…)`, which keep the routes as they are, and
  into the program's own functions taking a table and returning one built
  from it (`fn guarded(rs: [Route[Db, E]]) -> … = rs.same_origin()`), so
  their routes and responses appear instead of "can't be followed when
  compiling". The same following finds route clashes through them.

- Release builds made with GCC could corrupt an error passed up with
  `?`, so a `std.http` server crashed (SIGSEGV) on the first request that
  fails, such as a 422 for `?limit=0`. This affects v0.2.0 and
  v0.1.0-preview.1. The handler returned a record, `Page(items: [int], total:
  int, next: int?)`, and failed with an error union. GCC's `-O2` scalar
  replacement copied the result through the record's fields and skipped
  their padding, which held half of the error's string pointer. Debug
  builds, `fastc test`, clang and `-O1` were unaffected. Generated structs
  now declare every gap as a member, at the same offsets and size (each
  asserted against the natural layout), so no byte of a value is padding
  (ADR 0080 amendment). New tests: `tests/golden/union_padding.fc`, a
  release build under GCC with AddressSanitizer, and a `-Wpadded` check
  of the generated types.

## 0.2.0 — 2026-12-14

The first release ([ADR 0070](docs/adr/0070-preview-and-the-road-to-stable.md),
amended 2026-12-14). Linux x86_64 only. Nothing is Stable yet: Stable
needs a second target (ADR 0070 section 6.1), item by item.

### Preview items

Validated; they change only through an ADR revision with migration notes
(ADR 0065). The authority is `docs/capabilities-v1.json`.

- Commands: `check`, `fmt`, `run`, `build` (its `--log` flag is
  experimental), `agent` (its `--json`, `topics`, `topic`, `query`,
  `context` and `recipes` forms are experimental), `doctor`, `examples`.
- Language features: `named_records`, `collection_pipelines`,
  `explicit_typed_fail`, `named_record_argument_shorthand`.

Everything else (the standard library, generics, interfaces, routes,
views, `mut` and `borrow` parameters, regions, `std.memory`, record
layouts, the other commands) is experimental and may change in any
commit. `fastc capabilities --json` lists each item's level.

### Migration notes

No Preview item changed incompatibly since `v0.1.0-preview.1`. Programs
that compiled with it still compile. Some programs it refused are now
refused with clearer messages: a `catch` handler written as a `{ … }`
block, a `match` arm giving `continue`, `break`, `return` or `fail`
directly where a value is expected, and binding a `match` that gives no
value.

### Changes since v0.1.0-preview.1

Initial consolidated record; not an exhaustive historical changelog.

- Self-hosting research (ADR 0071, 2026-12-14): `compiler/syntax/lexer.fc`, the lexer written in Fastc, gives the Rust lexer's exact tokens and diagnostics on 343 files, checked by the gate's new "Self-hosted lexer" stage (`scripts/self-host-lexer.sh`). That first version was slower than Rust; the shipped compiler doesn't use it.
- `mut` parameters (ADR 0073, experimental, 2026-12-14): `fn add(p: mut Parser, node: int)` changes the caller's `mut` variable in place, passed by address in C. Refused: an argument that isn't a `mut` variable, the same variable given twice, captures, function values, older region variables, defaults, fields, interfaces, `async fn` and `Block[T]`. `fastc examples mut-parameters`; `fastc symbols --json` and `fastc explain resources` report `"mut"`. State threaded through calls no longer copies: 40,000 tokens through a parser state, 27 s before, 6 ms after.
- `std.fs` and `std.process` (ADR 0074, experimental, 2026-12-14): `process.args()` gives a program its arguments; `fs.read`, `read_text`, `write` and `write_text` read and write whole files, failing with `FsError` carrying the path. `fastc examples line-count`.
- Fixed diagnostics: an assignment as a `match` arm is reported as such, with the block to write, and no longer makes the next arm read as a lambda; types on names unpacked from a tuple are refused with the fix; changing a parameter suggests a copy or a `mut` parameter.
- Self-hosting (ADR 0071, 0072): the Fastc lexer rewritten on `mut` parameters with scalar tokens, at parity on 350 files and faster than the Rust lexer at lexing alone (88 against 128 ms for 20 passes, informal); ADR 0072 proposes SH2, the parser.
- Self-hosting SH2a (ADR 0072, 2026-12-14): `compiler/syntax/parser.fc` parses types, patterns and expressions exactly as the Rust parser does, trees, spans and diagnostics, on 11,635 fragments harvested from the repository plus hand-written edge cases; gate stage "Self-hosted parser" (`scripts/self-host-parser.sh`). Lexing and parsing them 20 times takes about 215 ms against Rust's 300 or more, with fewer allocations and a higher peak heap (informal). The shipped compiler doesn't use it.
- Self-hosting SH2b (ADR 0072, 2026-12-14): the Fastc parser also parses statements and blocks, with the Rust parser's trees, diagnostics and recovery, on 13,108 harvested and hand-written fragments (979 blocks); a `match` arm or `catch` handler written as a block is no longer skipped.
- Self-hosting SH2c (ADR 0072, 2026-12-14): the Fastc parser parses whole files: functions, records and sum types with every clause, interfaces, `extern` blocks, tests, `builtin`, `import`, `export` and views, with the Rust parser's trees, diagnostics, recovery and structural budget, before views are expanded. The gate compares 20,835 fragments, 508 of them whole files; on whole files it lexes and parses in 355 ms against Rust's 743 for 20 passes (informal).
- Self-hosting SH3a (ADR 0091, 2026-12-15): `compiler/syntax/diag.fc` renders diagnostics, their v1 JSON and "did you mean" suggestions exactly as `crates/syntax/src/diag.rs` does, on every repository source plus hand-written cases (tabs, CRLF, lone `\r`, multi-byte text, spans past the end); gate stage "Self-hosted diagnostics" (`scripts/self-host-diag.sh`). It is slower than Rust (931 ms against 582 for the whole dump, informal). The Rust edit distance now lowercases ASCII only, which changes no suggestion: names are ASCII.
- Self-hosting SH3b (ADR 0091, 2026-12-15): `compiler/syntax/fmt.fc` formats exactly as `crates/syntax/src/fmt.rs` does, on every repository source formatted as written, twice, and in three unformatted variants, plus hand-written cases (long and nested lists, clause words, `sql` blocks, trailing Unicode white space, CRLF, invalid source); gate stage "Self-hosted formatter" (`scripts/self-host-fmt.sh`). Faster than Rust, 363 against 508 ms (informal). The shipped compiler doesn't use it.
- Values from `match` block arms (ADR 0075, experimental, 2026-12-14): in a `match` used as a value, a `{ … }` arm gives its last line, or leaves with `return`, `fail`, `break` or `continue`; binding a `match` whose block arm gives nothing is refused with the fix. `fastc examples match-values`.
- `xs.truncate(n)` (ADR 0075, experimental, 2026-12-14) keeps the first `n` elements of a `mut` array in place; a negative `n` panics.
- Fixed: with `mut` parameters, a value assigned into an indexed place was read after the index in C but before it in the ownership facts; the facts now follow C's order.
- Faster: `==` on a sum type without fields compares tags in C instead of calling the runtime's generic equality.
- Fixed: with `mut` parameters, `pair(ys.count(), grow(ys))` and `ys.count() + grow(ys)` ran `grow` before reading `ys`. Arguments, operands, builtin receivers such as `p.text.byte_at(advance(p))` and `extern` arguments are now read left to right. An argument that reads a `mut` variable into a scalar, `push(p, parse(p)?)`, is no longer refused as sharing it.
- Fixed: the Fastc lexer stopped with an error on a closing bracket that opened nothing; it reports it as the Rust lexer does.
- Fixed: `print("\é")`, an unknown escape before a non-ASCII character, made `fastc check` panic. It is now an "unknown escape sequence" diagnostic.

- Core language, records, sum types, optionals, typed errors, tuples, sized integers, lambdas, strings and maps documented in README.
- Semantic optimization and managed-frame research continue; production certification is separate.
- Added float round/floor/ceil/trunc and effect classification (37a5aec, c2a54b4).
- Specialized single native integer print (29bebe2). Rounding executable stripped size measured 22736 -> 14544 bytes; C 14472. CPU/RSS follow-up pending.
- Recorded resource scorecard and baseline golden failure (8b312d2).
- Updated obsolete record diagnostics and added positive positional/named constructor fixture (06deb30, 0380490); focused validation pending.
- The installer now says when its folder is not on PATH and prints the exact lines to add it, for this shell and for new ones.
- Diagnostics from a zero-knowledge agent trial: `catch e => { … }` now says a handler is one expression (was a map-literal `:` error); a `catch` handler that is a `match` giving no value says so (was "expected int, found nothing"); `continue`/`break`/`return`/`fail` where a value is expected says it is a statement and points to `2 => { continue }` (ADR 0075). No language change. `fastc docs std.MODULE --json` exports gain an optional `doc` field from the std source comment, and `--signatures` is accepted for modules (was invocation_error). Golden: err_catch_block, err_block_arm_value.
- Established provisional language contract, capability inventory and engineering assurance policy. Historical/API audit and full certification pending.

- Experimental declarative views (docs/ui-grammar.md): the `view`/`state`/`derive` grammar with an executable ambiguity corpus; a typed UI IR checked against the versioned web schema `fastc-html-1`; lowering to std.html's balanced builder for native SSR; compiler-generated transactional browser code for client views; `fastc ui facts|client|classes|assets`; the native UI lab migrated to views, with pinned Tailwind 4.3.5.
- Interactive views run on the native server: state travels in the page URL through one page-wide state form, each `on.click` is a GET submission naming a handler, handlers run as native code guarded by their button's `if` conditions and `disabled`, and `if`/`for`/`match` may read state. Pages work without JavaScript; the compiler's optional fixed enhancement script (`fastc-ui-enhance-1`) replaces the generated per-view browser code, updating the page in place from the server's HTML. std.html gains `UiRequest`, `ui_request`, typed state decoding, `ui_state_form` and `ui_settled_url`; facts move to `fastc-ui-facts-2`.
- Views: execution boundaries are explicit (ADR 0076). `client view` is reserved for browser-local execution and rejected until it exists; `server view` may hold state. Handlers compile to `ui__handler_*` functions that the checker refuses when they may, transitively, write output, call C or call an unresolved function value, since they run on GET requests.
- Views: `client view` runs in the browser (ADR 0076, section 4). Rather than a second, JavaScript implementation of the language, the browser build is the native backend's C for the same program, compiled for wasm32 against a freestanding C library (`runtime/wasm`: bump allocation, buffered output, exact float formatting and correctly rounded `strtod`, checked byte-for-byte against glibc). `fastc ui wasm` and `fastc ui assets --client` build it reproducibly; the enhancement script (`fastc-ui-enhance-2`) runs it in a fresh instance per event and updates the view's root only when the run succeeds. Client state stays in the page, never the URL; parameters are `int`, `bool` or `str`; the whole view is held to the handler effect rule. Server re-renders keep client views' local state. Facts move to `fastc-ui-facts-3`. The native UI lab gains a client-view bill splitter, and its CSP allows `'wasm-unsafe-eval'`.
- Server actions as standard-library functions, not syntax (ADR 0076 section 6). std.json `decode_form` reads an HTML form's fields as a typed value, with the compiler-written decoders JSON uses, so `check`s and `writable:` rules apply. std.http adds `form`, `form_for`, `form_fields`, `form_field`, `from_other_site` and `FormError`. The new std.action module refuses forms from other sites and checks a signed token bound to a MAC of the session (`token`, `field`, `read`, `read_for`, `allowed`). std.sqlite adds `transaction`, which a drop guard rolls back on any failure, and `claim` for once-only keys. std.html adds `hidden_field`. The checker's viewer rule now covers the new readers, so a type with `writable:` rules can't be read from a form without its viewer.
- std.json decodes straight from text into the target type (ADR 0077): the compiler writes a reader for each type, and anything it can't confirm (unknown, escaped or duplicate keys, missing fields, failed `check`s, out-of-range numbers) goes to the tree-based general path, which still gives every error. `decode(text, viewer:)` takes the direct value when no `writable:` rule refuses the viewer. `bench/json` decode: 178 ms to 33 ms, allocations 970k to 323k. `tests/fuzz/json_decode.py` compares decoding under two compilers on random and mutated documents.
- Fixed a leak: a string interpolation or `print` whose argument left early (a failing `?`, a `catch` that returns) leaked its buffer. Found by the JSON fuzzing in debug builds; `tests/golden/interp_exit.fc`.
- `bench/json/run.py` reports fastc's per-operation allocation and reference counts (`FC_RESOURCE_METRICS`) and, with `--instructions`, instruction counts from callgrind.
- Float formatting computes the shortest digits with one rounded operation, checked exactly, for up to 15 digits, instead of up to 17 `snprintf`/`strtod` calls; the text is unchanged (checked on 12 million values).
- Strings written into the buffer that holds them (ADR 0078): a function returning an interpolation, or one string it only appends to, gets an `__into` version that its callers' interpolations, `print`s and accumulators write through, so nested parts make no string each. std.json `encode` of `bench/json`: 25.7 ms to 12.0 ms, allocations 428k to 62k.
- std.json scans strings for bytes to escape 16 at a time (SSE2 or NEON, a byte loop elsewhere and with `-DFC_JSON_SCALAR`).
- std.json checks decoded fields that the program never reads, without building them (ADR 0079). A whole-program analysis finds the unread fields, and the direct decoder validates their values, keys, duplicates and required fields as before and stores an empty value. Anything unusual still goes to the general path. `bench/json/select.fc`, which reads only `qty`: about 18 ms per decode, against 25 ms with every field built. `tests/fuzz/json_select.fc` fuzzes it against the earlier compiler.
- std.json's decoders compare member keys with the runtime's `fc_str_json_key_is` (a length check and `memcmp`) instead of a byte loop in std.json: one `bench/json` decode 34.0M to 31.2M instructions. A small-block free list and inline room for empty arrays were measured and dropped (docs/performance/2026-12-14-std-http-json.md).
- A function that builds a string by pushing onto it now writes through its `__into` version from its plain version too, so std.json `encode` writes a whole document into one buffer. A finished buffer becomes the string without a copy, and `fc_buf_add` appends inline. `bench/json` encode: 15.3M to 7.2M instructions, allocations 61,909 to 21,909, 8.79 ms against serde_json's 7.55 ms in the same run (ADR 0078 amendment).
- `bench/http/run.sh` gives oha one worker thread per CPU it is pinned to. Its default of one per physical core oversubscribed its two CPUs, and that queueing, about 4 ms timeslices, was the 4.5 ms p99 previously reported for fastc on two CPUs. With it fixed, fastc's and axum's p99 match (1.3-1.4 ms and 1.3-1.7 ms on `/typed` over 3 runs). The server needed no change.
- ADR 0080 accepted; L1-L3 proposed, not implemented: a smaller layout for values. Strings get a 24-byte header, arrays a 40-byte one, decoded arrays are allocated once at their final size, and optionals of reference types become a single pointer. Estimated from a memory model that matches the measured live bytes within 1.5%: 785 to 536 bytes per decoded `bench/json` order (Rust: 673).
- Optionals of strings, arrays and maps are stored as the pointer alone, NULL for none (ADR 0080 L4): `bench/json`'s `Order` goes from 72 to 64 bytes, decode allocates 262,144 fewer bytes (17.33 to 17.07 MB), peak live bytes 30.94 to 30.42 MB, peak RSS 35.6 to 35.2 MiB, decode instructions 32.16M to 31.77M. Wall time unchanged within noise. Debug builds panic if a present one would hold NULL. `tests/golden/niche_optionals.fc` matches the previous compiler's output.
- Fixed at the merge with main: a call written into its caller's buffer through an `__into` version (ADR 0078) now passes `mut` arguments (ADR 0073) by address and reads earlier arguments before a later one changes them, as a plain call does; both build their arguments in `Gen::call_args`. Main's `mut_params_order` golden test failed without it. New `tests/golden/mut_writers.fc`, matching main's compiler.
- ADRs 0068-0072 of the website/landing line renumbered 0076-0080, after main's 0068-0070 and the self-hosting 0071-0075.
- Strings have a 24-byte header (ADR 0080 L1): `FcStr` is `{ h, len, ptr }`, and `cap` and `owner` move to a 40-byte `FcStrX` that only views, literals and strings with room use; whether a string is plain follows from where its bytes are. `bench/json`: decode allocates 17.07 to 14.53 MB, peak live bytes 30.42 to 26.79 MB, peak RSS 35.4 to 31.9 MiB (Rust 28.2); encode allocates 7.38 to 7.03 MB. Instructions and wall time unchanged within noise, HTTP `/orders` and `/db` too. New `tests/golden/string_kinds.fc` and runtime `test_string_kinds`.

For detailed decisions see docs/adr/, docs/semantic-optimization-ledger.md and research/RESOURCE-SCORECARD.md.
