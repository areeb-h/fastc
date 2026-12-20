# ADR 0116: Module constants, import aliases, typed lambda parameters, and patterns across modules

- **Status:** Accepted 2026-12-19; implemented, experimental
- **Date:** 2026-12-19
- **Builds on:** ADR 0005 (tuples), ADR 0041 (local modules), ADR 0054
  (function values), ADR 0062 (sealed and opaque records), ADR 0111
  (grouped imports), ADR 0113 (the module contract), ADR 0115 (std.math)
- **Numbering:** 0112 to 0115 are taken; no branch has 0116 or above.

## Context

Programs written for science (sequence analysis kernels, a simulation of
quantum states split across modules) hit four small gaps:

1. **No module-level constants.** `QUBITS = 3`, `BASES = "ACGT"` or a
   tolerance had to be a function (`fn qubits() -> int = 3`) or a
   parameter passed everywhere. The language spec said there were no
   top-level bindings or global values.
2. **No import aliases.** `import modlib.shapes` bound `shapes` and
   nothing else. Two modules whose last segments are equal
   (`a.boxes`, `b.boxes`) could not both be imported whole, and a long
   module name had to be written in full at every use. The spec said
   aliases were refused.
3. **Untyped lambdas only.** `(i) => i + 1` takes its parameter's type
   from where it is used, so a lambda stored in a variable before any
   use (`inc = i => i + 1`) was refused with "say its type", and the
   only way to say it was a `fn(int) -> int` annotation on the variable.
   ADR 0005 §4 also claimed tuple patterns worked in lambda parameters;
   they never did.
4. **Sealed types and patterns across modules.** Sealed records were
   already made only in their own module (ADR 0062), through an alias
   too once aliases exist. But a sum type whose module is imported whole
   (`import modlib.shapes`, then `s: shapes.Shape`) had variants no
   pattern could name: `Circle(r)` was "not a variant", and
   `shapes.Circle(r)` is not pattern syntax.

## Decision

### 1. Module constants

```
const QUBITS = 3
const STATES = 1 << QUBITS
const TOLERANCE: float = 1e-9
export const BASES = "ACGT"
```

- `const NAME = value` and `const NAME: T = value` at a module's (or a
  single file's) top level; `export const` makes it visible to other
  modules, as `m.NAME` through a module imported whole or as `NAME`
  through `import m.{NAME}` (or `{NAME as OTHER}`).
- A constant is an `int`, `float`, `bool` or `str`, or, declared with
  its type, an exact-width integer (`u64`, `u32`, `u16`, `byte`, `i32`,
  `i16`, `i8`; amended 2026-12-19, from a user's hash multipliers past
  `int`'s range: `const K: u64 = 13787848793156543929`). Its integer
  literals take that type, and so does a literal beside an exact-width
  constant (`A + 1`); arithmetic is checked within the width, `//` and
  `%` Euclidean for signed widths, `<<` drops the bits shifted out and
  shift amounts are 0 to width - 1, as at run time. Anything else is
  refused ("a constant is an int, an exact-width integer (u64, i32,
  byte, …), a float, a bool or a str"). No arrays, records or optionals
  yet.
- Its value is computed when compiling, from literals, other constants
  (of this module or imported) and operators: unary `-`, `not`, `~`;
  `+ - * / // %` with the running program's semantics (checked overflow, Euclidean `//` and `%`, `/` giving a
  float, finite floats), `& | ^ << >>` (shift amounts 0 to 63),
  comparisons, `and`, `or`. A string has no `{…}` holes. Overflow,
  division by zero, an infinite or NaN float, a cycle ("constant `A`
  depends on itself") and anything else ("this can't be computed when
  compiling") are refused at the constant. `int` and `float` don't mix,
  as everywhere. Each constant is computed after those it reads, in an
  order found without recursion (amended 2026-12-19, after review), so
  a chain of any length is computed with the stack one constant needs,
  in either order written; a cycle of any length is reported once.
- A use is the value in place: the emitter sees a literal, so a constant
  costs nothing at run time and needs no initialization order.
- A constant is not a place: assigning to it is refused ("`N` is a
  constant, so it can't change"), and a local or parameter can't take
  its name. A constant is not a pattern: a `match` arm naming one is
  refused, with help pointing at a guard (`x if x == N => …`). A
  constant can't be named like a builtin, or like a case of a type
  visible in its module ("`Red` is both a case of `C` and a constant").
- A text constant's uses share one copy of its text in the checked
  program, in each copy of a generic function too, and the C holds a
  text longer than 64 bytes once, as a static every use reads (amended
  2026-12-19, after review), so a long text read many times costs no
  more to compile than once.
- `fastc symbols --json` lists `constants` (name, line, type, value) in
  `fastc.symbols.v1`; `fastc docs` lists exported constants of std and
  local modules with kind `const`.

### 2. Import aliases

```
import modlib.inner.boxes as inner
import modlib.shapes.{area as shape_area, Shape}
import std.{math as m, json}
```

- `import a.b as c` binds the module as `c` only; `import a.b.{x as y}`
  binds the export `x` as `y` only. Inside a group (ADR 0111) each
  member takes its own alias. A list has no alias of its own
  (`import a.{x} as c` is refused).
- One module is imported whole under one name, and one export under one
  name, per file: a second binding of either is refused. Conflicts,
  hidden builtins and unknown names say "import … under another name
  with `as`". Writing the module's old name after aliasing it says
  which alias to write.
- A file with views can't alias `std.html`: views use it as `html`.

### 3. Typed lambda parameters

```
inc = (i: int) => i + 1
area = (w: float, h: float) => w * h
xs.map((x: int) => x * x)
```

- A lambda's parameters are all typed or all untyped; a mix is refused.
  There is no return type: the body's type is the result, as before.
- With every parameter typed and no function type expected, the lambda
  is a function value by itself (ADR 0054), failing if its body fails.
- Where a function type is expected (a parameter, a typed variable, a
  generic binding), the declared types must equal the expected ones
  ("the lambda's parameter `x` is declared str, but `.map()` gives it
  int"); a generic parameter takes its binding from them.
- Tuple patterns in lambda parameters remain unsupported. ADR 0005 §4 is
  corrected: a tuple argument is read by field, `p => p.0` or
  `(p: (int, int)) => p.0`.

### 4. Patterns across modules

- A pattern's constructor that is not in scope is looked up among the
  variants of the matched type, by name. So `Circle(r)` matches a
  `shapes.Shape` from a module imported whole (or aliased), and the
  exhaustiveness check applies exactly as for a local type. A misspelt
  variant still lists the type's variants.
- Sum types still can't be `sealed`: ADR 0062 makes only a record
  `sealed` or `opaque`, and that stays. Sealed and opaque records keep
  being refused outside their module, through a module alias or a
  renamed export too (tests/golden/err_patterns_module.fc).

### 4a. Qualified patterns (amendment, 2026-12-19)

- A pattern may name a variant or record through its module, as a
  construction does: `shapes.Circle(r) => …`, `f.Missing(name:) => …`
  through an alias, `shapes.Dot` without fields
  (docs/next-batches.md 6.6). The `.` touches both names, as in
  `shapes.Circle(…)`; `shapes . Dot` is not a pattern. The name after
  the `.` is looked up only among what that module exports, whatever is
  in scope, so in an error set it picks the member: in
  `fails net.NetError | fs.FsError`, `net.Denied` and
  `fs.Denied(path:)` are two arms, where a bare `Denied` takes the first
  member that has it.
- Refused: a qualifier that isn't an imported module or alias, a name
  the module doesn't export (the help lists the matched type's
  variants), a variant of another type than the matched one and an
  error the value can't be. Exhaustiveness is unchanged.
- The statement form `geo.Point(x, y) = p` is not added: a record
  pattern on the left of `=` stays a bare name.
- Surfaces: the Rust parser and its Fastc port (one name, `shapes.Circle`,
  in the tree as for a qualified call; tests/self-host/parser/
  qualified_patterns.frag), the checker (`pattern_ctor`), the guide; the
  formatter (token-based) and the VS Code grammar (no pattern rules) are
  unchanged and checked by `fastc fmt --check` on the goldens and
  `scripts/self-host-fmt.sh`. The C emitter sees the same variants.
- Tests: tests/golden/patterns_qualified.fc, err_patterns_qualified.fc.

## Surfaces

- Parser, AST, checker (constant fold in `crates/check/src/constant.rs`),
  module symbols and loader, symbols JSON, std docs, LSP keyword
  completion (`const`), formatter (token-based; unchanged, tested by
  `fmt_constructs.rs` `constants_aliases_and_typed_lambdas` and
  tests/self-host/fmt/adr0116.fc), VS Code grammar.
- The C emitter needs no change: constants reach it as literals, aliases
  are resolved before it, typed lambdas lower like untyped ones, and
  patterns name the same variants.
- Self-hosted ports updated in the same batch: the parser and its dump
  (typed parameters, aliases, `const`), the loader and symbols ports
  (aliases, constants as definitions), and the checker slices skip
  files with constants and functions with typed lambdas, as they skip
  other features they don't port yet.

## Not decided here

- Constants of sized integer types, arrays and records, and constants in
  std modules (which would let `math.pi()` lose its parentheses).
- Constants as patterns.
- A return-type annotation on lambdas, and tuple patterns in lambda
  parameters.
- Sealed sum types.

## Exit checks for Preview

- A recipe or benchmark using module constants and aliases across at
  least three modules.
- Constants ported to the self-hosted checker slices.
- One release of use without a change to the syntax.

## Evidence

On Linux x86_64, 2026-12-19:

- tests/golden/constants.fc, constants_module.fc (with
  tests/golden/modlib/units.fc), err_const_{values,types,names,private,syntax}.fc.
  Folding was cross-checked against the running program for 33
  expressions (overflow edges, Euclidean `//` and `%`, shifts, float
  arithmetic) with equal results.
- tests/golden/imports_alias.fc and err_import_alias_{twice,builtin,list,old_name,conflict,view}.fc;
  tests/self-host/symbols/alias_*.fc.
- tests/golden/lambda_typed.fc, err_lambda_typed.fc,
  err_lambda_typed_mixed.fc; tests/self-host/parser/adr0116.frag.
- tests/golden/patterns_module.fc (with tests/golden/modlib/faults.fc)
  and err_patterns_module.fc.
