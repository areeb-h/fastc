# ADR 0131: Five ideas for everyday code

- **Status:** Proposed 2026-12-26. Nothing here is implemented: every form
  marked *proposed* is one no compiler accepts. Held with the other new
  features ([roadmap](../roadmap.md)) until the owner takes the hold off,
  idea by idea.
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

Most ideas fail this. The last section lists them.

## What is already the best of its kind

Kept as it is, and not to be weakened by anything below:

- **Values, not references** (as in Swift): `mut b = a` then `b.push(3)`
  leaves `a` alone. No "who else can see this?", and no borrow checker to
  satisfy in ordinary code, unlike Rust.
- **Failure is in the type and at the call** (`fails`, `?`, `catch`):
  no hidden exceptions, and less to write than Go.
- **Any function is a method** (as in D and Nim): `"a".shout()`.
- **Unused names are errors**, so most misspelled ones are too.

## 1. One way to say "this shape, or leave"

*From Rust's `let else`, Swift's `guard`, Elixir's matching.*

`catch` already means "or else" for a call that fails and a value that may
be absent. *Proposed:* it means the same for a pattern that may not match.

```fastc
[command, ...rest] = args catch return usage()
Circle(r) = shape catch continue
["Bearer", token] = header.split(" ") catch fail Unauthorized
user = find(id) catch return NotFound        # works today
```

The names are used on the lines below, not in a nested block, and nothing
can read them where the shape didn't match. One word, already known,
replaces `guard`, `let else`, narrowing after a `none` check, length
checks before indexing, and unpacking that fails while running.

The same patterns work wherever a value is named: `match`, `if let`,
`for`, and a function's parameters (`pairs.map((name, age) => …)`).
`...rest` is the sign records already use. The compiler checks that array
patterns in a `match` cover every length. A pattern that may not match,
without a `catch`, is refused.

## 2. A range is a value, and a set

*From Kotlin, Ruby and Ada.*

Ranges exist today in `for` and `match`, and nowhere else. *Proposed:*

```fastc
if port in 1..=65535 { … }
squares = (1..=10).map(it * it)
```

`in` replaces `0 < x and x < 10` and Python's chained comparison, and
says which ends count. `map` and
the others run the range as a loop: no array is made. Counting down is
`.reverse()`, and steps are `.step(n)` with `n` positive, so a wrong sign
can't make a loop that silently never runs.

In a `match`, a limit with one end is written as a comparison, as in C#.
An open range (`90..`) was considered and is harder to read:

```fastc
grade = match score {
    >= 90 => "A"
    >= 70 => "B"
    _ => "C"
}
```

## 3. Start a map entry where it is used

*From Swift's `dictionary[key, default: 0]`.*

*Proposed:*

```fastc
counts[word, default: 0] += 1
groups[sale.region, default: []].push(sale)
totals[sale.region, default: 0] += sale.amount
```

This replaces Python's `defaultdict`, `Counter` and `setdefault`, Java's
`computeIfAbsent` and Rust's `entry` with one form, and any other kind of
collecting works the same way. The default is visible where it matters,
is evaluated only when the key is missing, and finds the key once instead
of twice. Reading a missing key without a default still panics.

## 4. Change something deep inside

*From F#'s nested copies, and what Haskell needs lenses for.*

`v.city.zip = 3` already works on a `mut` copy and leaves the original
alone. The expression form stops at one level. *Proposed:*

```fastc
moved = user with (city.zip: 2, city.name: "Male")
# today: user with (city: user.city with (zip: 2, name: "Male"))
```

`...` builds arrays and maps as it builds records: `[0, ...xs]`,
`{...defaults, "port": 8080}`. The later entry wins, as written.

## 5. Unfinished work the compiler knows about

*From Rust's `todo!` and the typed holes of Haskell and Idris.*

*Proposed:*

```fastc
fn refund(order: Order) -> Receipt fails PaymentError {
    todo("partial refunds")
}
```

It fits any type, so the rest of the program is checked and can run.
`fastc check` lists each one with the type it must have and the names in
scope; reaching one panics with its line; **`fastc build --release`
refuses a program that has any**. Today people write a wrong value to
make the checker quiet, and nothing remembers it. This matters most when
an agent writes the code: "finished" becomes something a tool can answer.

## Methods, not syntax

`min`, `max`, `min_by`, `max_by`, `sum_by`, `group_by`, `zip`, `reverse`,
`unique`, `chunks` and `flat_map` are missing from arrays, and are most of
what a Python programmer notices. They need no design beyond three rules:
an empty array's `max` is a `T?`; `zip` of different lengths panics
instead of dropping the rest; and `group_by` is settled together with
ADR 0064's `group_by` for tables.

## The ideas together

*Proposed* throughout; today this takes a check and an insert for the
group, and an index and a length check for the arguments.

```fastc
fn report(args: [str], sales: [Sale]) -> str {
    [region, ...] = args catch return "usage: report REGION"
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

No nesting, no value that might be missing, and both ways out are on the
line that causes them.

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
| Narrowing by `if x != none` | Kotlin, TypeScript | idea 1, without rules about when it stops |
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
| 1. Patterns with `catch` | no |
| 2. Ranges as values | no |
| 5. `todo` | a program with a function of that name |
| 4. Deep `with`, spread | no |

The four fixes agreed on 2026-12-26 come first, and idea 2 needs one of
them: `in` must read its left side first.

## Exit

- `bench/everyday/` holds 30 tasks chosen before anything is built, each
  in Fastc and Python with equal output checked in the gate.
- **Length,** never at the cost of reading: Fastc's program has no more tokens than Python's in at
  least 24 of 30, imports left out.
- **Mistakes:** each task has three planted mistakes. The compiler
  refuses at least two of the three, and none gives a wrong answer
  silently.
- **Cost:** chains allocate no array between steps.
- **Reading, the first gate:** before a form is built, at least five
  programmers who don't know Fastc are shown it in a short program and say
  what it does. If more than one gets it wrong, it is redesigned. Agents
  may be asked too, but don't count in place of people.
- A slice that moves none of these isn't built. Each follows the
  [language change contract](../language-change-contract.md).

## Open questions

1. `Circle(r) = load() catch …` where `load` can also fail: one handler
   for both, or must the failure be handled first? A handler that names
   its error (`catch e`) has no error to name when only the shape differs.
2. Does `...rest` copy, as `xs[1..]` does, or borrow?
3. `{str: [T]}` groups are never empty, but `max_by` can't know. Is that
   worth a type?
4. Does `catch` read well for a shape that doesn't match, or does `else`
   (`[command, ...rest] = args else return usage()`), as Rust and Swift
   write it? `catch` is one word for every "or else"; `else` may be
   guessed more easily. The reading test decides.
5. Is `default:` right, or would `counts[word] catch 0 += 1` stretch one
   known word instead of adding another?
