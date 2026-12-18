# ADR 0114: std.math, and wrapping integer arithmetic

- **Status:** Accepted 2026-12-18; implemented, experimental
- **Date:** 2026-12-18
- **Builds on:** ADR 0009 (numbers: IEEE division, checked integer
  arithmetic, panics on ordered NaN comparisons), ADR 0042 (C interop),
  ADR 0043 (std modules), ADR 0092 (`min` and `max`), the standard
  library roadmap's SL1 (math) and `docs/numerical-semantics.md`
- **Numbering:** 0112 and 0113 are taken on an unmerged branch, and 0109
  is left free on every branch, so this takes the next number after all
  of them.

## Context

A program written for science (sequence analysis, a simulation of
quantum states) needs `sin`, `exp`, `ln`, `pow` and their kin, and its
hashing and random number code needs multiplication that wraps. Fastc
had neither:

- `float` has `abs`, `sqrt`, `floor`, `ceil`, `round` and `trunc` as
  methods, nothing more. A program declared libm in an `extern` block of
  its own, one function at a time, each a C call the checker knows
  nothing about.
- Integer `+`, `-` and `*` panic on overflow (ADR 0009), which is what
  arithmetic on counts and money wants. FNV-1a, SplitMix64, xorshift,
  linear congruential generators and polynomial rolling hashes want the
  opposite: the result modulo 2^64. Writing it with `&` masks and
  splitting a multiply into halves is slow and easy to get wrong;
  `x.wrap(T)` converts between types and doesn't help with a product
  that overflows `int` itself.

## Decision

### 1. std.math

A std module, `std.math`, experimental, over a C shim of 20 one-line
functions (`std/math.c`). Everything takes and gives `float`.

| Group | Functions |
|---|---|
| Constants | `pi()`, `tau()`, `e()`, `inf()`, `nan()` |
| Classification | `is_nan(x)`, `is_inf(x)`, `is_finite(x)` |
| Powers and roots | `sqrt`, `cbrt`, `pow(base, exponent)`, `hypot(x, y)` |
| Exponentials and logarithms | `exp`, `exp2`, `ln`, `log2`, `log10` |
| Trigonometry | `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2(y, x)` |
| Hyperbolic | `sinh`, `cosh`, `tanh` |
| Exact operations | `fma(a, b, c)`, `copysign(magnitude, sign)`, `abs`, `floor`, `ceil`, `round`, `trunc` |

- **Free functions, named as in C.** A reader who knows C, Python's
  `math`, Go's `math` or JavaScript's `Math` reads `math.atan2(y, x)` at
  once, and the argument order is C's. Methods would put `y` before the
  dot in `y.atan2(x)` and crowd `float`'s method list; the methods
  `float` already has stay, and std.math's `sqrt`, `abs`, `floor`,
  `ceil`, `round` and `trunc` call them, so `math.sqrt(x)` and
  `x.sqrt()` can't disagree. `round` keeps the method's rule, halves
  away from zero.
- **`ln`, not `log`.** `log` is natural in C, Python and JavaScript and
  base 10 on calculators and in much of science; `ln` says which.
  `math.log(x)` is refused with help naming `ln`, `log2` and `log10`
  (not "did you mean `log2`?", which the near-name rule would say).
  `log1p` and `expm1` are left for a later revision.
- **Constants are functions.** A module has no constants of its own
  yet; std.uuid's `nil()` and `dns()` set the pattern. `pi()` compiles
  to the literal; nothing is computed at run time.
- **Integers are converted first.** No overloads for `int`: a
  conversion that rounds (beyond 2^53) is written `.to_float()` where
  it happens. `int` keeps `abs`, `min` and `max` as methods, and gains
  wrapping arithmetic (section 2). `gcd`, `lcm`, an integer `pow` and
  `isqrt` are left for a later revision, with their overflow rules.
- **Errors are values, as IEEE 754 and C's Annex F say: nothing
  panics.** A result that isn't a real number is NaN (`sqrt(-1.0)`,
  `ln(-1.0)`, `asin(2.0)`, `pow(-8.0, 1.0 / 3.0)`); a pole or overflow
  is an infinity (`ln(0.0)` is `-inf()`, `pow(0.0, -1.0)` and
  `exp(1000.0)` are `inf()`); NaN in gives NaN out, except where C says
  otherwise (`pow(1.0, nan())` and `pow(nan(), 0.0)` are 1.0,
  `hypot(inf(), nan())` is `inf()`). `errno` is never read. A program
  tests a result with `is_nan`, `is_inf` or `is_finite`, or with `==`
  and `!=`, which don't panic on NaN; `<` and the other orderings still
  panic on NaN, as ADR 0009 says. A panic for a domain error was
  rejected: numerical code produces NaN in the middle of a vector and
  checks once at the end, and a panic there would make every call site
  check first.
- **Accuracy is the C library's.** `sqrt`, `fma`, `copysign`, `abs`,
  `floor`, `ceil`, `round` and `trunc` are exact by IEEE 754. The
  others are as accurate as libm makes them: glibc documents its
  largest known errors per function, usually within one unit in the
  last place, and other C libraries differ. Results may differ in the
  last bit between C libraries, versions and machines; the module's
  comment says so, and its tests compare with a tolerance.
- **Release and debug builds agree.** GCC and Clang evaluate a libm
  call on constant arguments while compiling, correctly rounded, so
  `cbrt(27.0)` printed 3.0 in a release build and 3.0000000000000004
  (glibc's answer) in a debug build. The shim hides each argument of the
  inexact functions behind an empty `asm` with a memory operand, so the
  call always reaches the C library: one store and one load around a
  call that costs far more. The exact functions don't need it.
- **The C.** Each shim function only renames: `fastc_math_ln(x)`
  returns `log(x)`. No allocation, no state, no errno; every program is
  already linked with `-lm`. One new `extern` block (ADR 0042's count).

### 2. Wrapping integer arithmetic

Four methods on `int` and on every sized integer (`i8`, `i16`, `i32`,
`byte`, `u16`, `u32`, `u64`):

| Method | Result |
|---|---|
| `a.wrapping_add(b)` | `a + b` modulo 2^bits |
| `a.wrapping_sub(b)` | `a - b` modulo 2^bits |
| `a.wrapping_mul(b)` | `a * b` modulo 2^bits |
| `a.wrapping_neg()` | `0 - a` modulo 2^bits |

- The result has the receiver's type, and `b` must have it too (an
  integer literal takes it); for the signed types the bits are read as
  two's complement. So `int`'s largest value `.wrapping_add(1)` is its
  smallest, the smallest `.wrapping_sub(1)` is the largest, and the
  smallest `.wrapping_mul(-1)` and `.wrapping_neg()` are itself. They
  never panic. `+`, `-` and `*` are unchanged and still panic on
  overflow; a program says where it wants wrapping.
- **Methods, named as Rust names them**, beside `min` and `max`: the
  operation is one value combined with another, and the name says what
  happens on overflow at the call. Wrapping operators (Swift's `&+`)
  were rejected: new punctuation for four operations, and easy to miss
  in review. Checked forms giving `T?` and saturating forms are left
  for a later revision.
- **No undefined behaviour in C.** The C compiler deletes code after
  signed overflow, so the generated C never overflows a signed type:
  both values are converted to `uint64_t`, whose arithmetic wraps by
  definition, and the result is converted back to the type, which GCC
  and Clang define as keeping the low bits. Each operand is evaluated
  once, the receiver first. No runtime function, no branch.
- **Discovery.** `fastc docs int --json` lists them; `--signatures`
  gives `other: T` and the result type for every integer receiver.
  Calling one as a function (`wrapping_add(a, b)`) is refused with help
  writing it as a method, as `min` is.

## Not decided here

- Integer helpers in std.math (`gcd`, `lcm`, `isqrt`, an integer `pow`)
  and the rest of SL1's list (`log1p`, `expm1`, `clamp` on floats,
  `popcount`, leading and trailing zeros, rotations).
- `float` methods for the new functions (`x.sin()`), and a float type
  narrower than 64 bits.
- Checked (`checked_add` giving `T?`) and saturating integer arithmetic.
- Module constants in the language, which would let `math.pi` lose its
  parentheses.

## Exit checks for Preview

- A second C library (musl) or target (Linux aarch64, macOS) running the
  golden tests, with the tolerances kept.
- An independent numerical oracle for a sample of inputs per function
  (SL1's exit), with the largest error measured against a correctly
  rounded reference.
- Wrapping arithmetic used by a benchmark or recipe (a hash or a random
  number generator), measured against the masked arithmetic it replaces.

## Evidence

On Linux x86_64, glibc 2.39, GCC 13.3 and Clang 18.1, 2026-12-18:

- `tests/golden/std_math.fc`: the constants; every special value above,
  printed exactly; the exact functions, including `fma` keeping the
  2^-60 that `x * x - y` loses (as `crates/cli/tests/float_contract.rs`
  checks for contraction); the methods and functions agreeing; and
  identities within 1e-12 (`sin(π/6)`, `sin² + cos²` at five points,
  `exp(ln(x))`, `atan2`, `asin`, `acos`, `sinh`, `cosh`, `tanh`,
  `hypot(1e200, 1e200)` without overflow). The same output in debug
  (sanitizers) and release builds, with GCC and Clang.
- `tests/golden/err_std_math.fc`: an `int` argument, a missing argument,
  a constant used without `()`, `math.log` naming `ln`, and `cos`
  without an import naming std.math.
- `tests/golden/int_wrapping.fc`: both ends of `int`, `i8`, `i16`,
  `i32`, `byte`, `u16`, `u32` and `u64`; FNV-1a of `""`, `"a"` and
  `"hello"`; SplitMix64's first two outputs; the receiver evaluated
  before the argument; a `reduce` wrapping past the top. Expected values
  computed independently in Python. Debug builds run it under UBSan,
  which reports signed overflow, and find none.
- `tests/golden/err_int_wrapping.fc`: a float argument, a missing
  argument, an argument to `wrapping_neg`, a float receiver, an `int`
  argument for an `i32` receiver, and the function form.
- The self-hosted checker (`compiler/check/bodies.fc`) knows the four
  methods, checked by `scripts/self-host-bodies.sh`.
