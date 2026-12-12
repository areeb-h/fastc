# ADR 0058 — Generics and interfaces

- **Status:** Accepted 2026-12-12.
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
  requires binding `xs[i]` before calling it).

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
  -> K`), then from the expected result type; a parameter no argument uses is refused at the
  declaration.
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

Not yet: declared interfaces, explicit type arguments (`f[int](…)`,
`Page[int](…)`), type parameters standing for error sets, and `Data`.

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

## Rejected alternatives

- **Angle brackets** (`first<T>`): `a < b > c` is ambiguous to parse;
  Go chose brackets for the same reason.
- **`impl Shape for Circle` blocks** (Rust): a second place to look for
  methods. Functions in the type's module are already its methods.
- **Structural satisfaction anywhere** (Go: any visible function counts):
  then whether a type satisfies an interface depends on imports.
- **Erased generics with boxing** (Java): slower and allocates, against
  fastc's C-speed goal; copying is what the compiler already does.
