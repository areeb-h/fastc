# ADR 0101: Property tests: tests with parameters, checked over generated arguments (T4)

- **Status:** Accepted 2026-12-18 (proposed 2026-12-15).
- **Continues:** [ADR 0093](0093-test-failures-cases-output.md), whose
  "Later slices" names this one T4, and
  [ADR 0052](0052-tests.md). Additions only: a test without parameters
  runs as it does today.

## Implementation status

- **P1 (2026-12-18):** parameters, generation, the search and the report,
  `--seed`, `--inputs`, `--json`'s `seed` and `input`, `fastc symbols`'
  `params`, the snippet, the agent topic, and the self-hosted parser and
  loader. Each property runs in one process; on a failure the runner
  runs the failing input once more, alone, to print its arguments.
  Differences from the decision below, to settle in P2:
  - no shrinking yet: the input shown is the first that failed;
  - `panics` on a property is refused ("a test with parameters can't
    expect a panic yet"), because every input shares one process;
  - a `u64` is generated only up to `i64`'s maximum;
  - the generator lives in a std module, `std.property`, which the
    parser imports for a file with a property and which programs can't
    import, so nothing in std is exposed to them (section 4);
  - there is no `docs/language-spec.md`; the agent guide
    (`docs/agent-quickstart.md`) carries the syntax.
- **Review of `std/property.c` (2026-12-24),** before merging to main
  (security-guidelines.md section 8). It reads three environment
  variables, holds fixed-size static state used by the test's one thread,
  and allocates nothing. Changed by it:
  - the parser's import binds a name of its own, `__std_property`: it
    bound `property`, so a test's variable or a project's module of that
    name didn't compile, and a test could call the generator;
  - lengths halve for each level of nesting past the first: a type that
    branches as it nests could take longer than the timeout;
  - (2026-12-25, a second review) an input holds at most 5,000 elements
    and characters in all, since a record of four arrays of itself still
    passed the timeout; (third review) containers count too, as a record
    of sixteen arrays of itself holds mostly empty ones, and
    `FASTC_PROPERTY_INPUT` past the last input fails rather than running
    none;
  - the input count is held to `--inputs`' limit in C too.
- **P2:** shrinking, then crashes and timeouts shrunk like panics.

## Context

A test checks the examples its author thought of; ADR 0093's cases make
a table of them cheap. A property says what holds for **every** input,
and the runner looks for one where it doesn't: `xs.reverse().reverse()
== xs`, `decode(encode(v)) == v`, a sorted array's neighbours in order.
The failures this finds are the ones nobody wrote down: the empty array,
`-1`, the string with a multi-byte character, the record whose two fields
are equal.

Three things in Fastc decide the design:

- **A failing `assert` ends its process** (ADR 0052 §3), and a panic
  can't be caught. The runner, not the test, has to drive the search and
  the shrinking, across processes.
- **The compiler knows every type's structure,** records, sums, arrays,
  tuples, maps and optionals, so it can generate and shrink values of a
  type without a library of generator combinators.
- **std has no reproducible random numbers.** `std.crypto.random_bytes`
  can't be seeded, and a failure that can't be replayed is worth little.

## Decision

### 1. A test with parameters is a property

```fastc
test "reversing twice gives the array back" (xs: [int]) {
    assert xs.reverse().reverse() == xs
}

test "a price survives a round trip" (cents: int, label: str) {
    p = Price(cents: cents, label: label)
    assert decode_price(encode_price(p))? == p
}
```

- Parameters follow the name, written as a function's are. `panics
  "text"` may follow them; cases (`for … in`, ADR 0093) and parameters
  don't combine.
- The runner calls the test with generated arguments, 100 sets by
  default, and it passes when every call does.
- An input that doesn't apply is skipped with `return`; more than 90%
  skipped fails the test ("most inputs were skipped: generate fewer
  that don't apply"), so a property can't pass by checking nothing.

### 2. Values come from the parameters' types

The compiler generates any value built from `int` and the other integer
types, `float`, `decimal` (ADR 0086), `bool`, `byte`, `str`, arrays, tuples, maps, optionals,
records and sums of these, from a seed:

- **Small values first, then larger.** The *n*th of 100 inputs has a
  size that grows with *n*; it bounds integers' magnitude, arrays' and
  strings' lengths, and nesting depth.
- **Edges often:** `0`, `-1`, `1`, the type's minimum and maximum, the
  empty string and array, a string with a character of two, three and
  four bytes, `none`; for `float`, `0.0`, `-0.0` and the extremes, not
  NaN or the infinities (they compare unequal to themselves, so they
  would fail most properties for a reason the author didn't write).
- **A type a value can't be made of is refused** where it's written:
  function types, `std.memory` blocks, connections and other handles,
  `Secret[T]`, and sealed and opaque types (ADR 0062), whose values only
  their module's constructors may make ("`Token` is sealed: its module
  makes its values, so a property can't generate them; take what it is
  made from as the parameter").

### 3. The runner searches, then shrinks

- **Each property runs in one process** that calls it with inputs 0 to
  99 from a seed, writing on stderr which input it is about to try. A
  panic, a crash or a timeout names the failing input.
- **Shrinking** then looks for a smaller input that still fails: each
  candidate is one more process, given the seed, the input's number and
  the shrink steps taken so far, from which it rebuilds the value.
  Integers move toward 0, arrays and strings lose elements and halves,
  records and tuples shrink a field at a time, sums try their earlier
  variants. It stops at a local minimum, after 500 processes, or after
  the test's timeout used ten times over.
- **The report** gives the smallest failing input, how to replay it, and
  the failure of that input:

  ```
  FAIL sort.fc:12 sorted arrays are ordered
    input: xs = [1, 0]
    after 23 inputs and 9 shrinks; replay with --seed 9183746
    panic at sort.fc:14: assert ys[i] <= ys[i + 1]
      left:  1
      right: 0
  ```

- **The seed** is new each run unless `--seed N` is given; it's printed
  on every failure and in `--json` (`"seed"`, `"input"`). `--inputs N`
  changes the count for every property in the run.
- Debug mode, the sanitizers and the leak tracker apply to every input,
  as to any test.

### 4. Reproducible random numbers

The generator is a small, seeded, non-cryptographic one in the runtime
(SplitMix64 to seed, xoshiro256** to draw), written in this repository.
It is used by generated tests only; nothing in std exposes it in this
ADR. A `std.random` for programs is a separate decision (it must not be
confused with `std.crypto`'s random bytes).

### 5. Levels and tooling

A new experimental feature, `property_tests`. The same change updates
the formatter, the editor grammar and snippets, `fastc symbols` (a
test's parameters), the agent topic, the self-hosted parser
(`compiler/syntax/parser.fc`), `docs/language-spec.md` and
`docs/capabilities-v1.json`.

## Exit checks

- A property that holds passes with 100 inputs, and `--inputs 1000`
  runs 1000.
- A property that fails on `[1, 0]` but not on smaller inputs reports
  `xs = [1, 0]` from a larger first failure (shrinking reaches the known
  minimum), with the same report from the printed `--seed`.
- Generation: each supported type, its edges seen within 100 inputs
  (a test counting them), and sizes growing with the input's number.
- A crash and a timeout in one input are found and shrunk like a panic.
- Skipping: a property that `return`s for most inputs fails with the
  skipping message.
- Rejections: a parameter of each refused kind; parameters with cases.
- `--json` carries `seed` and `input`; tests without parameters gain no
  keys.
- The generator gives the published SplitMix64 and xoshiro256**
  reference outputs for their reference seeds.
- The formatter, the self-hosted parser on new fragments, `fastc
  symbols`, the agent topic.

## Not decided here

- **Writing a generator by hand** for a type, for values with an
  invariant the type doesn't state (a sorted array, a valid email): a
  later ADR, once properties over plain types are in use.
- `std.random` for programs.
- Remembering failing inputs between runs (a regression file).
- Generating values for interface types or type parameters.

## Rejected alternatives

- **Generator combinators in std** (`check.arrays(check.ints(0, 9))`):
  shrinking needs the value's structure, which the compiler already has
  for every type, and a library of generators would duplicate the type
  system in values.
- **Shrinking inside the test's process:** a failing `assert` ends the
  process (ADR 0052), and catching panics would need unwinding, which
  ADR 0093 already declined.
- **A property keyword** (`property "name" { … }`): parameters already
  say that the test takes inputs, and the rest of `test` (its name,
  `panics`, `--filter`) applies unchanged.
- **Generating NaN and the infinities by default:** see §2.
