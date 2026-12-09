# Adaptive semantic planning

Status: research proposal, not an accepted language contract. No ML dependency,
new CLI profile, runtime change or optimization promotion is introduced.

## Boundaries

1. Facts describe typed HIR, with explicit scope, identity and assumptions.
   Unknown is distinct from false. Effects, escape, aliasing and ownership are
   independent dimensions; a read-only parameter is not necessarily nonescaping.
2. Candidate generation uses only established facts and accepted language
   semantics. Canonical lowering is always available.
3. A verifier checks each candidate against its actual input and lowering
   obligations, including cleanup, failure order, bounds and target features.
   A cost estimate is never a proof.
4. Profitability ranks verified candidates. Unknown costs select canonical
   lowering unless an explicitly experimental policy says otherwise.
5. Code generation consumes the verified plan. Unsupported combinations fall
   back, not silently weaken checks.

The current substring graph is a restricted structural analysis, not a general
effect system or independently verified storage planner. Its graph oracle tests
resolution, not the safety of the generated C.

## Control and explainability requirements

Normal compilation is offline, deterministic and independent of learned models.
No autonomous training, self-modifying optimizer, remote inference, telemetry,
or unbounded search. Research models, if ever approved, must be explicit opt-in,
immutable, inspectable decision rules with documented inputs and finite bounds.
Opaque models are out of scope. No automatic promotion or model replacement.

Every selected optimization must have a stable rule identifier, relevant facts,
verification outcome, resource limits and a reason for selection or fallback.
Explanations must describe actual decisions, not post-hoc approximations.
A future diagnostic interface should expose these records without changing
generated code. Missing facts, exhausted analysis budgets and unsupported
combinations must preserve canonical semantics. Deterministic work limits,
rather than wall-clock timeouts, govern optimization decisions.

Identical compiler version, source, target, options and pinned dependencies
must yield identical planning decisions. Native binary reproducibility is a
separate toolchain obligation. No optimization may weaken safety checks to
meet a cost target. Users must retain a canonical comparison mode and the
ability to disable experimental passes individually.

## Cost model

Keep units separate: compile nanoseconds, runtime nanoseconds, requested bytes,
peak RSS bytes, allocation count, generated code bytes and native binary bytes.
Energy is unknown unless measured with a documented method. Distinguish estimates
from observations, and missing measurements from zero. Use checked arithmetic;
overflow or incompatible target metadata invalidates an estimate.

Start with hard constraints (supported target, code growth, analysis work,
stack budget) and a deterministic ordering among feasible candidates. Do not
invent a universal weighted score. Profile-specific policies need documented
units, priorities and tie-breaking. Include canonical in comparisons.

Bound candidate enumeration and analysis work; avoid Cartesian products of
independent optimization switches. Recheck combined transformations, not only
each transformation in isolation. No recursive search without explicit limits.

## Evidence and learning

Collect paired canonical/candidate measurements with identical source, inputs,
toolchain, flags, hardware and environment. Record compiler commit, feature
schema version, candidate identity, correctness status, warmup, raw samples,
and uncertainty. Separate build and execution measurements. Retain failures and
regressions; never train solely on successful speedups.

Split training and evaluation by workload family, not repeated measurements of
the same program. Compare against canonical, simple deterministic heuristics
and an offline best-observed candidate. Report worst-case regressions and
out-of-distribution fallback, not just mean speedup.

Only after a deterministic baseline, adequate evidence and explicit approval,
investigate small offline-trained decision trees with inspectable rules. Models may rank verified
candidates but may not authorize transformations, alter language semantics,
execute arbitrary code or request network access. Pin model and feature schema
versions in artifact identity if they affect output. Reject incompatible or
malformed models. No model is required for normal compilation or execution.

## Delivery order

- A0: validate current borrowing and ownership experiments; resolve exhaustion
  semantics before default allocation elimination.
- A1: local escape/lifetime facts and bounded inline scalar collection candidate,
  with rejection and sabotage tests and canonical differential execution.
- A2: explicit plan verification and deterministic profitability for that one
  candidate; measure compile time, stack use, RSS, allocations and code size.
- A3: common evidence schema and matched benchmark corpus.
- A4: optional, separately approved offline learned ranking only if it beats simple heuristics on
  held-out workload families within explicit regression and compile-cost limits.

Modules, stable definition identities and self-hosting proceed independently.
Do not build a general ML framework, introduce mandatory training or delay
language functionality for this research.
