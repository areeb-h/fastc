# ADR 0016: Periodic reductions over virtual collections

Status: Proposed, experimental. Builds on ADR 0014 and 0015.

Recognize a top-level consecutive region: two empty local integer arrays,
one exclusive zero-based producer loop appending i % p and i % q,
a literal integer accumulator declaration, and a matching exclusive
zero-based consumer loop adding the product of corresponding elements.
Both loops must share an immutable bound. Reject any other array use or
mutation, including subsequent reads, escaping references and captures.
No other statements may be moved. No new syntax.

For positive p,q, L=lcm(p,q) is a period. For n>=0 the sum is
floor(n/L)*S(L)+S(n mod L). Accumulate period and tail together in one
pass. Bound p,q and L to 65536, and prove n*(p-1)*(q-1) fits signed i64
and the initial accumulator has sufficient positive room. This is
conservative; fall back when proof fails. Negative n is an empty range.
All terms are nonnegative and both modulo operations are defined.
Use unsigned arithmetic within proven bounds, then signed final addition.

Emit a guarded region before the array declarations, with the original
five statements in a private cleanup scope on failure. Declare the final
accumulator outside the guard; original arrays have no subsequent use.
Keep the original code in default builds (FASTC_SYMBOLIC=0).
Eliminated allocations can change resource exhaustion behavior; this is
an explicitly unresolved experimental semantic policy, not strict
equivalence in the presence of allocation failure. No default promotion.

Validate matcher rejection, emitted guard, independent numeric oracle,
on/off debug/release, and runtime fallback. Separate timing from existing
same-algorithm baselines. The optimization is not a general escape
analysis or a general loop fusion pass.
