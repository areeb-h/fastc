# ADR 0129: Every check accounted for: a check report, and certificates re-checked by an independent checker

- **Status:** Proposed 2026-12-21; slice C0 done 2026-12-24 (the
  inventory in `docs/optimization-inventory.md`, and the switches, debug
  re-checks and sabotage tests ADR 0012's facts lacked). The command, the
  certificate format and the checker below are proposed, not implemented.
- **Date:** 2026-12-21
- **Builds on:**
  - ADR 0012 (checks the compiler proves can't fail), ADR 0118 (affine
    indices, checks per block, `restrict` behind an overlap test) and
    ADR 0124 (loop nests, masks, element counters): the places that drop
    checks today, listed in `docs/optimization-inventory.md` and switched
    by the variables in `crates/cli/src/fact_use.rs`;
  - ADR 0067 (the ownership facts O2–O4 use);
  - ADR 0096's NIR verifier (`crates/nir/src/verify.rs`), which already
    re-proves each `Check::Proven` fact from its rule on the IR alone;
  - ADR 0128 (contracts, proposed), whose clauses become facts;
  - the security guidelines, section 4 (a check is dropped only on a
    proved fact, with a negative test and verification in `--debug`
    builds) and section 8 (code that omits checks is reviewed).
- **Prompted by:** ideas 1 and 4 of `docs/research/rattle-study.md`: name
  the trust base, and let a small checker re-check what a large,
  untrusted component decides.
- **Security review:** required before any slice merges.

## Summary

Two things, one per audience.

1. **`fastc explain checks app.fc [--json]`** lists every run-time check
   the language promises in a program: each bounds, overflow, division,
   shift and NaN check, each ADR 0128 contract clause and each `assert`.
   For each check it says whether it was **removed** (which rule, which
   facts) or **kept**, and for a kept check, what is missing and what
   source change would remove it. A person auditing a service sees
   every place it can still panic. An agent sees which one line would
   prove a hot loop safe.
2. **Certificates.** Every removed check carries a certificate: the rule
   used, the site and the facts with where each came from. A small,
   separate checker re-proves each certificate from the checked program,
   using only the rule's definition in this ADR. **The emitter omits a
   check only if its certificate is accepted.** A rejected certificate
   keeps the check, so a bug in an analysis costs speed, not safety, and
   debug builds and `fastc test` report the rejection as a compiler bug.

Today the analyses that remove checks are trusted: if one is wrong, the
program loses a check it needed. After this ADR they are untrusted
proposers, and the trusted part is the certificate checker, a few
thousand lines written from rules on paper instead of the analyses'
tens of thousands.

## Context

### What exists today

- **Check removal.** Range loops (ADR 0012), affine indices, overflow
  checked once per block and `restrict` element pointers (ADR 0118),
  loop nests, masked indices and element counters (ADR 0124), and
  non-negative and float-range facts (`crates/emit_c/src/facts.rs`).
  Each has an environment switch: `1` where the facts prove it safe,
  `0` off, and `all` with no proof, which exists only for the sabotage
  tests showing that a wrong fact is caught.
- **Dynamic verification.** Most removals are re-checked in `--debug`
  builds (`#ifdef FC_DEBUG`), which report a violation as a compiler
  bug. This only catches inputs the tests run.
- **Explanations.** `fastc explain resources --facts` lists retains,
  releases and copies with reasons. Nothing lists checks.
- **The NIR verifier** re-proves facts from their rules, but only for
  NIR, which the shipped compiler does not use.

### What Rattle does, and what we take

Rattle does not trust its borrow checker or its proof generator: a
small kernel re-checks what they produce. We take that shape, an
untrusted producer and a small trusted checker, without a proof
assistant. Fastc's rules are a fixed, short list (an index in a range, a
sum that fits, two arrays that don't overlap), so each can be re-checked
by a direct procedure. We don't claim Rattle's end-to-end guarantee: the
C compiler, the runtime, rustc and the emitter's handling of an accepted
certificate stay in the trust base, and the documentation says so.

## Decision

### 1. Which checks are counted

Every check whose failure the language defines as a panic or a typed
failure:

- **bounds:** array and string indexing, slicing, and the std operations
  that panic on a position out of range;
- **integers:** overflow of `+`, `-`, `*`, negation and narrowing
  conversions; division and remainder by zero and `MIN / -1`; shift
  amounts out of range;
- **floats:** the NaN checks on comparisons that `facts.rs` can remove;
- **contracts** (ADR 0128): each `requires`, `ensures` and `where` clause
  at each place it applies;
- **`assert`** (ADR 0052), counted but never removed by this ADR.

Ownership checks (O2's snapshots, O3's moves, O4's reuse, regions,
blocks) are not run-time checks the program can see fail. They join the
certificate scheme in slice C4, not the report's panic list.

### 2. The report

`fastc explain checks app.fc` reads saved source, like the other
`explain` commands, and runs nothing. For each function it gives:

```text
fn window(xs: [int], j: int) -> int    3 checks: 2 removed, 1 kept
  12:9   xs[i]      bounds    removed  range-index: i in 0..xs.count(), xs not resized in the loop
  13:13  xs[j]      bounds    kept     no fact that 0 <= j < xs.count()
                                       would remove: requires j >= 0 and j < xs.count()  (ADR 0128)
  15:5   s / n      division  removed  nonzero: n >= 1 from the guard at 11:5
```

- **"Would remove"** is a suggestion only where one rule needs exactly
  one missing fact. It names that fact as source the program could
  contain: a guard, a range loop `for i in 0..xs.count()`, a narrower type, or a
  `requires` once ADR 0128 exists. It is never applied automatically.
- **`--json`** writes `fastc.checks.v1`: per check, the site, the kind,
  `removed` or `kept`, the rule and facts or the missing fact, and the
  suggestion. Totals per function and per program.
- **Panic-reachable functions.** A program-level list of every function
  with a kept check, and whether a route handler, `main` or a worker can
  reach it, so a bank can review "every place this service can panic"
  as one list.
- **`--deny-kept NAME`** exits 1 if the named function, or anything it
  calls, keeps a check of a listed kind. It's a CLI flag for CI, like
  ADR 0128's `--require-proved`, and never a project setting that changes
  what a program means.
- Under `FASTC_*=0` or the canonical profile the report shows those
  checks as kept, with the switch named as the reason.
- **Other ways to fail, listed apart.** A function with no kept check
  can still fail. The report lists those separately, per function, so
  "no checks kept" is never read as "can't fail":
  - **typed failures:** the errors it raises or passes on (`fails E`),
    which the program handles by design;
  - **outside code:** calls to C through `extern`, and std functions
    that do I/O or talk to a database or the network;
  - **not covered:** running out of memory and stack overflow, which
    any function that allocates or recurses can hit. The report names
    them once per program instead of guessing per function.

The report reads the same decisions the emitter makes, from one list
(section 3), so it can't disagree with the C. A test counts the checks
in the emitted C of every golden and compares the count with the
report's entries.

### 3. Certificates

Each analysis that wants a check removed records a certificate:

```text
cert 17: range-index
  site    12:9 xs[i]                     (HIR expression 4411)
  loop    11:5 for i in 0..xs.count()    (loop 3)
  facts   i: 0 <= i < bound              from the loop header
          bound == xs.count() at entry   from the loop header
          xs not resized in loop 3       from the loop body
          i not assigned in loop 3       from the loop body
```

Facts are of a few kinds only: an integer range, an equality between a
local and a count, "not changed in this region" (a local, an array's
count, an array's identity), "these arrays don't overlap" and, under
ADR 0128, "this clause holds here". Every fact names its source: a loop
header, a guard, a type, a literal, a contract, or an earlier
certificate (which must itself be accepted).

### 4. The certificate checker

- **Separate.** A new crate, `crates/certify`, depending only on the
  checked HIR's types (`fastc_check::hir`), not on
  `crates/check/src/analysis.rs`, the ownership analysis or
  `crates/emit_c`. It has its own small interval arithmetic and its own
  walk for "not changed in this region".
- **Written from this ADR's rules**, one procedure per rule, each
  starting with the rule's text as a comment. A rule this ADR doesn't
  define is rejected.
- **Small.** A budget of 3,000 lines of Rust, including its rule
  procedures, enforced by a test like the 1,000-lines-per-file rule.
- **Fail-safe.** It answers accept or reject per certificate. The
  emitter takes a set of accepted certificate ids and omits only those
  checks. It has no other path to omitting a check: the `FactUse`
  switches select which analyses propose, not what is omitted.
- **Fast.** Each certificate is checked in time linear in the region
  it names, and a region's summary ("what this loop changes": the
  locals assigned, the arrays resized or replaced) is computed once and
  shared by every certificate that names it. Without that, a thousand
  checks in one large loop would each walk the loop, which is quadratic.
  A benchmark of thousands of checks in one large function is part of
  the cost measurement. It runs in every build (debug, fast and release) and in
  `fastc check`. Its cost on the self-host sources and the goldens is
  measured and kept under 3% of `fastc check`'s time, or the slice
  doesn't merge.
- **Loud in development.** A rejection keeps the check in every mode.
  In `--debug` builds, `fastc test` and the gate it is also an error
  naming the certificate and the failed premise, since an analysis
  proposed something false. In release builds it is a warning
  (`fastc build --json` reports it), so a user's build never fails
  because of a compiler analysis bug.

Debug builds keep their dynamic re-checks (section 4 of the security
guidelines). Certificates check that the reasoning holds for every
input; the dynamic checks catch an emitter that omits the wrong check.

### 5. Proving the checker catches wrong facts

Every `all` sabotage mode in `fact_use.rs` makes an analysis propose
removals it can't prove. With certificates, each such proposal must be
**rejected**, and the program must behave as with the switch `0`. That
turns the existing sabotage tests into a test of the checker: under
`all`, the golden suite's outputs and panics must match the canonical
profile's, and every rejected certificate is listed. Mutation tests
also change each rule procedure in the checker (an off-by-one in a
bound, a skipped premise) and require a test that fails.

### 6. What it doesn't do

- It doesn't search for proofs: it checks the ones the analyses offer.
  More removals come from better analyses or contracts, not from here.
- It doesn't use an SMT solver or a learned model. A solver is a large
  trusted component; a learned model can't justify anything.
- It doesn't remove `assert` or ADR 0128 clauses the prover couldn't
  prove.
- It doesn't check the C compiler. Differential builds (GCC and Clang,
  `-O0` and `-O3`, the canonical profile) stay the evidence there.

## Slices

| Slice | Content | Done when |
| --- | --- | --- |
| C0 | Inventory: every removal kind in `docs/optimization-inventory.md`, with its negative test, its debug re-check and its sabotage test, or the gap. Fill the gaps first | A table in the inventory; every removal kind has all three, or an item in docs/next-batches.md |
| C1 | `fastc explain checks [--json]`, read-only, no change to generated C | Every check kind in section 1 reported on the goldens; the C-count test passes; agent guide, recipes and `fastc capabilities --json` updated per the language change contract |
| C2 | Certificates and `crates/certify` for the ADR 0012, ADR 0118 and ADR 0124 rules; the emitter omits only accepted checks | Every `all` sabotage mode rejected with goldens unchanged; mutation tests; cost under 3%; the benchmarks of ADR 0118 and ADR 0124 unchanged within noise; security review |
| C3 | "Would remove" suggestions and `--deny-kept` | Each suggestion, applied to its golden, removes the check (a test applies them) |
| C4 | Ownership facts (O2–O4, regions, blocks) as certificates | O2–O4's sabotage tests rejected; security review |
| C5 | ADR 0128 clauses: contract facts are certificates from contracts' first slice | ADR 0128 K1 emits certificates; proved-false clauses report the values that break them |

C0 and C1 change no generated code and can land first. C2 changes which
checks the shipped compiler omits, so it needs the full gate, the
security review and the benchmarks.

## Alternatives considered

- **Keep trusting the analyses, with tests and debug re-checks.** That's
  today. It catches only inputs the tests reach, and every new analysis
  adds trusted code.
- **A proof assistant, as Rattle does.** End-to-end and machine-checked,
  but it needs proofs written in another language, a large build and
  experts. It's the wrong cost for application code.
- **An SMT solver.** Rejected for the reasons in ADR 0128: a large
  trusted component, answers that vary with versions and timeouts, and
  failures that are hard to explain.
- **A learned model choosing optimizations.** Fastc's removals are
  proofs, not cost guesses, and GCC or Clang make the cost decisions
  (inlining, unrolling, vectorization). A model can't justify a removal.
  Profile-guided builds (docs/next-batches.md 11.1) are the measured way
  to tune the C compiler's choices.
- **Write the checker in Fastc.** It would add diversity, but the
  checker runs inside the Rust compiler on every build. A Fastc port in
  `compiler/`, checked against the Rust one like the other self-host
  ports, can follow once ADR 0097's checker port reaches the HIR.

## Risks

- **Not truly independent.** The same project writes both sides. The
  checker is written from this ADR's rules, not from the analyses'
  code, and the sabotage and mutation tests check it, but a shared
  misunderstanding of a rule can sit in both. An outside review (B10
  10.5) should cover the rules.
- **Speed lost to rejections.** A correct removal the checker can't
  confirm keeps its check. The gate's benchmarks catch that.
- **Cost.** The 3% budget may force simpler rules; the rules are kept
  deliberately few.
- **Wording.** "Certified" is not "proved end to end". Documentation
  must name the trust base: rustc, the checked HIR the checker reads,
  the checker, the emitter's omission of exactly the accepted checks,
  the runtime and the C compiler.

## Open questions for the owner

1. Should a rejected certificate fail release builds too, instead of
   warning? Failing is stricter. Warning means a user's build never
   breaks for a compiler analysis bug, and the program is still safe
   because the check stays.
2. `--deny-kept` takes function names. Should it also take a route
   (`--deny-kept "GET /accounts/:id"`), to fit services?

## Consequences

- The trusted part of check removal shrinks from the analyses to one
  small crate with written rules.
- New analyses can be added more freely: one that proposes wrongly
  costs speed, not safety.
- Auditors and agents get one list of every place a program can panic,
  and what would remove each one.
- Each `explain` output, the agent guide and the recipes gain a section,
  per the language change contract.
