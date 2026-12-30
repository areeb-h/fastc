# ADR 0150: `is`, a question about a value's shape

- **Status:** Proposed 2026-12-30. Design only: nothing here is
  implemented, and no program can use it. Planned with the everyday syntax
  of ADR 0131 and 0132.
- **Extends:** patterns (ADR 0055), which stay one language used in two
  places.
- **Keeps:** what ADR 0131 settled. A condition doesn't take values out
  (`if let Circle(r) = …`, `if let … and …`), and a test doesn't change a
  variable's type (`if x != none`).
- The number may change when it lands; other branches add ADRs too.

## The idea

`value is pattern` asks whether the value has that shape, and gives a
`bool`.

*Proposed:*

```fastc
if user.email is none { print("no email yet") }
if order is Paid | Shipped and not late { pack(order) }
late = orders.filter(it is Sent(days: 15..=999))
if reply is not Accepted { retry() }
assert ask("/planets/Pluto") is Lost
```

Read it aloud and it says what it does. `match` stays the way to *act* on
every shape, and to use what a shape holds. `is` only answers yes or no.

## What asks for it

Counted in Fastc's own code (1,130 `.fc` files, unreleased work included) and in one application
(140 files). A script found the places; a person read the application's.

| What people write today | Places |
| --- | --- |
| A `match` whose arms are only `true` and `false` | 24 |
| "Is it missing?" through `match`, `if let _ =` or `.map(_ => true) catch false` | 15 |
| A `match` with one arm that needs no name, and `_ => {}` | 7 |
| One value compared again and again, `k == A or k == B or …` | 247 |
| **To compare:** one shape whose content is then used, and nothing else done | 11 |

An optional isn't compared with `none` (`email == none` is refused), so
the shortest way to ask whether it is missing is a `match` of three lines.

### Real functions, rewritten

Today, then proposed:

```fastc
fn stops(found: Found) -> bool = match found {
    Wrong(w, _, _) => w == Stops
    _ => false
}
fn is_type(k: N) -> bool = k == TName or k == TApplied or k == TSize or k == TArray or k == TOpt or k == TTuple or k == TMap or k == TFn or k == TUnion
fn is_word(c: byte) -> bool = c == '_' or (c >= '0' and c <= '9') or (c >= 'A' and c <= 'Z') or (c >= 'a' and c <= 'z')
```

```fastc
fn stops(found: Found) -> bool = found is Wrong(weight: Stops)
fn is_type(k: N) -> bool = k is TName | TApplied | TSize | TArray | TOpt | TTuple | TMap | TFn | TUnion
fn is_word(c: byte) -> bool = c is 'a'..='z' | 'A'..='Z' | '0'..='9' | '_'
```

The long forms have a mistake waiting in them: `k == A or k == B or j == C`
reads the same at a glance. With `is` the value is written once.

## The rules

1. **What it means.** `v is P` is exactly

   ```fastc
   match v {
       P => true
       _ => false
   }
   ```

   and `v is not P` is `not (v is P)`. Nothing else is defined here, so
   there is nothing else to learn.

2. **The right side is a pattern, the one `match` has.** Shapes with or
   without their fields, by place or by name; `none`; tuples; `_` inside;
   and literals and ranges inside a shape or beside another choice.
   Anything `match` learns, such as the array patterns of ADR 0131, `is`
   learns the same day.

3. **It never names anything.** `order is Sent(days)` is refused. So no
   rule is needed about where such a name lives after `or`, after `not`,
   or below the `if`.

4. **`|` joins shapes, `or` joins questions.** `x is A | B` is one
   question. `not` covers all of it: `x is not A | B` means neither.

5. **It stands where `==` stands.** Tighter than `not`, `and` and `or`,
   looser than arithmetic; not chained. `a + b is …` asks about the sum,
   and `not x is A` equals `x is not A`.

6. **The value is read once and not used up.** Nothing is copied or moved
   for the question, and what it costs is what the `match` costs.

7. **A question with one possible answer is refused**, as an arm that
   can't match is: a shape of another type, every shape of the type, or
   `_` alone.

8. **`is` isn't reserved.** It has its meaning only straight after a
   value on the same line, where a name is an error today. Programs
   with a variable called `is` keep working.

9. **Nothing hidden shows.** A type whose shapes a module keeps to itself
   can't be asked about elsewhere, and a `Secret` can't be matched, as
   with `match`.

### `is` or `==`

| Question | Write | Why |
| --- | --- | --- |
| Are these two values equal? | `a == b` | both sides are values |
| Is it this shape? | `s is Circle` | the right side is a pattern |
| Is it missing? | `email is none` | `== none` stays refused |
| Is it this number or text? | `n == 3`, `name == "Ada"` | `n is 3` is refused: one way to say it |
| Is it one of these? | `c is ' ' \| '\t'` | written once, known when compiling |
| Is it one of the values in a list? | `c in allowed` | the list is a value |
| Is it in a range? | `n in 1..=9` (ADR 0131) | `n is 1..=9` alone is refused |

For a shape that holds nothing, `s == Dot` and `s is Dot` both work and
agree. `==` can't be refused there, since over a thousand places use it
and equality is a fair question. The guide teaches `is` for a shape
written in the code. It is also the one that lives on: give `Dot` a field
later, and `s is Dot` still says what it said, where `s == Dot` stops
compiling.

## When a new shape is added

`match` without `_` stops compiling until the new shape is handled.
`is` doesn't: it goes on answering no. That is right for "is it paid?"
and wrong for "what do we do now?". So the guide says:

> Ask with `is` when only one answer matters. Use `match` when each shape
> needs its own.

`_ => false` has the same silence today, so nothing safe is lost. Two or
more `is` on the same value in an `if … else if …` chain are the sign of
a `match`; the guide shows that example.

## Why it doesn't take the value out

`if s is Circle(r) and r > 10` is what Rust's let chains, C#, Java and
Kotlin's smart casts are for, and it was the first idea here. Counting
changed it.

- Eight places in the application take a value out only to test it. Six
  need no name, because the test fits inside the pattern:
  `Wrong(weight: Stops)`, `SaveFile("app.env", _)`,
  `Signalled(1 | 2 | 15)`, `AsAdministrator(inside: true)` twice, and
  `Wrong(weight: Warns)`. Written as `match` arms, all of these compile
  and answer correctly today. Two compare with something known only while
  running, and stay a `match` of three lines.
- Eleven places use the content and do nothing otherwise. `match` serves
  them, with one spare line, `_ => {}`.
- The names bring the hard questions: what is `r` in
  `s is Circle(r) or late`, or below the `if`? Each language answers
  differently, and its readers have to know the answer.
- For an optional, `if let x = opt` and `x = opt catch return` do it now.

Nothing here closes the door. A name after `is` is an error with its own
message, so a later ADR can give it a meaning without changing any
program. It needs a count that `match` serves badly, not a wish.

## What the compiler says

| Written | Message | Help |
| --- | --- | --- |
| `a is b` | `is` asks about a shape, and `b` is a name | to compare two values, write `a == b` |
| `s is Circle(r)` | `is` only answers yes or no, so `r` has no use here | write `s is Circle`, or `match s { Circle(r) => … }` to use `r` |
| `n is 3` | `is` asks about a shape, and 3 is a value | write `n == 3` |
| `n is 1..=9` | this asks for a range, not a shape | write `n in 1..=9` |
| `ok is true` | `ok` is already yes or no | write `ok`, or `not ok` |
| `x is A or B` | `B` isn't a yes or no | to ask for either shape, write `x is A \| B` |
| `x is not A or x is not B` | this is always true | for neither, write `x is not A \| B` |
| `s is Circle \| Dot`, every shape | this is always true | the shapes of `Shape` are `Circle` and `Dot` |
| `s is Star`, of another type | `Star` is a shape of `Other`, but this is a `Shape` | the shapes of `Shape` are … |
| `email == none` | an optional isn't compared with `none` | write `email is none` |
| `code is BUSY`, a constant | `BUSY` is a value, not a shape | write `code == BUSY`, or `code in [BUSY, LOCKED]` |

Each help is a line that compiles as it stands, so an editor or an agent
can apply it. `is_some`, `is_none`, `isinstance` and `instanceof`, which
people and models bring along, are answered with `is` too.

A failed assertion shows what the value was:

```
assert reply is Accepted
  value: Refused(why: "closed")
```

## What others learned

- **C#** lets `not` take only the first shape: `x is not A or B` means
  `(x is not A) or B`. It is a known trap, with
  [its own warning](https://jetbrains.com/help/rider/PatternIsRedundant.html)
  in tools. Rule 4 and the message for it are the answer.
- **Rust** has a [proposal for `is`](https://github.com/rust-lang/rfcs/pull/3573)
  that also names values. One objection there is that `if let` would then
  have a second spelling. Rule 3 avoids that.
- **Python** uses `is` for "the same object", a different question that
  surprises beginners. Here a name on the right is refused, so the two
  can't be confused quietly.
- **Swift** needs `if case .circle = s`, which puts the shape before the
  value and `=` where nothing is assigned. Reading order decided against
  it.

## Considered and not taken

| Idea | Why not |
| --- | --- |
| `s.is_circle()`, made by the compiler | functions nobody wrote, one for each shape, and none for `A \| B` |
| `s == Circle` for a shape with fields | a value would equal a kind; `==` would mean two things |
| `email == none` | `is none` says it, and `==` keeps comparing values only |
| `matches(s, Circle)` | looks like a call, yet its argument isn't a value |
| `s in Circle` | a shape isn't a collection |
| `isnt` | one more word for `is not` |
| Constants as patterns, `code is BUSY \| LOCKED` | they would have to work in `match` too; its own decision |
| Changing `x`'s type after `x is not none` | rules about when it stops; settled in ADR 0131 |
| A warning on `match` with only `true` and `false` | it isn't a mistake; the guide and recipes show the short form |

## ADR 0131's six conditions

1. *Extends something:* the patterns of `match`, unchanged.
2. *Replaces two features:* generated `is_…` functions, null comparison
   and type tests are three in other languages.
3. *One meaning:* rule 1 is all of it.
4. *Makes a mistake impossible:* repeated comparisons that name the wrong
   variable, and questions with only one answer.
5. *Costs nothing:* it becomes the `match` it stands for.
6. *Needed by code that exists:* the count above.

## How it would be built

1. **Parser.** After an operand on the same line, the name `is`, then an
   optional `not`, then a pattern. One new node keeps the source for
   messages, `fmt` and `symbols`.
2. **Checker.** Check the pattern as an arm of `match`, refuse names, then
   lower to the two-arm `match`. Later stages see nothing new: ownership,
   suspension, loops run as one, secrets and C output need no change.
3. **`fmt`.** Written as it is; a long list of shapes breaks before `|`,
   as in an arm.
4. **Everything around it**, by the
   [language change contract](../language-change-contract.md): the
   self-hosted lexer, parser, `fmt` and checker; the editor's grammar;
   the cheatsheet, quickstart, recipes and capabilities (Experimental at
   first); the language reference; views, where `if` takes the same
   conditions. SQL blocks are not affected: SQL's own `IS NULL` stays SQL.

Tests that must exist: every line of the message table, with its help
applied and compiled; each pattern kind through `is` and through `match`
giving the same answer, for random values; `not`, `and`, `or`, `+` and
`==` on either side; a value with an effect, run once; a value used after
the question; variables, fields, functions and named arguments called
`is`; a question inside a string's `{…}`, a lambda with `it`, a guard, a
view and a task that waits; and unchanged C for every program that
doesn't use it.

## Exit

- The message table and tests above pass, and the ports agree.
- The 46 places in the first three rows of the count are rewritten where
  `is` reads better, and the full gate passes. The rewrite is measured:
  no program gets slower or larger.
- Three people who don't know the language, and three AI models given
  only the cheatsheet, say what ten lines with `is` do, `x is not A | B`
  among them. If that one is misread by more than one of the six, it
  becomes `x is not (A | B)`, with brackets required.

## Still open

1. **Errors of several types.** For `fails IoError | BadInput`, where
   `IoError` has shapes of its own, `e is IoError` reads best. `match`
   writes that arm `_: IoError`. Proposed: accept the bare type name in
   both, so that patterns stay one language.
2. **`x is not A | B` without brackets**, decided by the reading test.
