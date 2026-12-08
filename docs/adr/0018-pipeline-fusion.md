# ADR 0018: Integer collection pipeline fusion

Status: Proposed, experimental.

Start with an integer array followed by filter and reduce. Fuse only when
the filter predicate is total, pure, and allocation-free, and the starting
value is a literal integer. Allow checked reduction arithmetic in its
original selected-element order. Moving the reduction across future
predicate evaluations is then safe with respect to ordinary checked
failure, because those evaluations cannot fail or have effects.

Initially accept predicates built solely from integer literals, the
predicate parameter, integer comparisons, and boolean connectives.
Accept a reduction body consisting of integer addition of its two
parameters, preserving checked addition and source location. Require
ordinary i64 array representation; do not read narrowed arrays as i64.
The source expression is evaluated once before the traversal, in both paths.

Keep the original materialized path available under FASTC_SYMBOLIC=0.
As with ADR 0016, eliminated allocations may affect resource exhaustion;
no default promotion until the policy is settled. No general map fusion
until we can prove that the mapping expression is total and effect-free.
No reassociation, early termination, or parallelization.

First implement a typed candidate recognizer and rejection tests.
Then lower it through the shared semantic planner and existing ownership
mechanism, and verify generated code and independent on/off results.

### Pipeline fusion checkpoint

Full gate at 109b7ef passed: 530 native / 528 sanitized runtime checks, eight GCC and Clang golden tests; growth arrays 2.3–3.1x, maps 3.2–4.9x, strings 3.1–3.2x. This validates shared local-reference escape checks (45556a5) and pattern/catch definitions (109b7ef), following the earlier full gate at d0c1e5b. ADR 0018 (2f3bde8), a333d6e typed filter/reduce recognition, 1a9303a fused lowering, and 28113db differential tests subsequently passed the full gate at 28113db: 530 native / 528 sanitized checks; nine GCC and Clang golden tests; arrays 1.8–2.1x, maps 3.2–4.8x, strings 3.0–3.2x. Four eligible and two rejected cases matched independent expectations in both modes. Restriction: existing ordinary i64 array local, literal integer seed, total predicate whitelist, ordered checked addition. Materialized branch currently releases the filtered temporary at the end of the fused expression rather than the original surrounding statement; successful elimination and this lifetime difference leave resource exhaustion semantics unresolved. No default promotion. b0095e1 adds a 10M-element filter benchmark, c5a7b4b enables it in symbolic.sh; expected output 372500000, theoretical 40 MB intermediate element payload eliminated. ba0efd2 adds checked overflow equivalence including exact exit status/stdout/stderr. New tests and benchmark pending. Next gate and BENCH_RUNS=30 bash bench/symbolic.sh pipeline_filter. No performance claim yet.
