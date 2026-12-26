# ADR 0058 — Generics and interfaces

- **Status:** Accepted 2026-12-12; sections 4a and 4b amended and accepted 2026-12-12.
  Implemented; Preview since 2026-12-19 (ADR 0119, ADR 0070 batch 5; see the
  revision of that date).
- **Date:** 2026-12-12
- **Builds on:** ADR 0007 and 0008 (lambdas, function values; functions
  are already specialized per function argument), ADR 0054 (failing
  function types), ADR 0055 (methods from a type's module), ADR 0056
  (data types).

## Context

Builtin collections are generic (`[T]`, `{K: V}`, `T?`) and the compiler
already copies a function for each lambda passed to it. User code can't
write a generic function or type: no `first(xs)` for any array, no
`Page[T]`, no library like a JSON or a cache package written in fastc.
ADRs 0056 and 0057 had to declare std functions with a marker user code
can't write. Packages (ADR 0051) need libraries, and libraries need this.

## Decision

### 1. Type parameters

```fastc
fn first[T](xs: [T]) -> T? = if xs.count() == 0 then none else xs[0]

type Page[T](items: [T], next: int? = none)

type Tree[T] = Leaf | Node(children: [Tree[T]], value: T)

fn retry[T, E](times: int, attempt: fn() -> T fails E) -> T fails E { … }
```

- Functions and types take type parameters in brackets after their
  name. A parameter is an uppercase name, scoped to the declaration.
- Type parameters can stand for error sets: `fails E`, `fails E |
  NetError`.
- Brackets don't collide with arrays: `[int]` starts with `[`, a generic
  use `Page[int]` starts with a name.

### 2. Inference, and explicit arguments when needed

```fastc
x = first([1, 2, 3])                  # T = int
page = Page(items: ["a"])             # Page[str]
todo: Todo = json.decode(text)?       # T = Todo, from the expected type
n = json.decode[int]("42")?           # explicit, when nothing else says
```

- Type arguments are inferred from the arguments and the expected type,
  in one pass, without guessing: when they can't be decided, it's an
  error asking for them.
- `name[T](…)` gives them explicitly. Calls through function values
  can't, so the ambiguity with indexing never arises (ADR 0008 already
  requires binding `xs[i]` before calling it). *Since ADR 0133 `xs[i](x)`
  is a call; what `xs` is decides between the two.*

### 3. Compiled by copying

- Each generic function and type is compiled once per set of type
  arguments it's used with, as lambda arguments already are: no boxing,
  no run-time type information, no dispatch. The existing
  specialization budget limits the copies, with an error naming the
  function when it's exceeded.
- Errors in a generic body are reported once, against the declaration,
  not once per copy. The body is checked against its parameters'
  constraints only (section 4), so a copy can't fail where the generic
  passed.

### 4. Interfaces

```fastc
interface Shape {
    fn area(self) -> float
    fn name(self) -> str
}

fn largest[T: Shape](shapes: [T]) -> T? = first(shapes.sort_by(s => -s.area()))

type Circle(r: float)
fn area(c: Circle) -> float = 3.14159 * c.r * c.r
fn name(c: Circle) -> str = "circle"
```

- `interface Name { fn f(self, …) -> R … }` lists functions. A
  constraint `T: Shape` (or `T: Shape + Eq`) lets a generic body call
  them as methods.
- **A type satisfies an interface when functions with those signatures
  exist**, `self` being the type: no `impl` block. They're found where
  methods are found (ADR 0055): the type's own module, or the
  interface's module for types it doesn't own (`int`, another
  package's). Both providing one is an error, so the answer never
  depends on imports.
- Builtin interfaces, satisfied by the compiler's rules:
  - `Eq` (`==`), `Ordered` (`<` and friends, `sort`), `Hash` (map
    keys), `Show` (`print` and interpolation): every type the language
    already compares, orders, hashes or prints;
  - `Data` (ADR 0056): data types only; it can't be satisfied by
    writing functions.
- Interfaces are constraints only in this ADR. A value whose type is an
  interface (`[Shape]` holding circles and squares) needs dynamic
  dispatch; sum types cover most of that today, and a later ADR decides
  it.

### 4a. One name for several types (amended 2026-12-12)

```fastc
type Circle(r: float)
type Square(side: float)

fn area(c: Circle) -> float = 3.14159 * c.r * c.r
fn area(s: Square) -> float = s.side * s.side
```

Interfaces are satisfied by functions with the interface's names, so two
types in one module need two functions with one name. Before this
amendment that was an error, which made an interface usable only by types
that each have their own module.

- In one module, functions may share a name when their first parameters
  have different **heads**: a user type (a generic type by its
  declaration, so `Page[int]` and `Page[str]` share one), a handle, a
  builtin scalar (`int`, `float`, `bool`, `str`, each fixed-width
  integer), or one of the builtin shapes: array, map, tuple, optional,
  function. Two functions whose first parameters share a head are still
  "declared twice".
- A function with no parameters, or whose first parameter is a type
  parameter, can't share its name.
- `x.f(…)` and `f(x, …)` check the first argument first, then call the
  function whose head matches its type. None matching is an error that
  lists the types the name takes.
- Functions sharing a name are all exported or none are; importing the
  name brings them all, and `m.f(x)` chooses the same way.
- A shared name isn't a function value: wrap it, `s => area(s)`.

Nothing is chosen by any parameter but the first, by return types, or by
conversions, so a call always has one answer that the first argument's
type alone decides.

### 4b. Satisfying an interface

- An interface lists functions whose first parameter is `self`, written
  without a type. A type `X` satisfies it when, for each one, a function
  of that name exists whose first parameter is `X` and whose other
  parameters, result and errors are the interface's (it may fail with
  fewer errors).
- The functions are looked for in `X`'s module (its exported functions,
  as for methods, section 4 of ADR 0055) and in the interface's module
  (all its functions). Both finding one is an error.
- A satisfying function can't be generic yet.
- In a body with `T: Shape`, `t.area()` calls `Shape`'s function; each
  copy calls the function its type satisfied the interface with.
- A type parameter's constraints can't name two interfaces with a
  function of the same name.
- An interface isn't a type: `x: Shape` and `[Shape]` are errors
  (section 4).

### 4c. Nothing as a type argument (amended 2026-12-14)

A function that returns nothing can be given where `fn() -> T` is
expected, so `T` is nothing: std.sqlite's `transaction(db, d =>
record(d)?)` with a body that returns nothing. Nothing has no value to
hold, so the copy for it binds, passes and returns nothing (no
variable, argument or C return value), while each call still runs, in
order. It can't be kept: as outside generic code ("this returns
nothing, so it can't be an array element"), a copy that would put it in
an array, optional, map, tuple, block or record field is refused at the
call that chose it, naming the function and where it would be kept,
through the generic functions it calls too. Releases up to 0.2.3
generated C for such a copy that the C compiler rejected.

### 5. What it replaces

- ADR 0056's functions are declared with it from the start (`fn
  decode[T: Data](text: str) -> T fails JsonError`), since this ADR is
  implemented first; no temporary form is needed.
- ADR 0057's `Route[S, E]`, `mount`, `through` and `serve` are ordinary
  generic code; only the checking of each route and its adapter stay in
  the compiler. ADR 0057 also needs a set of error types as a type
  argument, settled when this ADR is implemented.

### 6. Left out on purpose

No associated types, no higher-kinded types, no specialization, no
default methods in interfaces, no variance rules (values don't alias,
so there is nothing to vary), no const generics.

## Implementation status

Slice 1, implemented 2026-12-12, experimental (`generic_functions` in
`docs/capabilities-v1.json`):

- Generic functions with the builtin constraints `Eq`, `Ordered`,
  `Hash` and `Show`; `Ordered` and `Hash` imply `Eq`. Type arguments
  are inferred from the arguments in order, including what a lambda
  argument returns (`group(xs, x => x.tag)` decides `K` in `key: fn(T)
  -> K`), then from the expected result type; a parameter used by
  neither the parameters nor the result was refused at the declaration
  (since 2026-12-14 it is allowed and named at the call; see *Explicit
  type arguments* below).
  One used only by the result (`decode[T](text: str) -> T`, ADR 0056)
  comes from where the result goes, through `?` and `catch`.
  Since 2026-12-18 a lambda argument is checked after the others, so
  `mapped(x => x * 2, xs)` and `later(n => three(n)?, 4)` take its
  parameters' types from the arguments written after it; before, it
  was refused ("can't tell this lambda's type"). Golden
  `generic_lambda_order`.
- The body is checked once, with each type parameter an opaque type
  that allows only what its constraints do. Errors are reported against
  the declaration. A call checks the type arguments against the
  constraints, and a function number is reserved for the template and
  those types; after checking, each one a compiled function calls is
  built by copying the template's HIR with the types substituted,
  before function arguments are specialized (ADR 0007). Copies stop
  after 1000, with an error naming the function.
- Generic functions are called directly, through a module, and as
  methods; a generic function can't be a value yet.
- Goldens `generics`, `err_generics`, `err_generic_recursion`; the
  module round trip runs `generics` through an imported module.

Slice 2, implemented 2026-12-12, experimental (`generic_types`):

- Records and sum types take type parameters: `type Page[T](items:
  [T] = [])`, `type Tree[T] = Leaf | Node(children: [Tree[T]], value:
  T)`. Each parameter must appear in a field. A type that contains
  itself by value is still refused, so `Tree` holds its children in an
  array; the example in section 1 was corrected to match.
- `Page[int]` in a type checks the number of arguments and their
  constraints; a generic type named without arguments is an error.
- A constructor infers the arguments from the expected type, a spread
  and the fields; `[]`, `{}`, `none` and fieldless variants are checked
  after the other arguments so those can say what the parameters are.
  A fieldless variant like `Leaf` takes them from the expected type.
- Defaults of a generic type's fields are generic hidden functions,
  copied for the value's type arguments.
- After checking, each generic type used with concrete arguments gets a
  compiled copy; templates are never compiled. Copies print as they are
  built, `Page(items: […])`.
- Goldens `generic_types`, `err_generic_types`, `generic_module` (with
  `tests/golden/modlib/stack.fc`).

Slice 3, implemented 2026-12-12, experimental (`interfaces`,
`shared_function_names`):

- Sections 4a and 4b as amended. Functions of one module share a name
  when their first parameters' types differ in kind; calls choose by the
  first argument, through a module and as methods. Overloads after the
  first get `__o{n}` C names; hidden defaults get the overload's
  ordinal in their names.
- `interface Name { fn f(self, …) -> R fails E }` shares the names of
  types, so imports, exports and `module.Name` work unchanged; it's
  refused wherever a type is needed. A constraint names it; a body calls
  its functions as methods through a reserved function number that each
  copy replaces with the function its type satisfied the interface
  with. Conformance is checked where type arguments are bound, and for
  types named in declarations once every function is known.
- A type parameter's arguments can also be decided by what a lambda
  argument returns (`group(xs, x => x.tag)`).
- Goldens `interfaces`, `interface_module` (with `modlib/shape.fc` and
  `modlib/circle.fc`), `err_interfaces`, `err_overloads`,
  `err_overload_export` (with `modlib/partial.fc`).

Slice 4, implemented 2026-12-12, experimental (`error_set_parameters`):

- A type parameter listed in a `fails` clause stands for a set of
  errors, and can't have constraints. It's bound to the errors of the
  function values given for it, beyond those the clause lists. Several
  arguments add to it, and each is widened to the whole set. A lambda
  given for it decides it from what its body fails with.
- `E | F` joins sets, in a `fails` clause or as a type argument
  (`Step[S, E | F]`, ADR 0057's `Route[S, E | F]`). One error is the
  type itself; sets are kept in one order, so equal sets are one type
  and one compiled copy.
- Values other than function values must have the same set: a
  `[Step[int, Busy]]` isn't a `[Step[int, Busy | Denied]]`. A
  constructor given the wider type widens its function fields.
- Not yet: an empty set. Passing only functions that can't fail is an
  error saying so.
- A set of errors can also be a parameter's or a field's type,
  `fn respond(e: Missing | Unauthorized)`, as `catch e` gives one.
- Goldens `error_sets`, `err_error_sets`.

A call giving every argument by name chooses among functions sharing a
name by the one whose first parameter it names, when only one has it:
`serve(routes: …, state: …)`.

Explicit type arguments, implemented 2026-12-14 (ADR 0083 DB2),
experimental (`explicit_type_arguments`):

- `f[int](…)` and `x.f[int](…)` name a generic function's type
  parameters in order, the `[` touching the name and the `]` followed by
  `(`; anything else is indexing. The count must match ("`pick` takes 1
  type argument, not 2"), and the constraints are checked as for
  inferred ones.
- A type parameter used by neither the parameters nor the result is
  allowed; each call names it, or is refused with "say which type `T`
  is in this call to `f`".
- Constructors (`Page[int](…)`), extern functions, local function values
  and built-in methods refuse them; a constructor's types come from its
  fields or where the value goes.
- Goldens `err_type_args`, `sql_decoding`; the self-hosting parser
  comparison `type_args.frag`.

Not yet: type arguments on constructors, empty error sets, and generic
functions satisfying an interface. (`Data` as a constraint, listed here
at first, works: `tests/golden/json.fc`.)

## Consequences

- Libraries can be written in fastc: collections, caches, JSON-shaped
  APIs, test helpers. Packages become useful.
- The checker gains type parameters, inference, constraint checking and
  interface lookup; the specializer copies types, not only functions.
  Every tool that shows signatures learns brackets and constraints:
  `fastc symbols`, `fastc docs`, hovers, the VS Code grammar, the agent
  guide, ADR 0053's API comparison.
- Compile time grows with the number of copies. The benchmark below
  bounds it.

Exit checks:

- goldens: generic functions over arrays, maps and optionals; a generic
  record and a generic recursive sum; error-set parameters through
  `retry`; inference from arguments and from the expected type; explicit
  arguments; each builtin interface as a constraint; a user interface
  satisfied in the type's module and in the interface's module;
- error goldens: undecidable inference; a missing interface function, a
  wrong signature, two providers; a constraint not met at a call, named
  with the type and the function missing; a generic body using a method
  its constraints don't give; the copy budget exceeded;
- compile time of a program with 200 instantiations measured against the
  same program written out by hand.

### Exit checks by feature (ADR 0070, 2026-12-15)

The list above is one for five capabilities, so a gap in one held back
all five. It is divided here, with each check's state at `3313d0d`:

- **`generic_functions`:**
  - met: functions over arrays, maps and optionals; inference from
    arguments and from the expected type; each builtin constraint;
    undecidable inference; a constraint not met at a call; a body
    using a method its constraints don't give; the copy budget
    (`generics.fc`, `generic_module.fc`, `err_generics.fc`,
    `err_generic_recursion.fc`).
  - unmet at `3313d0d`: explicit arguments (`id[int](3)` was refused
    with "only a name or a field can be called"), and the compile time
    of 200 instantiations against the same program written out by
    hand. (Corrected 2026-12-18: explicit arguments landed later the
    same day, in `2829cd4`; see the correction below.)
- **`generic_types`:**
  - met: a generic record and a generic recursive sum
    (`generic_types.fc`, `err_generic_types.fc`).
  - unmet at `3313d0d`: explicit arguments (`Page[int](…)`), and the
    compile-time measurement. (See the correction below: constructors
    were then decided to refuse type arguments.)
- **`interfaces`:**
  - met: a user interface satisfied in the type's module and in the
    interface's module; a missing function and a wrong signature
    (`interfaces.fc`, `interface_module.fc`, `err_interfaces.fc`).
  - unmet: an error golden for two providers. (Met 2026-12-18 by
    `err_interface_providers.fc`, with `modlib/wheel.fc` and
    `modlib/surface.fc`, ADR 0113; `interfaces` still waits for
    `generic_functions`.)
- **`shared_function_names` (section 4a):**
  - met: functions chosen by the type of the first argument, by
    position or by name, with defaults (`interfaces.fc`'s `describe`);
    two declarations taking the same type first; a type no function
    takes; one used as a function value without a lambda; a call naming
    no first argument; an export of only some of them
    (`err_overloads.fc`, `err_overload_export.fc`). The export rule
    across modules, which waited for `local_modules`, is part of the
    Preview item since ADR 0113 (`shared_names_module.fc`).
- **`error_set_parameters` (slice 4):**
  - met: a set bound from the functions given, through `retry`;
    sets joined with `|`; a value of a narrower set refused where a
    wider one is expected; constraints on a set refused; a set of
    something other than errors refused (`error_sets.fc`,
    `err_error_sets.fc`).
  - deviation: an empty set stays unsupported. Passing only functions
    that can't fail is refused with a message saying to call the
    function directly. Supporting it would change code generation for
    every caller of such a function, and no program has needed it.

### Correction, 2026-12-18 (ADR 0070 batch 3)

The record above was made at `3313d0d`. Explicit type arguments
landed in `2829cd4` (ADR 0083 DB2), the same day:

- **`generic_functions`' "explicit arguments" is met:** `f[int](…)` and
  `x.f[int](…)` name a generic function's type parameters
  (`tests/golden/err_type_args.fc` calls `zero[int]()` and
  `empty[str]()`, and `sql_decoding.fc` uses them). The compile-time
  measurement of 200 instantiations is still unmet, so
  `generic_functions` stays experimental.
- **`generic_types`' "explicit arguments (`Page[int](…)`)"** was
  decided the other way by DB2: a constructor refuses type arguments
  ("`Box` takes no type arguments here", `err_type_args.fc`), and takes
  its types from its fields or where the value goes. That check needs
  a revision recording the deviation when `generic_types` is promoted;
  with the measurement unmet it stays experimental.
- ADR 0070 section 5 said "`id[int](3)` is refused today"; it is
  corrected there.

### Revision, 2026-12-19: the exit checks met (ADR 0119, batch 5)

**The compile-time measurement.** The check above names no bound, and a
measurement without one decides nothing. ADR 0119 fixed the bound before
measuring: the generic program takes at most 1.5× the time of the same
program written out by hand, met when the 95th percentile of the
per-round ratios is at most 1.5. `bench/generics` writes 200 record
types, each used with `Box[T]`, `boxed`, `count_of` (`Eq`) and `total`
(an interface whose function 200 types share by name), so 800 copies,
and the same program with each copy written out. Measured at `6568562`
over 15 rounds on a shared 4-vCPU Xeon KVM guest, GCC 13.3 and Clang 18.1
(`docs/performance/2026-12-19-generic-instantiations.md`):

| Measure | Ratio, median (5th–95th) | Verdict |
|---|---|---|
| `fastc check` | 0.682 (0.473–1.474) | met |
| `fastc explain-c` | 0.850 (0.669–1.094) | met |
| `fastc build`, GCC | 1.013 (0.830–1.378) | met |
| `fastc build`, Clang | 1.014 (0.808–1.243) | met |

**`generic_types`' "explicit arguments (`Page[int](…)`)"** is replaced
by a deviation, as the correction of 2026-12-18 anticipated: a
constructor takes no type arguments ("`Box` takes no type arguments
here", `tests/golden/err_type_args_core.fc`, with no std module), and
takes its types from its fields or from where the value goes
(`p: Page[int] = Page(items: [])`). One spelling for a value's type
arguments, in its type, keeps `Name[…](…)` meaning a call of a generic
function only.

**Explicit type arguments** now have positive and negative goldens that
import no std module: `tests/golden/type_args.fc` (a parameter only a
call can decide, the method form, generic types, arrays, function types
and sets of errors as arguments, arguments agreeing with inference) and
`err_type_args_core.fc` (the wrong number, constructors, function values,
built-in methods, extern functions, a parameter left undecided, arguments
disagreeing, a constraint not met, an unknown type, a generic type
without arguments, an interface).

**Type arguments for a set of errors** (slice 4) take records, sums and
sets only, as a `fails` clause does: `Step[int, int]` in a type, through
another generic type, in a type named before the fields that decide it,
and `run_all[int, float](…)` in a call are refused with "an error must
be a record or sum type, not int" (`5f1d077`,
`tests/golden/err_error_set_args.fc`). They were accepted before; no
value of such a set could be raised. The one place programs wrote one
was the experimental `std.http` route table of handlers that can't
fail, `[Route[Db, str]]`; three fixtures did, and now name an error
record instead (`tests/golden/openapi_bounds.fc`,
`tests/golden/err_openapi.fc`, `crates/cli/tests/std_http_workers.rs`).

**The exit checks by feature, now:**

- `generic_functions`: all met, the measurement above included.
- `generic_types`: met, with the constructor deviation above.
- `interfaces`: met (the two-provider golden since ADR 0113).
- `shared_function_names`: met (Preview since ADR 0070).
- `error_set_parameters`: met, with the empty set a deviation as recorded
  above.
- `explicit_type_arguments` (ADR 0083 DB2's part of this ADR): met.

The language spec states these sections in "Generics, interfaces and
function values". `generic_functions`, `generic_types`,
`explicit_type_arguments`, `interfaces` and `error_set_parameters` are
Preview (ADR 0119). Parts acting through experimental items follow them:
`Data`, `Encode` and `Decode` (std.json), `Log` (std.log), section 5's
`Route[S, E]`, `mount` and `through` (std.http), and std.sqlite's
`rows[T]` and `transaction`.

## Rejected alternatives

- **Angle brackets** (`first<T>`): `a < b > c` is ambiguous to parse;
  Go chose brackets for the same reason.
- **`impl Shape for Circle` blocks** (Rust): a second place to look for
  methods. Functions in the type's module are already its methods.
- **Structural satisfaction anywhere** (Go: any visible function counts):
  then whether a type satisfies an interface depends on imports.
- **Receiver-qualified declarations** (`fn Circle.area(self)`, as in
  Kotlin or Go's `func (c Circle) area()`), considered for section 4a:
  a second way to declare a function, when functions are already
  methods.
- **Overloading on every parameter** (C++, Java): resolution by several
  arguments, conversions and return types has ambiguous cases and
  hard-to-read errors. Section 4a decides by the first argument alone.
- **Erased generics with boxing** (Java): slower and allocates, against
  fastc's C-speed goal; copying is what the compiler already does.
