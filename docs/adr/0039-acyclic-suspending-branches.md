# ADR 0039 — Acyclic branches across suspension

Status: experimental source runner; no production/module ABI change.
Date: 2026-12-10.

## Decision

Preserve source `if`/`else` while fusing supported calls, then lower branching
functions to a separate acyclic continuation graph. Straight-line functions keep
the existing compact-frame emitter. Each graph node evaluates one checked value,
prints, suspends, selects an edge, jumps to a join, or completes. All edges point
forward; loop backedges and early arm returns are rejected.

Use canonical value layouts, expression helpers, retain/release functions and
formatting from ADR 0035. The graph flattens expression evaluation in source order
only for helper construction, not execution: the runtime follows selected edges.
A condition is evaluated once into a fresh bool local. Comparisons, `not`, `and`
and `or` use canonical expression emission, preserving short-circuit behavior.
Unsupported calls within conditions remain rejected.

```mermaid
flowchart TD
 C["Evaluate condition once"] --> D{"Choose edge"}
 D -->|True| T["Then arm; may suspend"]
 D -->|False| F["Else arm; may suspend"]
 T --> J["Join with common initialized values"]
 F --> J
 J --> N["Continue or complete"]
```

## Initialization and ownership

Verify each read against the intersection of initialized locals from every
incoming edge. A declaration initializes a slot once on a path. Verify branch
condition types, forward edge targets and node bounds. A value initialized only
in one arm cannot be read at the join. Source lexical scopes are still checked
before fusion; the graph verifier checks the emitted representation independently.

For this first graph path, keep all locals in aligned canonical frame fields,
with an initialized flag for each scalar or owning value. At runtime, reject a
read of an uninitialized field or a repeated binding. Entry checks require the
scheduler's resume PC to match the saved frame PC. Suspension saves the selected
continuation edge. Cancellation can occur in ready/waiting states and releases
only initialized managed owners; repeated generated cleanup is safe.

Retain aliases on this graph path rather than using a global last-read heuristic
across branches. Each alias has an owned reference and canonical cleanup.
Conservatively keep initialized owners until completion/cancellation, including
locals from completed arms. This may enlarge frames and delay deallocation;
per-edge release, scope-exit compaction and graph liveness remain optimization
work. Built-in managed values have no user finalizers or external handles here.
The old straight-line path retains its existing storage/transfer optimizations.

## Bounds and unsupported constructs

Fusion uses one shared 4,096-statement budget across nested arms/calls, rather
than counting only the current outer block. The graph caps 4,096 locals and
helper evaluations, 8,192 nodes and branch nesting at 64, including nesting introduced by inlined calls. Source call depth and
value/type validation keep their existing limits. Exponential branch-call
expansion fails closed. No arbitrary effect is moved out of a selected arm.

Loops, mutation, recursion, early returns inside an arm, typed-error propagation,
match/optional control flow and a permanent child-frame call ABI remain pending.
A value-returning function may contain supported joined branches before its
terminal return; returning independently from each arm is not implemented.

## Validation approach

`branches.fc` exercises both arms on separate calls, nested branches, a join,
managed records/arrays/strings, an absent else, an unselected wait, and a guarded
division that must not execute because `and` short-circuits. Exact output exposes
wrong-arm execution and incorrect joining. The cancellation fixture constructs
different managed owners on each path, cancels before execution and after all
five reached waits, repeats cleanup, and also runs to completion with allocation
tracking enabled. No scheduler/runtime implementation change is required.

Negative graph tests reject a join read initialized on only one predecessor,
backedges, invalid targets and repeated initialization. A source regression
rejects exponential arm expansion. Native fixtures extend the matrix to 19 x two
compilers x debug/optimized/ASan+UBSan = 114 executions. No benchmark, frame-size
achievement or full release certification is claimed.

The graph native cancellation driver also forks isolated invalid-resume cases:
a mismatched checkpoint and a forged matching PC that skips an argument binding
must both abort before an uninitialized branch condition is read.

Completed evidence: 152 development tests, 114 native executions, four scheduler
lifecycle checks and 16 module tests per compiler passed. Emitter all-target
Clippy passed. LeakSanitizer is disabled under host tracing; ASan/UBSan and Fastc
allocation tracking remain enabled. Forward analysis discards consumed incoming
facts, rather than retaining initialization sets for already processed nodes.
