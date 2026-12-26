# ADR 0133: Four consistency fixes

- **Status:** Accepted 2026-12-26, its rules settled after review the same
  day. Implemented 2026-12-26. Section 4 was widened the
  same day at the owner's request: any expression giving a function can be
  called, `make(1)(2)` included.
- **Would revise:** the evaluation order in the
  [language spec](../language-spec.md); ADR 0120 section 3 (`+=`);
  `docs/design.md` ("`x == none` is a compile error"); ADR 0008 (what can
  be a function value).
- These aren't slips. Each behaviour was decided and written down. They
  are changed because they surprise a reader, which now comes first
  (ADR 0131).

## 1. `in` reads its left side first

**Today** `a() in b()` runs `b`, then `a`, since it is defined as
`b().contains(a())`. Every other operator runs left to right.

**Rule.** `x in c` and `x not in c` evaluate `x`, then `c`, each once, for
arrays, strings and maps, and for a type with a `contains` of its own.
`c.contains(x)` keeps its order, as `c` is
written first there. If `x` fails or panics, `c` doesn't run.

If evaluating `c` changes a variable `x` was read from, `x` keeps the
value it had, as an earlier argument does.

**What it could break.** A program where both sides have effects. In this
repository: one line, in the golden that pins today's order.

## 2. `x += f(x)` means `x = x + f(x)`

**Today** the right side runs first and `x` is read after it. With `f`
adding 10 to a `mut` parameter and returning 2, and `x` at 10:

| | Today | With the rule |
| --- | --- | --- |
| `x = x + f(x)` | 12 | 12 |
| `x += f(x)` | 22 | 12 |
| `x -= f(x)` | 18 | 8 |
| `x *= f(x)` | 40 | 20 |

**Rule,** for every compound operator and target: a variable, a field, an
element, a map entry, and a type with its own operator.

1. Evaluate the target's indices and keys, once, left to right.
2. Read the old value. A missing key or an index out of bounds panics
   here, before the right side runs. Today it runs first.
3. Evaluate the right side. If it fails or panics, nothing is stored.
4. Calculate, with the usual checks.
5. Find the place again and store, exactly as plain `=` would:
   - **map:** if the right side removed the key, it is added again with
     the result, at the end. `m[k] = m[k] + f(m)` does this today, while
     `m[k] += f(m)` panics;
   - **array:** if the right side made the array too short, this panics
     with the usual out-of-bounds message.

No pointer into an array or a map is kept across step 3 when the right
side can change a variable. Plain `=` and `.push` don't read an old value, so they keep their order.

**Cost.** None where the right side can't change a variable, which is
nearly always: the place is found once, as before, only earlier. Where it
can, the old value is held during step 3 and the place is found twice, so
a large value with its own operator may be copied.

**What it could break.** Programs whose right side changes the target, and
those that count on the right side running before a missing key panics. Of
834 compound assignments here, two could notice, both in goldens.

## 3. An optional can be compared with `none`

**Today** `x == none` is refused, although `a == b` works for two
optionals and gives true when both are `none`. A help text for `assert …
fails` even suggests `assert x == none`, which is then refused.

**Rule.** `x == none`, `x != none` and the same with `none` first are a
`bool`, when `x` is a `T?`.

- They ask only whether a value is there. So they work for every `T?`,
  also where `T` has no `==`, such as a record holding a function.
- `x` that isn't optional is refused: "this is never `none`: it is int".
  `none == none` and `x < none` are refused too.
- **Nothing is narrowed.** After `if x != none`, `x` is still a `T?`. When
  the body then uses `x` as a `T`, the help says `if let v = x { … }`.
- `assert x == none` shows the value it found. One made from a `Secret`,
  or that can't be shown or logged, is named by its type instead.
- `x == 3` for an `int?` stays refused: a missing value there is easy to
  overlook.

**Why the old reason no longer holds.** The refusal was meant to lead
people to `if let` and `catch`, which give the value. That is right when
the value is wanted. When only the question is asked, in a condition or a
test, there is nothing to unwrap.

**What it could break.** Nothing: it was refused.

## 4. A function from a module is a value

**Today** `xs.map(triple)` works for a function in the same file, and
`xs.map(shapes.area)` is refused: "can't be a function value yet".

**Rule.** `module.name` is a value wherever `name` would be, std included.
What is refused for a local function stays refused, with its own help: a
generic one, one that changes a `mut` parameter, and one that can fail
where that isn't accepted.

**And calling the value of any expression that gives a function:**
`ops["add"](2, 3)`, `fs[0](x)`, `pair.0(x)` and `multiplier(10)(5)`. The
function is found first, then the arguments run left to right, then it is
called; arguments that change the collection don't change which function
that is. They go by position. The `(` must be on the same line.

`fs[i](x)` reads like a call with a type argument, `first[int](x)`. The
parser can't tell, so the checker does, by what `fs` is: a function
declared with `fn` takes a type, anything else is indexed.

This section first kept `make(1)(2)` refused, since a name between the two
calls says what the first one gave. A reader who knows what a function
value is knows what it means, though, and a refusal here has to be learned.

**Found on the way.** Calling a function held in a field of an `opaque`
type from outside its module was accepted; reading that field is refused
there, so the call now is too. And an optional function is written
`(fn(int) -> int)?` in messages, not `fn(int) -> int?`, which is a
function giving an optional.

**Need.** Small: one lambda in the code here exists only to work around
it. It is done because the refusal has no reason a reader could guess.

**What it could break.** Nothing: it was refused.

## Withdrawn: a warning when `/` loses precision

`9007199254740993 / 1` gives `9007199254740992.0`, and a warning was
agreed for it. Looking closer, it shouldn't be built:

- **Fastc has no warnings.** Code is right or refused, so nobody learns to
  scroll past them. One warning would start that.
- **Refusing it instead would catch almost nothing:** only numbers above
  2^53 written in the source, and no program here divides one.
- **The type already says it.** `/` always gives a `float`, and using it
  as an `int` is refused with the help "for integer division, use `//`".

What is missing is the explanation: the guide's part on numbers should say
which division promises what:

| Written | Gives |
| --- | --- |
| `a / b` | a `float`, so possibly rounded; whole numbers above 2^53 may already be rounded before dividing |
| `a // b` | the exact whole quotient, Euclidean as `%` is (ADR 0009): `-7 // 2` is `-4`, `7 // -2` is `-3` |
| `d.div(3, scale: 2, mode: HalfEven)` | a `decimal`, rounded as written |

## Also fixed with these

A `match` refuses a second arm `1`, but accepts `2..=5` after `1..=10`,
which can never run. Ranges get the check that literals have, and the
message they have: "this arm can never match", also inside a tuple or a
variant, and where several arms together cover the range. This can refuse an existing
program, one with a dead arm.

## Order and evidence

| Step | Can change a program's result |
| --- | --- |
| 3. `== none` | no |
| 1. `in` | yes, rarely |
| 2. `+=` | yes, rarely |
| Dead range arms | no, but can refuse it |
| 4. Function values | no |

Each comes with goldens for its rule and its refusals, in debug and
release, on GCC and Clang; for 1 and 2 also with a right side that
suspends, that fails, that shrinks the array and that removes the key. The
Fastc ports change in the same batch, and the spec, ADR 0120 and the
design document are corrected with them. The release notes list the two
that can change a result first.
