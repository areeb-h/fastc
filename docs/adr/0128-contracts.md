# ADR 0128: Contracts: `requires`, `ensures` and record rules, proved or checked

- **Status:** Proposed 2026-12-21. Nothing here is implemented; the
  syntax below is proposed and no compiler accepts it.
- **Date:** 2026-12-21
- **Builds on:**
  - ADR 0009 (checked integer arithmetic) and ADR 0012 (checks the
    compiler proves can't fail), whose integer ranges
    (`crates/check/src/analysis.rs`) are the prover here;
  - ADR 0118 (affine indices, checks per block): the facts it uses to
    drop bounds checks, which contracts add to;
  - ADR 0052 and ADR 0093 (`assert` and its messages), ADR 0062
    (`sealed` records), ADR 0117 section 4 (what a pure function may do),
    ADR 0101 (property tests; its P1 is implemented);
  - the security guidelines, section 4 (a check is dropped only where it
    provably can't fail) and section 8 (code that omits checks is
    reviewed).
- **Prompted by:** a study of Anthropic's Rattle research preview
  (2026-12-17; `anthropics/rattle`, Apache-2.0). See *What we take from
  Rattle, and what we don't*.
- **Security review:** required before any slice merges, since the
  compiler would drop checks based on contract facts.

## Summary

A function may state what it needs from its callers (`requires`) and
what it promises them (`ensures`), and a record type may state a rule
every value of it keeps (`where`). Each clause is an ordinary Fastc
`bool` expression. There is one behaviour and no modes:

- a clause the checker **proves** costs nothing at run time;
- a clause the checker **proves false** at a call is a compile error;
- **any other clause is checked when the program runs**, and a broken
  one panics with the clause and its values, like `assert`.

A clause is never assumed without being proved or checked. The checker
uses every clause as a fact afterwards: a body may rely on its
`requires`, and a caller on the callee's `ensures`. That removes bounds,
overflow and division checks the compiler couldn't drop before.
`fastc explain contracts` lists every clause at every call site, and
whether it was proved, checked or refused.

```fastc
# Proposed syntax (ADR 0128): not implemented, not checked by any compiler.

fn slot(table: [int], i: int) -> int
    requires 0 <= i and i < table.count()
{
    return table[i]    # no bounds check: the requirement proves it
}

fn debit(balance: int, amount: int) -> int
    requires amount > 0
    requires balance >= amount
    ensures result >= 0
    ensures result + amount == balance
{
    return balance - amount    # no overflow check: both requirements bound it
}

type Account(balance: int, limit: int)
    where limit >= 0
    where balance >= -limit

fn main() {
    print(slot([4, 5, 6], 2))    # proved: nothing checked
    print(slot([4, 5, 6], 3))    # compile error: 3 < 3 is false
    n = read_count()
    print(slot([4, 5, 6], n))    # checked here, at the call
}
```

## Context

### Why contracts

1. **Facts the checker can't find alone.** ADR 0012 and ADR 0118 drop a
   check when the facts in one function prove it. A function indexing
   an array with a parameter can't be proved without knowing its
   callers, so every such index keeps its check today. `requires` moves
   the proof to the call, where the facts are.
2. **Business rules that stay true.** A balance that may not go below
   its limit, an amount that must be positive, a state machine that
   only moves forward: today they are `if` and `panic` scattered through
   the code, or tests. A contract states the rule once, beside the
   signature, and every call is held to it.
3. **An interface for reviewers and agents.** A reviewer, human or AI,
   reads `requires`/`ensures` instead of the body. Agents write code
   faster than people can review it; a contract is the part that has to
   be read.

### What Fastc has today

- Integer interval analysis and branch refinement
  (`crates/check/src/analysis.rs`, `crates/emit_c/src/interval.rs`),
  non-negativity facts (`facts.rs`), affine index facts (ADR 0118),
  bounds-checked arrays and checked arithmetic everywhere else.
- `assert` in tests (ADR 0052) with both sides of a comparison in its
  message.
- Purity rules for std.par workers (ADR 0117 section 4) and an effects
  analysis (`crates/check/src/effects.rs`).
- `sealed` records (ADR 0062), built only inside their module.

### What we take from Rattle, and what we don't

Rattle (from its README, `docs/GUIDE.md` and `docs/THREAT_MODEL.md`) is
a Rust dialect whose `requires`/`ensures` clauses are propositions in
AnTT, Anthropic's proof assistant, proved against a formal semantics of
its IR and carried to x86-64 machine code by verified backends. Its
README calls it an unmaintained research preview with known soundness
holes, not for production.

| Rattle | Fastc | Why |
|---|---|---|
| `requires`/`ensures` beside the signature | **Taken** | The best idea: the contract is the interface people read |
| Callers prove `requires`; the body relies on it (its `Vec::at` has no bounds check) | **Taken** | The performance and safety win, without a proof language |
| Every operator that could fail is an obligation | **Taken in Fastc's form** | Fastc keeps a runtime check where Rattle demands a proof; the check goes away when a contract proves it |
| Contracts and proofs in a separate proof language (AnTT), with tactics and handwritten proofs | **Not taken** | Clauses are Fastc expressions; proofs are what the checker finds alone, and anything else is checked at run time |
| Dependent types, ghost fields, `impl Model` | **Not taken** | Too costly for Fastc's users; record rules (`where`) cover the common case |
| Unproved obligations are build errors ("expect twenty runs or more") | **Not taken** | An unproved clause is checked at run time; a CI that wants every clause proved reads `fastc explain contracts --require-proved` |
| Formal IR semantics, verified backends, the x86 and Linux model | **Not taken** | Years of work; Fastc's C backend and its tests stay. Translation validation is out of scope |
| A foreign function's contract is an axiom ("one false axiom voids every guarantee") | **Not taken** | An `extern` function's `ensures` is checked on return, never assumed |
| Its list of axioms written beside the build (`NAME.verdict.axioms`) | **Taken in Fastc's form** | `fastc explain contracts` lists what was checked rather than proved; nothing is assumed |
| Its threat model naming the trusted base and known holes | **Taken separately** | A trust-base page is a separate document (B10), not part of this ADR |
| Contract patterns that silently bind a name (`Some LIMIT` binds `LIMIT`) | **Avoided** | Clauses allow no patterns, so no clause can introduce a name |
| "A program that overflows its stack immediately satisfies any contract" | **Avoided** | In Fastc a stack overflow ends the program with exit 101 (ADR 0117), and is never counted as meeting a contract |

## Decision

### 1. Syntax

```text
fn NAME(PARAMS) -> T
    requires EXPR        (zero or more, in order)
    ensures EXPR         (zero or more; `result` names the value returned)
{ … }   or   = EXPR

type NAME(FIELDS)
    where EXPR           (zero or more; fields by name)
```

- `requires`, `ensures` and `where` are keywords only in these
  positions: after a signature, before its body; after a record's
  fields. Elsewhere they stay ordinary names, so no program breaks.
- `result` is a name only inside `ensures`. A function with `ensures`
  may not have a parameter named `result`; the error says to rename it.
- `ensures` may read a `mut` parameter (ADR 0073) as its final value,
  and `old(x)` as its value when the function was entered (section 4a).
  A function returning nothing may have `ensures` only about its `mut`
  parameters.
- A function that can fail (`-> T fails E`): `ensures` describes the
  successful return only. A failure isn't a broken promise.
- Generic functions: clauses may use the type's interfaces (ADR 0119).
  Each instance is proved or checked separately.

### 2. What a clause may contain

A clause is a `bool` expression that only computes:

- the parameters (and `result` in `ensures`; fields in `where`), their
  fields, `.count()` of arrays and strings, indexing that is itself
  proved or checked, literals and module constants;
- arithmetic, comparisons, `and`, `or`, `not`, `if … then … else`;
- calls to functions the checker proves pure, by ADR 0117 section 4's
  rules (no I/O, no clock, no `print`, no logging, no C, no changing a
  variable), which may read but not build strings and arrays.

The checker refuses anything else, naming the operation. No patterns,
no `let`, no lambdas and no quantifiers ("for every i"): a property of
every element is a pure function with a loop, called from the clause.
A clause's own arithmetic is checked like any other expression: a
clause that overflows panics with the clause's location.

### 3. `requires`: proved at the call or checked there

At every direct call the checker tries to prove each clause, in order,
from the facts at the call (section 6), with the arguments in place of
the parameters:

- **proved:** nothing is emitted;
- **proved false:** a compile error at the argument, naming the clause
  and the value it found (`slot needs i < table.count(): 3 < 3 is false`);
- **otherwise:** the generated C checks it at the call, after the
  arguments are evaluated (in order, once each) and before the callee
  runs. A broken clause panics at the caller's line:
  `panic at app.fc:12: slot requires i < table.count(), but i is 3 and table.count() is 3`.

The check is at the call, not inside the callee, so the panic points at
the code that broke the contract and the caller's facts can prove it.

Inside the body, every `requires` clause is a fact from the first line:
the body is only ever entered with the clauses true, because every
direct call proved or checked them. The calls that can't be checked at
the call site are checked at entry instead:

- a function used as a value (ADR 0008): the value is a wrapper that
  checks the clauses, then calls the function;
- a function exported to C (`native_export`), an HTTP handler, a test,
  `main`, and a std.par work function: checked at entry.

So the fact holds on every path into the body. This is what section 4
of the security guidelines asks: a check is dropped only where it
provably can't fail.

### 4. `ensures`: proved at the return or checked there

At every `return` and at the end of the body, the checker tries to prove
each clause from the facts there, with the returned value as `result`.
A proved clause costs nothing; a clause proved false is a compile error
at the return; any other is checked before the function returns, and a
broken one panics at the return's line, naming the clause and values.

The caller then holds each clause as a fact about the call's result.
An `extern` function's `ensures` is always checked after the C function
returns, however simple: C is never trusted to keep a promise.

Checked `ensures` run in release builds too. A clause that is costly to
check (a pure function with a loop) costs that on every return; `fastc
explain contracts` lists every checked clause, so the cost is visible.
No build setting turns contracts off.

### 4a. `old(x)`

`old(x)` in an `ensures` clause is the value `x` had when the function
was entered. It is allowed only in `ensures`, and only on a `mut`
parameter (any other parameter can't change, so `old` would be the
same value and is refused with that reason). Its argument is a name,
not an expression: `old(account).balance`, not `old(account.balance)`,
so it is clear which value is kept.

```fastc
# Proposed syntax (ADR 0128): not implemented, not checked by any compiler.

fn withdraw(account: mut Account, amount: int)
    requires amount > 0
    requires account.balance - amount >= -account.limit
    ensures account.balance == old(account).balance - amount
    ensures account.limit == old(account).limit
{
    account = account with (balance: account.balance - amount)
}
```

- **Proved:** if every clause that reads `old(x)` is proved, nothing is
  kept and nothing is copied.
- **Checked:** the function keeps, on entry, only what the checked
  clauses read: the fields `old(x).f` they name, each a plain value
  copied once; a whole `old(x)` (an array, a string, a record compared
  whole) is kept as Fastc keeps any value, by sharing it (one reference
  count, ADR 0067) and copying only if the body changes it in place.
  The cost is listed in `fastc explain contracts`.
- **Facts:** a caller holds `ensures` clauses with `old(x)` as facts
  about the variable after the call in terms of its value before.
- **Failing functions:** on failure no `ensures` is checked, so what was
  kept is released without being read.

### 5. Record rules (`where`)

A `where` clause holds for every value of the type. It is proved or
checked wherever a value is made or changed: a constructor call,
`with`, a field assignment, decoding (JSON, a database row, a form;
a broken rule is the decoder's error, as a missing field is, not a
panic), and on return from `extern` code that fills the record. Reading
a field gives the rule as a fact. Rules may only read the record's own
fields, so changing one field checks only the rules that read it.

`where` on a `sealed` record (ADR 0062) proves the rule once inside its
module: outside, values can't be built or changed except through the
module's functions.

### 5a. Rules on view state (`where`), amendment 2026-12-21

A view's `state` takes the same `where` clauses as a record, after its
initial value:

```fastc
view Quantity(max: int = 100) {
    state count = 1 where count >= 1 and count <= max
    button(disabled: count <= 1, on.click: { count -= 1 }) { "−" }
    span { count }
    button(disabled: count >= max, on.click: { count += 1 }) { "+" }
}
```

- **What a rule may read:** the state itself, state declared before it
  and the view's parameters, under section 2's rules. Not `derive`
  values, which are computed from state after it is settled.
- **Where it is proved or checked:**
  - at the initial value, when the view first renders;
  - at the end of each handler that may write the state: a handler's
    writes are one change, so a rule may be broken in the middle of one
    and hold at its end. A child's handler that changes the state through
    a `mut` parameter (ADR 0130 section 4) is checked against the rule of
    the view that owns the state;
  - when state is read from the request (URL fields for a server view,
    local fields for a client view) or from a bound input: a value that
    breaks the rule is invalid input, handled as invalid input is today,
    falling back to the initial value. It is never a panic, because the
    user typed it. Showing the user why is UI6's `Draft[T]`.
- **Guards are facts.** A handler runs only when its button would be
  rendered and enabled (ADR 0076 section 3), so the button's enabling
  conditions are facts inside the handler. Above, `on.click: { count +=
  1 }` runs only when `not (count >= max)`, so `count + 1 <= max` is
  proved and no check is emitted. Remove `disabled:` and the same
  handler's check is kept, or refused at compile time if the prover
  finds a state where it must break.
- **A broken rule in a handler** is a bug in the handler, so it panics
  like any contract: a server view's request answers 500 through ADR
  0121's handler panics, and a client view changes nothing on the page
  and reports in the console, as both do today for any panic. The
  handler's writes are not kept.
- `fastc explain contracts` and ADR 0129's `fastc explain checks` list
  each state rule at each handler, proved or checked.

### 6. The prover

The prover is the checker's existing range analysis, extended. It is
deterministic, runs in time linear in the function, and its rules are
written in the guide, so an agent can predict whether a clause will be
proved:

- literals and module constants;
- integer intervals (ADR 0012), with refinement on `if`, `while` and
  `match` conditions, and on `requires` of the function being checked;
- affine facts over a variable and an array's count (ADR 0118):
  `0 <= i and i < xs.count()` from a range loop, a requirement or a
  branch;
- the callee's `ensures` and a record's `where`, as facts after the
  call or the read;
- `and` (both facts), and a clause equal to a fact already held.

**Facts end when their values can change.** A fact names variables and
array counts; it holds only while none of them can change. It ends at
an assignment to any variable it names, at `push`, `pop`, `truncate`,
`remove` or an in-place method on an array it names, when one of them
is passed as a `mut` argument (ADR 0073), and at any call that can
reach one through a `mut` parameter. Facts are kept only on values the
checker knows nothing else can change, as ADR 0012's analysis already
requires (immutable locals, or `mut` ones up to their next change). A
missed proof costs a check; a wrong proof can remove a needed check, so
every rule errs toward ending a fact.

There is no SMT solver, no search and no time limit: a clause the rules
don't prove is checked. This keeps builds fast and their results the
same on every machine. The rule set may grow in later ADRs; a clause
that becomes proved only removes a check.

### 7. What the checker reports

- `fastc explain contracts FILE [--json]`: every clause at every call
  site, return and record construction, as `proved` (with the rule
  used), `checked` or `refused` (with the error). `--require-proved`
  exits 1 if any clause is checked, for a CI that wants every clause
  proved. It changes no generated code.
- `fastc check --json-v1`: the compile errors, with the clause, its span
  and the values found.
- `fastc docs` and `fastc symbols`: clauses are part of a function's and
  a type's signature, in text and JSON.
- `fastc explain resources`: a dropped check names the contract that
  proved it.

### 8. What it doesn't do

- It proves no functional correctness the clauses don't state, and the
  checker proves only what section 6's rules reach.
- It makes no claim about time, memory or termination.
- It adds no modes, no `assume`, no way to turn a clause off, and no
  annotation that trusts a clause unchecked.
- It doesn't change the C backend, the runtime or the trusted base.

## Slices

| Slice | Content | Done when |
|---|---|---|
| K1 | `requires`: parsing (and the self-host parser port), the purity check, prove/refuse/check at calls, entry checks for function values and entry points, body facts feeding ADR 0012/0118, `fastc explain contracts`, formatter, docs, symbols, LSP hover, VS Code grammar, agent guide | Golden tests for each outcome (proved, refused, checked and broken, at 1 and many call sites) and for facts ending at every kind of change; debug builds keep every check a contract removed, as an assertion that panics if it fails; the golden suite with contract-based elision off and on gives the same outputs; a generator of random clauses and call sites whose "proved" verdicts never fail at run time; the bounds and overflow checks removed in `bench/loops` measured; a security review |
| K2 | `ensures`, `old(x)` on `mut` parameters, the facts callers gain, `extern` ensures checked on return | Golden tests including failing functions, `mut` parameters, `old` of a field, of a whole array changed in place (one copy, leak-free under the debug tracker) and of a proved clause (nothing kept); a security review |
| K3 | Record `where` rules, decoding errors, `sealed` interplay | Golden tests for every way a value is made or changed |
| K4 | Contracts on std functions where they remove checks or document rules (array access forms, std.par `chunk:`/`threads:`) | `fastc docs` shows them; no behaviour change except earlier errors |
| K5 | `where` on view state (section 5a) | Golden tests: a rule proved by a button's guard, the same handler checked without the guard, a rule proved false refused at compile time, an out-of-range URL field and bound input falling back to the initial value, a child's `mut` write checked against the owner's rule; a security review (URL input) |

Each slice is experimental first (ADR 0070) and is listed in
`fastc capabilities --json`.

## Alternatives considered

- **An SMT solver (Z3, cvc5) behind the checker.** Proves more, but
  adds a large native dependency, makes build time and outcome depend
  on solver heuristics and versions, and makes failures hard to explain
  to agents. Rejected for now; the rule-based prover can grow.
- **Rattle's model: obligations must be proved, in a proof language.**
  The strongest guarantee, and the reason Rattle needs AnTT, tactics
  and "twenty runs or more". Fastc's users write applications; a
  checked fallback gives the safety without the proof work.
- **Checks inside the callee only.** Simpler, but the panic points at
  the callee, and the caller's facts can never prove the clause.
  Entry checks are kept only where there is no call site.
- **Contracts off in release builds (as `debug_assert`).** Rejected: the
  body's facts would then be assumptions, and dropping checks on an
  assumption breaks memory safety.
- **Verification modes or a `[verification]` section in `fastc.toml`.**
  Rejected: one behaviour is easier to trust and to teach, and memory
  safety checks must never be optional. `--require-proved` is a report,
  not a mode.

## Risks

- **Soundness of dropped checks.** A fact used to drop a check must hold
  on every path. Section 3's entry checks cover the paths without a
  call site; debug builds verify every contract fact the C backend used
  (ADR 0067's pattern), and the golden suite runs with contract-based
  elision off and on, comparing outputs.
- **Cost of checked clauses.** Visible in `fastc explain contracts`;
  measured in K1 and K2 on `bench/loops` and the HTTP benchmarks.
- **Agents weakening contracts to get a build through.** The Rattle
  skill forbids it; Fastc's guide will too, and since an unproved
  clause is only checked, there is less reason to.

## Open questions for the owner

1. Decided 2026-12-21 (owner): `old(x)` is in, in K2 (section 4a).
2. Decided 2026-12-21 (owner): `--require-proved` stays a command-line
   flag of `fastc explain contracts`, not a `fastc.toml` setting. A CI
   job passes it; no project file can change what a build means.
3. Decimal money types are ADR 0086's; its Revision 3 says how
   contracts read them (decimal comparisons in clauses, decimal facts).

## Consequences

Fastc gains a way to state rules the checker holds every call to, with
no proof language and no build that fails only because a proof wasn't
found. Programs with contracts can be faster (fewer bounds and overflow
checks) and fail earlier (at compile time, or at the call that broke
the rule). Every language surface and tool listed in K1 changes, under
the language change contract.
