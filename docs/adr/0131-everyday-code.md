# ADR 0131: Five ideas for everyday code

- **Status:** Proposed 2026-12-26. Nothing here is implemented: every form
  marked *proposed* is one no compiler accepts. Held with the other new
  features ([roadmap](../roadmap.md)) until the owner takes the hold off,
  idea by idea.
- **Revised** the same day after an outside design review: `else` for a
  shape that doesn't match, the edge cases of each idea, `todo` against
  the build commands that exist, and what counts as success.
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
5. **costs nothing** that the loop written by hand wouldn't.

Most ideas fail this; those are under "Considered and not taken".

## What is already the best of its kind

Kept as it is, and not to be weakened by anything below:

- **Values, not references** (as in Swift): `mut b = a` then `b.push(3)`
  leaves `a` alone. No "who else can see this?", and no borrow checker to
  satisfy in ordinary code, unlike Rust.
- **Failure is in the type and at the call** (`fails`, `?`, `catch`):
  no hidden exceptions, and less to write than Go.
- **Any function is a method** (as in D and Nim): `"a".shout()`.
- **Unused names are errors**, so most misspelled ones are too.

## 1. "This shape, or else leave"

*From Rust's `let else`, Swift's `guard`, Elixir's matching.*

*Proposed:*

```fastc
[command, ...rest] = args else return usage()
Circle(radius) = shape else continue
["Bearer", token] = header.split(" ") else fail Unauthorized
```

The names are used on the lines below, not in a nested block, and nothing
can read them where the shape didn't match. It replaces length checks
before indexing, a `match` with one useful arm, and Python's unpacking
that fails while running.

**`catch` and `else` answer different questions**, so each keeps one
meaning:

| Word | Asks | Example |
| --- | --- | --- |
| `catch` | did this fail, or is it absent? | `user = find(id) catch return` (works today) |
| `else` | is it another shape than the one I wrote? | `Circle(r) = shape else return` |

A value that can do both says both, and neither hides the other:

```fastc
Circle(radius) = load_shape()? else return none
```

Rules:

- The value is evaluated once. The whole shape is tested before anything
  is bound or assigned, so a pattern that doesn't match changes nothing.
- Names follow the rule `(a, b) = pair` has today: a new name is declared,
  a `mut` variable of the same type is assigned, and any other name in
  use is an error. So with `mut radius = 10` above it,
  `Circle(radius) = shape else continue` assigns `radius`.
- `else` starts on the line where the value ends, as `catch` does. A
  handler too long for the line is a block.
- What follows `else` must leave: `return`, `fail`, `break`, `continue`,
  or a block that ends in one. A replacement value isn't allowed; that is
  what `match` is for.
- A pattern that may not match needs an `else`. One that always matches,
  such as a name or `(a, b)`, refuses it, and for a `T?` the help says to
  write `catch`.
- A right side holding its own `catch` or `if … then … else` goes on a
  line before.
- `...rest` is a value like any other, as `xs[1..]` is. The compiler may
  share its storage; no program can tell.

Array patterns work in `match` too, which must cover every length, and
`if let Circle(radius) = shape { … }` does something only when the shape
matches. In a function's parameters and in `for`, only patterns that
always match are allowed: `pairs.map((name, age) => …)` is, and
`for Circle(r) in shapes` stays refused, as today, so no element is
skipped unseen.

## 2. A range is a value

*From Kotlin, Ruby and Ada.*

Ranges exist today in `for`, slices and `match`. *Proposed:*

```fastc
if port in 1..=65535 { … }
squares = (1..=10).map(it * it)
for i in (0..10).reverse() { … }
```

`in` replaces `1 <= port and port <= 65535` and Python's chained
comparison, and says which ends count. `map` and the others run the range
as a loop: no array is made.

In a `match`, a limit with one end is a comparison, as in C#:

```fastc
grade = match score {
    >= 90 => "A"
    >= 70 => "B"
    _ => "C"
}
```

Rules, the first three as `for` behaves today:

- Ranges are made of `int`. Floats stay refused: repeated steps round,
  and the end is hit or missed by luck. A `byte` converts first.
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
- Comparison patterns are for `int` first. An arm that can never run is
  refused. Today that is so for `1` after `1`, but **not for `2..=5`
  after `1..=10`**, which is accepted silently; this closes that too.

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

## 4. Change something deep inside

*From F#'s nested copies, and what Haskell needs lenses for.*

`v.city.zip = 3` already works on a `mut` copy and leaves the original
alone. The expression form stops at one level. *Proposed:*

```fastc
moved = user with (city.zip: 2, city.name: "Male")
# today: user with (city: user.city with (zip: 2, name: "Male"))
```

Rules:

- The changes are separate, not a sequence. The same field twice is
  refused today; `city:` together with `city.zip:` is refused too.
- Values are evaluated in the order written, and all see the original.
- A path goes through records only, not optionals, arrays or maps.
- Every step obeys the rules it would alone: visibility, `sealed`,
  `writable:` and `Secret`. A path can't reach what `with` couldn't.

### 4b. Spread, on its own

A separate slice, since it allocates:

```fastc
all = [0, ...xs, 100]
settings = {...defaults, "port": 8080}
```

- Parts are evaluated in the order written, then copied once.
- In a map, a later entry wins and keeps the key's first place, as
  `m[k] = v` does. The same key *written* twice stays refused.

## 5. Unfinished work the compiler knows about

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

This matters most when an agent writes the code: "finished" becomes
something a tool can answer.

## Methods, not syntax

`min`, `max`, `min_by`, `max_by`, `sum_by`, `group_by`, `zip`, `reverse`,
`unique`, `chunks` and `flat_map` are missing from arrays, and are most of
what a Python programmer notices.

```fastc
revenue = sales.filter(it.approved).sum_by(it.amount)
```

- An empty array's `max` is a `T?`. Of equal ones, `max_by` and `min_by`
  give the first.
- `zip` of different lengths panics instead of dropping the rest.
- `group_by` and `unique` keep the order first met. `chunks(n)` needs `n`
  above zero, and its last chunk may be shorter.
- Sums are checked for overflow, as `sum()` is.
- Steps join into one loop only under RI1's rule: when no program could
  see a difference in effects, order or failures.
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
        >= 1000 => "gold"
        >= 100 => "silver"
        _ => "bronze"
    }
    "{rep}: {total} ({level})"
}
```

No nesting, no value that might be missing, and each way out is on the
line that causes it: `else` for the wrong shape, `catch` for no answer.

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
| `if let … and …` | Rust | idea 1 covers it |
| Open ranges, `90..` | Rust | `>= 90` is known to everyone |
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

| Slice | Breaks programs |
| --- | --- |
| Methods | no |
| 3. Map defaults | no |
| 2. Ranges, comparison patterns | one with an arm that can never run |
| 4. Deep `with` | no |
| 1. Patterns with `else` | no |
| 5. `todo` | one with a function of that name |
| 4b. Spread | no |

The fixes agreed on 2026-12-26 come first. Two of them are needed here:
`in` must read its left side first (idea 2), and `x += f(x)` must mean
`x = x + f(x)` (idea 3).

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
4. **It is simpler than Fastc without it:** fewer lines or less nesting in
   the tasks that use it, and longer in none.

Length against Python is recorded, not a target. A type, a currency or a
rounding mode makes a program longer and better, and a rule that punished
it would aim at the wrong thing.

Each slice follows the [language change contract](../language-change-contract.md),
with a golden for every rule above, refusals included.

## Settled by review

The design stops changing here. What is left is evidence: the reading
test, then one slice at a time.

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

Only people can answer these, in the reading test:

1. Is `Circle(radius) = shape else continue` read as a test, or as an
   assignment? If as an assignment, `let` in front (as `if let` has it)
   is the first alternative to try.
2. Is it clear that `...rest` may be empty?
