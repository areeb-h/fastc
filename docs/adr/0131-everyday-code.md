# ADR 0131: Four ideas for everyday code, and one to prove

- **Status:** Proposed 2026-12-26. Nothing here is implemented: every form
  marked *proposed* is one no compiler accepts. Held with the other new
  features ([roadmap](../roadmap.md)) until the owner takes the hold off,
  idea by idea.
- **Revised** the same day: after two outside design reviews (`else` for a
  shape that doesn't match, a rule for each edge case), then against the
  Fastc code in this repository, by counting and then by rewriting real
  functions, which removed four forms and corrected two rules.
- **Builds on:** ADR 0055 (patterns, `with`), ADR 0040 (`catch`),
  ADR 0013 (maps), ADR 0060 (`...` in records), ADR 0067 RI1 (pipelines
  run as one loop), ADR 0128 (contracts, proposed).

## The rule for taking anything

Every language has something good, and a language made of all of it is
bad. So nothing is taken as a feature.

**Reading comes first.** Code is read far more often than written, by
people who didn't write it, and more and more of it is written by agents
for people to check. A programmer who doesn't know Fastc should be able to
say what a line does. Where shorter and clearer disagree, clearer wins:

- words over signs, unless every programmer knows the sign (`>=`, `+=`);
- names over positions: `(rep, total) => total`, not `it.1`;
- one step on a line, in the order it happens;
- the way out of a function (`return`, `fail`, `?`) is always visible.

A form is added only if it reads that way, and it also:

1. **extends something Fastc already has**, instead of standing beside it;
2. **replaces at least two features** other languages need for the same
   work, or removes a "not yet" people run into;
3. **has one meaning**, wherever it is written;
4. **makes a mistake impossible or refused**, not only code shorter;
5. **costs nothing** that the loop written by hand wouldn't;
6. **is needed by code that exists**, counted, not imagined.

Most ideas fail this; those are under "Considered and not taken".

## What existing code needs

Counted by pattern matching over the 292 Fastc files (40,653 lines) of the
compiler ports, std and examples, leaving out goldens, benchmarks and
copies of old documentation. The counts are approximate. Their authors
know what Fastc has and write around what it lacks, so a low count is weak
evidence and a high one strong.

| Need | Found | So |
| --- | --- | --- |
| Is it between two values? | 127 tests in 30 files, on whole numbers and on bytes | idea 2 |
| Count down with `while` | about 30 loops in 14 files | idea 2 |
| Start an array from others (`mut x = [a]`, then `append`) | about 41 | idea 4 |
| Check a length, leave, then index | 26 in 13 files | idea 1 |
| A `match` with one useful arm that binds a name, the rest leaving | none; 7 looked like it, and reading them showed otherwise | variants with `else` dropped |
| Start a map entry if it is missing | 10 in 9 examples and guides; 4 more in one port, where it wouldn't help | idea 3 |
| Loop over indexes | 104 in 20 files; some need `zip` or `reverse` | methods |
| A comparison as a `match` arm (`n if n > 5`) | 2 | dropped |
| `with` inside `with` | 1, and a path wouldn't help it | dropped |
| `map(…).sum()` | 16, already one line and one loop | `sum_by` dropped |

## What is already the best of its kind

Kept as it is, and not to be weakened by anything below:

- **Values, not references** (as in Swift): `mut b = a` then `b.push(3)`
  leaves `a` alone. No "who else can see this?", and no borrow checker to
  satisfy in ordinary code, unlike Rust.
- **Failure is in the type and at the call** (`fails`, `?`, `catch`):
  no hidden exceptions, and less to write than Go.
- **Any function is a method** (as in D and Nim): `"a".shout()`.
- **Unused names are errors**, so most misspelled ones are too.

## 1. Take an array apart, or leave

*From Rust's `let else`, Swift's `guard`, Elixir's matching.*

*Proposed:*

```fastc
[command, ...rest] = args else return usage()
[level, service, ms] = line.words() else fail BadLine(line)
["Bearer", token] = header.split(" ") else fail Unauthorized
```

From `std/auth.fc`, today and as it would be:

```fastc
f = hash.split("$")
if f.count() != 6 or f[0] != "" or f[1] != "argon2id" or f[2] != "v=19" {
    return none
}
# … then f[3], f[4] and f[5]
```

```fastc
["", "argon2id", "v=19", settings, salt, tag] = hash.split("$") else return none
```

The names are used on the lines below, not in a nested block, and nothing
can read them where the shape didn't match. It replaces length checks
before indexing, and Python's unpacking that fails while running.

**`catch` and `else` answer different questions**, so each keeps one
meaning:

| Word | Asks | Example |
| --- | --- | --- |
| `catch` | did this fail, or is it absent? | `user = find(id) catch return` (works today) |
| `else` | is it another shape than the one I wrote? | `[a, b] = parts else return` |

A value that can do both says both, and neither hides the other:

```fastc
[name, port] = read_fields()? else return none
```

Rules:

- The value is evaluated once. The whole shape is tested before anything
  is bound or assigned, so a pattern that doesn't match changes nothing.
- Names follow the rule `(a, b) = pair` has today: a new name is declared,
  a `mut` variable of the same type is assigned, and any other name in
  use is an error.
- An entry is a name, `_`, a literal, a tuple of these, or one `...`,
  named or not, at any place.
- `else` starts on the line where the value ends, as `catch` does. A
  handler too long for the line is a block.
- What follows `else` must leave: `return`, `fail`, `break`, `continue`,
  or a block that ends in one. `else {` always starts a block. A
  replacement value isn't allowed; that is what `match` is for.
- An array pattern needs its `else`. One that always matches, such as a
  name or `(a, b)`, refuses it, and for a `T?` the help says to write
  `catch`. For a variant, `Circle(r) = shape` stays refused with the help
  it has: use `match`.
- A right side holding its own `catch` or `if … then … else` goes on a
  line before.
- `x = if c then a else b` and `Point(x, y) = if c then a else b` keep
  their meaning: that `else` belongs to the `if`.
- `...rest` is a value like any other, as `xs[1..]` is. The compiler may
  share its storage; no program can tell.

Array patterns work in `match` too, which must cover every length:

```fastc
match import_path {
    ["std", name] => "std/{name}.fc"
    ["std", ...] => fail BadStdImport
    _ => "{folder}/{import_path.join("/")}.fc"
}
```

In a function's parameters and in `for`, only patterns that always match
are allowed: `pairs.map((name, age) => …)` is, and `for [a, b] in rows` is
not, so no element is skipped unseen.

## 2. A range is an expression

*From Kotlin, Ruby and Ada.*

Ranges exist today in `for`, slices and `match`. *Proposed:*

```fastc
if c in '0'..='9' { … }                       # c >= '0' and c <= '9'
if size not in 1..=64 { … }                   # size < 1 or size > 64
for i in (0..n).reverse() { … }               # from n - 1 down to 0
squares = (1..=10).map(it * it)
```

The value tested is written once, and which ends count is visible. The
long form is easy to get wrong: `and` for `or`, `<` for `<=`, or a
different name on each side, and all of those compile. `map` and the
others run the range as a loop: no array is made.

Rules, those for `for` and `match` as they behave today:

- `in` accepts what a range in `match` accepts: an `int`, or a `byte`
  against bounds that fit one (`'0'..='9'`). It is the same two
  comparisons, so the optimizations that recognize them still apply.
- A loop or a pipeline over a range gives `int`s. Floats stay refused:
  repeated steps round, and the end is hit or missed by luck.
- A range whose start is past its end is empty.
- `..=` reaches the largest `int` without overflowing.
- `count()` that doesn't fit an `int` panics, as other arithmetic does.
- `.step(n)` needs `n` above zero, and panics otherwise. Counting down is
  `.reverse()`, so a wrong sign can't make a loop that never runs.
- Each method works on what is before it, as on an array. Of `1..=10`,
  `.step(2).reverse()` gives 9, 7, 5, 3, 1 and `.reverse().step(2)` gives
  10, 8, 6, 4, 2.
- `in` asks whether the range *gives* that value, as it does for an
  array: `4 in (1..=10).step(2)` is false.
- **A range is not a value of a type a program can name.** It can be
  tested with `in`, looped over, sent through methods and given a name in
  the same function. It can't be a field, a parameter, an element or a
  result until it has a type, which is a later decision.

## 3. Start a map entry where it is changed

*From Swift's `dictionary[key, default: 0]`.*

*Proposed:*

```fastc
counts[word, default: 0] += 1
groups[sale.region, default: []].push(sale)
totals[sale.region, default: 0] += sale.amount
```

This replaces Python's `defaultdict`, `Counter` and `setdefault`, Java's
`computeIfAbsent` and Rust's `entry` with one form, and any other kind of
collecting works the same way.

Rules:

- **It is written only where the entry is changed.** Reading keeps the
  form it has, `counts.get(word) catch 0`. So nobody has to ask whether a
  read inserts: `n = counts[word, default: 0]` is refused, with that help.
- The order is as written: key, then the default if the key is missing,
  then the rest of the line.
- **The entry is written last.** If the rest of the line fails, this line
  adds no entry. That is all it promises: what a called function already
  changed stays changed, as everywhere in Fastc. Nothing is rolled back.
- `+=` here means what it means on any variable: `x += f(x)` is
  `x = x + f(x)`. The entry's value (or the default) is read first, then
  the rest of the line, so a function that changes the same entry doesn't
  change what is added to. (Today `+=` on every variable reads after the
  right side; that is corrected first, by decision of 2026-12-26.)
- If the rest of the line may change the map, the key is looked up again
  to store; otherwise once. Nothing holds a place inside the map
  meanwhile.
- `counts[word] += 1` on a missing key still panics.

## 4. Build a value from others

*From JavaScript and Python; Fastc's records have it already.*

*Proposed:* `...` in an array or a map means what it means in a record.

```fastc
all = [first, ...middle, last]
settings = {...defaults, "port": 8080}
```

Today this takes a `mut` variable and an `append` for each part, and a
reader must look further to see whether anything else changes it.

- Parts are evaluated in the order written, then copied once into storage
  of the right size.
- In a map, a later entry wins and keeps the key's first place, as
  `m[k] = v` does. The same key *written* twice stays refused.

## To prove: unfinished work the compiler knows about

*From Rust's `todo!` and the typed holes of Haskell and Idris.*

*Proposed:*

```fastc
fn refund(order: Order) -> Receipt fails PaymentError {
    todo("partial refunds")
}
```

`todo` is known to the compiler, not a library function. It never makes
up a value: it ends the function, so it fits where any type is expected.
Today people write a wrong value to quiet the checker, and nothing
remembers it.

| Command | What it does |
| --- | --- |
| `fastc check` | passes, and lists each one: its place, message and the type it stands for |
| `fastc check --json-v1` | the same as `unfinished`, apart from errors |
| `fastc run`, `fastc test` | work; reaching one panics with its message and line |
| `fastc build` | **refuses**, listing them |
| `fastc build --debug` | builds |

The plain `fastc build` refuses, so nobody ships one by forgetting a
flag. All of the project's own code counts, functions nobody calls
included. An imported package with one is refused too, naming the package.

This should matter most when an agent writes the code: "finished" becomes
something a tool can answer. But this repository is finished code and has
no example to count, so the need is **not shown yet**. It is built only if
a trial shows it: the same tasks given to agents with and without `todo`,
counting made-up values left behind.

## Methods, not syntax

`min`, `max`, `min_by`, `max_by`, `group_by`, `zip`, `reverse`,
`unique`, `chunks` and `flat_map` are missing from arrays, and are most of
what a Python programmer notices.

```fastc
best = sales.filter(it.approved).max_by(it.amount)
```

- An empty array's `max` is a `T?`. Of equal ones, `max_by` and `min_by`
  give the first.
- `zip` of different lengths panics instead of dropping the rest.
- `group_by` and `unique` keep the order first met. `chunks(n)` needs `n`
  above zero, and its last chunk may be shorter.
- Steps join into one loop only under RI1's rule: when no program could
  see a difference in effects, order or failures.
- A `for` over `xs.reverse()` or `xs.zip(ys)` makes no array. Most loops
  that count down today only want the elements backwards.
- `group_by` is settled together with ADR 0064's `group_by` for tables.

## The ideas together

*Proposed* throughout; today this takes a check and an insert for the
group, and an index and a length check for the arguments.

```fastc
fn report(args: [str], sales: [Sale]) -> str {
    [region, ...] = args else return "usage: report REGION"
    mut by_rep: {str: int} = {}
    for s in sales.filter(it.region == region) {
        by_rep[s.rep, default: 0] += s.amount
    }
    best = by_rep.pairs().max_by((rep, total) => total)
    (rep, total) = best catch return "no sales in {region}"
    level = match total {
        n if n >= 1000 => "gold"
        100..1000 => "silver"
        _ => "bronze"
    }
    "{rep}: {total} ({level})"
}
```

No nesting, no value that might be missing, and each way out is on the
line that causes it: `else` for the wrong shape, `catch` for no answer.

## Real functions, rewritten

Twelve places from the counts above, rewritten on paper. Nothing was
compiled, since the forms don't exist.

| Place | With the new forms | Better? |
| --- | --- | --- |
| `std/auth.fc` `phc` | array pattern: 4 lines to 1, no `f[3]` to `f[5]` | yes |
| `examples/tour/logs/parse.fc` `parse` | array pattern: 4 lines to 1, no `parts[2]` before `parts[0]` | yes |
| `compiler/loader_dump.fc` `main` | `[command, ...rest] = words else continue`: 4 lines to 1 | yes |
| `compiler/symbols_dump.fc`, import paths | `match` on `["std", name]`: nested `if`s to three arms | yes |
| `std/http.fc` `local_path` | `match` on `['/', '/', ...]` and `['/', ...]`: the rule reads as its comment does | yes |
| `compiler/check/bodies.fc` `useful_vec` | `[kid_of(b, hn, i), ...q[1..]]`: 2 lines to 1, no `mut` | yes |
| `compiler/check/decls.fc`, joining forms | `[...a.ps, ...b.ps]`: 3 lines to 1, no `mut` | yes |
| `compiler/check/frame_graph.fc` | `j not in 0..n` | yes, a little |
| `compiler/check/bodies.fc` `lookup` | two `while` loops to `for id in scope.reverse()`: 4 lines and both counters gone | yes |
| `compiler/syntax/modules.fc` `std_name` | already clear | no |
| `compiler/syntax/symbols.fc`, overloads | it must also know whether the entry was new, which `default:` doesn't say | no |
| `std/json.fc` `space` | the `match` moves on or leaves, and binds nothing | no |

Two rules came from this: `else {` is always a block, and a loop over
`reverse()` makes no array.

## Where the deeper lead is

Short code is the smaller prize. Two proposals already written go where
Python, Go and Swift don't, and this ADR shouldn't delay them:

- **ADR 0128, contracts** (from Ada and Dafny): `requires amount > 0`,
  proved when compiling where possible, checked when running otherwise.
  Idea 2 feeds it: `requires port in 1..=65535`.
- **ADR 0129, every check accounted for:** a program can show which of its
  run-time checks were removed, and why that is sound.

## Considered and not taken

| Idea | From | Why not |
| --- | --- | --- |
| Comprehensions | Python, Haskell | a second way to write `filter` and `map` |
| Chained comparison `0 < x < 10` | Python | idea 2 says it better |
| Comparison patterns, `>= 90 => …` | C# | `n if n >= 90 => …` works, and code hardly uses it |
| Paths in `with`, `(city.zip: 2)` | F# | one use in 292 files, not helped; `v.city.zip = 2` on a `mut` copy works |
| `sum_by` | Kotlin | `map(…).sum()` is as short and already one loop |
| `Circle(r) = shape else …`, `if let Circle(r) = …` | Rust, Swift | no place here needs it, it was the form reviewers found hardest to read, and `match` does it |
| `if let … and …` | Rust | `match`, or two lines |
| Open ranges, `90..` | Rust | hard to read; a guard is clear |
| Tuples with field names | C#, Swift | a one-line `type` does it, with a name |
| `count_by`, `defaultdict`, `Counter` | Python | idea 3 is one line for each |
| Named loops for `break` | Java, Go | a function and `return` read better |
| Narrowing by `if x != none` | Kotlin, TypeScript | `user = find(id) catch return` does it today, without rules about when it stops |
| A pipe operator | F#, Elixir | `x.f().g()` is one already |
| Macros, compile-time code | Rust, Zig | what a line means would depend on code elsewhere |
| Operator overloading by any type | C++, Scala | hides cost and meaning |
| Lifetimes in ordinary code | Rust | values make them unneeded |
| Exceptions, truthiness, `null` | many | each hides a failure |

## Order

| Slice | Why there | Breaks programs |
| --- | --- | --- |
| 2. Ranges with `in` | the most needed, by far | no |
| Methods | most of what a newcomer misses | no |
| 3. Map defaults | small; every program that counts or groups | no |
| 1. Patterns with `else` | safest gain, most work | no |
| 4. Spread | shorter, not safer | no |
| `todo` | only after its trial | one with a function of that name |

The fixes of [ADR 0133](0133-consistency-fixes.md) come first. Two of them
are needed here: `in` must read its left side first (idea 2), and
`x += f(x)` must mean `x = x + f(x)` (idea 3).

## Exit

A form ships when all four hold, each with its evidence recorded here:

1. **People read it right.** Before it is built, at least five programmers
   who don't know Fastc see it in a short program and say what it does. If
   more than one gets it wrong, it is redesigned. Agents may be asked too,
   but don't count in place of people.
2. **It catches mistakes.** `bench/everyday/` holds 30 tasks chosen before
   anything is built, in Fastc and Python, with equal output checked in
   the gate. Each has three planted mistakes. The compiler refuses at
   least two, and none gives a wrong answer silently.
3. **It costs nothing.** Speed and allocations equal the loop written by
   hand, within the noise of the measurement.
4. **It is simpler than Fastc without it:** the places counted above are
   rewritten with it, and the result is shorter or less nested. If most of
   them aren't better, it isn't kept.

Length against Python is recorded, not a target. A type, a currency or a
rounding mode makes a program longer and better, and a rule that punished
it would aim at the wrong thing.

Each slice follows the [language change contract](../language-change-contract.md),
with a golden for every rule above, refusals included.

## Settled by review

What is left for each is evidence: the reading test, then one slice at a
time.

| Question | Answer |
| --- | --- |
| `catch` or `else` for a shape? | `else`; `catch` keeps failure and absence |
| One handler for failing and not matching? | No, one word for each |
| Does `...rest` copy or borrow? | It is a value; storage is the compiler's business |
| A type for groups that are never empty? | No, a new concept for one case |
| Does a pattern declare or assign? | As `(a, b) = pair` does today |
| Does a failed line undo what its calls did? | No; only its own entry isn't written |
| `default:` or `catch 0`? | `default:`, and only where the entry is changed |

## Still open

Only people can answer these, in the [reading test](../research/everyday-code-reading-test.md):

1. Is `[a, b] = parts else return` read as "exactly two", or as "at least
   two"?
2. Is it clear that `...rest` may be empty?
3. Is it clear that `counts[word, default: 0] += 1` stores the entry?
