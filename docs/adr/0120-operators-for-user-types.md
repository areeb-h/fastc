# ADR 0120: Operators for user types

- **Status:** Accepted 2026-12-19; implemented (experimental).
- **Date:** 2026-12-19
- **Builds on:** ADR 0058 (generics and interfaces), ADR 0119 (interfaces
  and generic functions at Preview), ADR 0055 section 4 (methods from a
  type's module), ADR 0113 (the module contract), ADR 0065 (levels).
- **Supersedes in part:** `docs/design.md` section 1, which listed
  "operator overloading" among the non-goals of v1; see "Scope" below for
  what is and isn't added.

## Context

A user writing quantum and bioinformatics code asked for arithmetic on
their own types: complex amplitudes, vectors, matrices modulo a prime.
Today a record has value semantics and fieldwise `==` and `!=`, but
`a + b` on two records is refused ("`+` doesn't work on Complex and
Complex"), so a complex kernel is written either with calls,
`add(mul(z, z), c)`, or by hand on the fields, `(zre * zre - zim * zim +
cre, …)`. Both obscure the formula, and the second repeats it at every
use. Generic numeric code can't be written at all: a type parameter has
no `+`, so `fn sum[T](xs: [T], zero: T) -> T` can't add, for ints or
for complex numbers.

Interfaces became Preview in ADR 0119 so that this could build on them:
a constraint names functions a type must have, satisfied by functions of
those names in the type's module, with no `impl`.

### What exists now (checked at `0d13c32f`)

- `==` and `!=` on records and sum types compare field by field (and
  variant, then fields), recursively; types holding functions or handles,
  or written `without(Eq)`, are refused. `Hash` and map keys use the
  same equality.
- `<`, `<=`, `>`, `>=` order ints, floats, strs, tuples of them and
  std.uuid's `Uuid`; no other record is ordered.
- Arithmetic is defined on the builtin numbers only, two operands of one
  type (an `int` and a `float` don't mix); integer `+ - *` panic on
  overflow; `/` on two ints gives a float, `//` and `%` are Euclidean.
- Interfaces (ADR 0058 section 4b): `interface Shape { fn area(self) ->
  float }`; a type satisfies one when a function of each name takes it
  first with the listed parameters and result, in the type's module
  (exported) or the interface's; a satisfying function can't be generic;
  each generic copy calls the satisfying function directly.

### Prior art

- **Rust** (`std::ops::Add<Rhs = Self>` with `type Output`): operators
  are traits, the right operand and result types may differ, and impls
  are restricted by the orphan rule. Mixed `Matrix * Vector` and
  `f64 * Vector` work, at the cost of a set of impls per combination and
  inference that sometimes needs annotations.
- **Swift**: operators are static functions found by overload
  resolution; any operand types, plus user-defined operator symbols and
  precedence. Flexible, and a known source of slow type checking.
- **Go**: refuses operator overloading; numeric libraries use methods
  (`a.Add(b)`). Generics constrain to builtin numeric type sets
  (`~int | ~float64`), so a generic `Sum` can't take a complex record.
- **Kotlin**: `operator fun plus(other: T)`, an explicit marker on a
  function of a fixed name.

The Fastc direction (ADR 0058) already chose "functions of fixed names
satisfy a constraint, with no `impl`", so the Kotlin/Rust shape, by name,
fits; Swift's open-ended resolution and new operator symbols don't.

## Decision

### 1. An operator on a record or sum type calls a function of a fixed name

| Expression | Function the type's module declares | Constraint |
|---|---|---|
| `a + b` | `fn add(a: T, b: T) -> T` | `Add` |
| `a - b` | `fn sub(a: T, b: T) -> T` | `Sub` |
| `a * b` | `fn mul(a: T, b: T) -> T` | `Mul` |
| `a / b` | `fn div(a: T, b: T) -> T` | `Div` |
| `a % b` | `fn rem(a: T, b: T) -> T` | `Rem` |
| `-a` | `fn neg(a: T) -> T` | `Neg` |

There is no marker and no new syntax: the parser already reads every
operator, and an ordinary function is the operator's meaning, callable
by name too (`add(a, b)`, `a.add(b)`). The function must:

- take values of the type in every parameter and give one back (`T`
  exactly, so a generic type's copy, `Pair[int]`, counts as itself);
- not be generic, and take no `mut` parameter (ADR 0073);
- be declared in the module that declares the type, and be exported to
  be used outside it. A private function gives the operator only in its
  own module. As for interfaces, this keeps one meaning for `a + b`
  wherever the type goes, whichever modules are imported.

It may fail (`fn div(a: Ratio, b: Ratio) -> Ratio fails DivideByZero`):
then `a / b` is a failing call, handled like any other with `?` or
`catch`, written `(a / b)?` because `?` binds to the nearest operand.

A builtin number's operators are the machine's and can't be redefined:
the lookup happens only when an operand is a record, a sum or a type
parameter, so an existing `fn add(a: int, b: int) -> int` changes
nothing.

### 2. Both operands have one type

`v * 2.0` and `2.0 * v` are refused ("can't mix Vec2 and float in
`*`"), with help naming a function to write instead (`fn mul_by(a: Vec2,
b: float) -> Vec2`, called `v.mul_by(2.0)`). This matches the builtin
rule (an `int` and a `float` don't mix), keeps one function per operator
and type, and keeps the constraints simple (`T: Add` means `T + T -> T`).
Allowing a right operand of another type, Rust's `Mul<f64>`, is a later
decision with its own ADR if programs need it: it needs a second type in
the constraint and a rule for which side's module provides the function.

### 3. `+=` and the other compound assignments

`x += y` on a record, sum or type parameter evaluates `y`, then calls
the function on the current `x` and that value and stores the result in
`x`, the order compound assignment has on numbers (so `x += f(x)` with
`f` changing its `mut` parameter reads `x` after `f`, while `x = x +
f(x)` reads it before, as for ints). The target is a variable or a path
of fields (`p.pos += p.vel`); an indexed
or keyed target (`xs[i] += v`, `m[k] += v`) is refused for now, with help
to write it out, because the index would be evaluated twice. A failing
operator can't be used in a compound assignment ("write it out:
`x = (x / y)?`").

### 4. Generic code: the operator constraints

`Add`, `Sub`, `Mul`, `Div`, `Rem` and `Neg` are interfaces the compiler
declares, joined with `+` like any constraint:

```fastc
fn sum[T: Add](xs: [T], zero: T) -> T {
    mut acc = zero
    for x in xs {
        acc += x
    }
    acc
}
```

- A type parameter with `Add` has `+` and `+=` (and `.add()`, as an
  interface gives its functions); without it, `a + b` is refused naming
  the constraint to add.
- A record or sum type satisfies `Add` with the function of section 1
  that can't fail (as an interface's function must fail with no more
  errors than it lists, and these list none).
- A builtin number satisfies an operator constraint when the operator on
  two of its values gives its own type: every number has `Add`, `Sub`
  and `Mul`; floats have `Div` (ints don't: `/` on ints gives a float);
  integers have `Rem` (floats don't: `%` is for ints); `int`, the signed
  sized integers and `float` have `Neg`.
- Each copy of a generic function calls the type's function directly,
  and a copy for a number uses the machine operation (integer overflow
  still panics). No boxing, no dispatch, no run-time type information,
  as ADR 0058 section 3 decided for every generic function.
- A user interface whose functions are named like an operator's is
  unrelated; constraining one type parameter by both (`T: Add + Summable`
  where `Summable` has `add`) is refused like any two constraints sharing
  a function name.
- The names are constraints only: `Add` and the others, like `Eq` and
  `Ordered`, are read as the compiler's constraint before a type of that
  name.

### 5. Comparison

- **`==` and `!=` stay structural** and can't be redefined: a function
  named `eq` changes nothing. Equality must agree with `Hash` and map
  keys, which are structural; letting a function redefine `==` would
  either break that agreement or require redefining hashing with it. A
  complex number, a vector or a matrix modulo `p` (stored reduced)
  compares correctly field by field already.
- **Ordering (`<` and the others) stays refused on records and sums**
  in this slice. A user ordering would have to be one total order
  consistent with `==`, used by `sort`, `sort_by`, the `Ordered`
  constraint and `<` alike; that is a function like
  `fn compare(a: T, b: T) -> int` satisfying `Ordered`, decided in its
  own ADR, since it changes `Ordered`'s meaning (Preview since ADR 0119).
  Complex numbers and vectors have no natural order, and the requested
  uses (amplitudes, vectors, matrices mod p) need none.

### 6. C lowering

`a + b` on a record is checked into the same HIR as the call `add(a, b)`
(a direct call of a known function), so the C backend needs no change:
it emits `add_fn(a, b)`, a `static` function in the same translation
unit, which the C compiler inlines like any small function. Inside a
generic body the operator is a call reserved per type argument, resolved
when the copy is made to the type's function or, for a number, rewritten
to the builtin arithmetic node, so the copy for `int` is exactly the C
`fc_add(a, b, …)` it would have been with `+` written on ints.

Measured 2026-12-19 on the development machine (x86_64, 4 vCPUs shared
with other builds, so timings are informal): a Mandelbrot kernel
`z = z * z + c` on a `Complex` record with `add` and `mul`, against the
same kernel written on two floats, both built with `fastc build`: the
same output (199555451 iterations on a 1500 × 1500 grid), neither binary
calling `add` or `mul` (both inlined into `main`: 62 instructions
against 65, the same multiplications and additions with different
register allocation), and run times within noise (best of 7: 494 ms
against 490 ms). There is no benchmark in `bench/` for it yet.

### 7. Diagnostics

- `Complex has no `+`: there's no `fn add(Complex, Complex) -> Complex``,
  help: declare `fn add(a: Complex, b: Complex) -> Complex` (in the
  module that declares it, exported, when used from another).
- A function of the name with another shape is named with its signature
  and why it doesn't serve (generic, `mut`, other types).
- A private function across modules: "its `mul` isn't exported".
- Mixed operands, a type parameter without the constraint, a number
  without the operator (`` `quot` needs `T` to be Div, and int isn't``,
  help: "`/` on two ints gives a float; `//` divides ints"), a failing
  function given to a constraint, and the refused compound assignments
  each have their own message (`tests/golden/err_operators.fc`,
  `err_operator_module.fc`).

### 8. Scope and level

Experimental (`operators_for_user_types` in
`docs/capabilities-v1.json`), with no change to Preview items: programs
without operators on records, sums or type parameters check and compile
exactly as before, and the only changed message of an existing program
is the help of "unknown constraint", which now lists the operator
constraints.

Not added: user-defined operator symbols, precedence or associativity;
overloading `==`, `!=`, `and`, `or`, `not`, the bitwise operators, `//`,
indexing or calls; mixed operand types; implicit conversions; operators
on handles, arrays, maps or optionals.

## Exit checks for Preview

1. Use in a numeric program or recipe over a release without a change to
   these rules, and a `bench/` kernel measuring operators against the
   same kernel on fields under GCC and Clang, within 1.05×.
2. A decision on mixed operand types (section 2) and on ordering
   (section 5), each recorded here or in its own ADR.
3. The self-hosted checker covering operator constraints. Done on
   2026-12-21 (ADR 0097 section 26): constraints, conformance and calls
   through a constrained type parameter are ported and compared, with
   operators across modules, and no file is skipped for `operator`.
4. Indexed compound assignment (`xs[i] += v`) decided.

## Validation (2026-12-19)

- `tests/golden/operators.fc`: complex numbers, integers mod 7 with a
  failing division, a sum type, a generic type's copy, field compound
  assignment, left-to-right evaluation of operands with effects, and
  generic `sum`, `power`, `mirrored`, `diff`, `halves`, `remainders`
  and `.add()` over records, ints, `i32` and floats; debug (ASan, UBSan,
  leak tracker) and release builds.
- `tests/golden/operator_module.fc` with `tests/golden/modlib/vectors.fc`
  and `algebra.fc`: an imported type's operators, a private operator used
  inside its module, generic code in a third module.
- `tests/golden/err_operators.fc`, `err_operator_module.fc`: every
  refusal of sections 1 to 4.
- `tests/self-host/bodies/user_operators.fc`: the self-hosted bodies
  checker gives the same typed bodies and diagnostics as the Rust one.
- The guide section "Operators for your types (experimental)" in
  `docs/agent-quickstart.md`, run by `crates/cli/tests/embedded_examples.rs`.

## Consequences

- Numeric code reads as its formula, and generic numeric functions work
  over numbers and user types alike, with no run-time cost.
- A function named `add`, `sub`, `mul`, `div`, `rem` or `neg` taking two
  values of its module's type now also gives that type an operator. A
  program that declared such a function for another purpose gains an
  operator it doesn't use; no existing program changes meaning, since
  the operators were refused on those types before.
- `docs/design.md`'s non-goal "operator overloading" is narrowed: the
  operators of section 1, on the declaring module's own types, through
  named functions, with no new symbols and no implicit conversions.

## Proposed amendment

ADR 0132 section 6 (proposed 2026-12-22) asks that an operator function
may be generic over its type's own type parameters, so that
`Tensor[T]` can have `a + b`. Until it is accepted, section 1's rule
(no generic operator functions) stands.

## Rejected alternatives

- **An explicit marker (`operator fn add`, Kotlin).** It adds a keyword
  and a second way to declare what interfaces already express by name.
- **Symbol-named functions (`fn +(a: T, b: T) -> T`).** New syntax for
  the parser, the formatter, the editor grammar and every port, and a
  function nobody can call by name.
- **Redefinable `==`.** Breaks the agreement of `==` with hashing and
  map keys (section 5).
- **Dispatch through a table at run time.** Generic code is compiled per
  type (ADR 0058), so a direct call is always possible.
- **Allowing the operator function in any module.** Two modules could
  give `a + b` two meanings and the answer would depend on imports, the
  problem interfaces avoid by looking only in the type's and the
  interface's module.
