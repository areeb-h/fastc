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
