# ADR 0019: Periodic producer–consumer evaluation

Status: Experimental, opt-in (FASTC_SYMBOLIC).

A first implementation may fold a top-level region of three consecutive
statements: an empty mutable integer array, a zero-based exclusive range
with a single push of induction variable modulo a positive literal, and
a direct print of an eligible integer pipeline reduction. The range end
must be an integer literal or an earlier immutable local bound to an
integer literal. No array references outside the region. The existing
typed pipeline planner establishes purity and totality of map/filter
stages; reject any other consumer.

Interpret one period (at most 65536 elements) using checked integer
operations and exact predicate semantics, independently of C lowering.
Use widened i128 prefix sums and extrema, including the empty prefix.
For N=max(end,0), split into complete periods and a remainder. Verify
every original checked reduction prefix fits signed i64: the extrema of
complete-period prefixes occur in the first or last complete period
because each period starts at an arithmetic progression of sums.
Also verify the tail prefixes. If any arithmetic or prefix proof fails,
retain original execution, preserving its diagnostic and source line.
No speculative execution or overflow cancellation. Bound compile-time
work by limiting the number of stages and period size.

Emit a guarded constant-result branch and an ordinary materialized
fallback. Keep the array's nullable ownership slot in the original
function scope; fallback allocates and runs the original producer and
consumer; successful folding prints the computed scalar via the normal
print lowering. Preserve the original consumer statement's source line.
Allocation failure equivalence remains unresolved (ADR 0018).
No claim that arbitrary data or runtime-variable lengths can be folded.
Future work: dynamic length period summaries, general virtual producers,
non-print consumers and a reusable semantic interpreter.
