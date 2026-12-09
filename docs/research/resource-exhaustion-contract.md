# Resource exhaustion contract — R1 proposal

Not an accepted ADR. Existing semantics remain unchanged pending review.

## Observed baseline

runtime/src/alloc.c routes failed nonzero allocations and resizes through
fc_panic. Zero-size allocation returns NULL; zero-size resize frees.
The debug tracker measures requested live bytes and peak bytes, and its
resize allocates a new block before releasing the old one. Linux large
allocations use rounded mappings and MAP_NORESERVE. OS termination under
memory pressure is not necessarily interceptable by the runtime.

## Proposed distinction

Semantic failures (overflow, bounds, explicit panic, typed errors and
specified collection limits) retain their ordering and diagnostics.
Physical allocator exhaustion is an execution-environment failure, not
a portable prediction of the source program. A legal representation change
may avoid physical exhaustion, but must not reorder semantic effects on
successful execution or introduce unchecked memory accesses.

Do not promise identical physical OOM locations across layouts, allocators,
debug/release or machines. Do not use this distinction to waive explicit
resource contracts. Until an ADR accepts this policy, affected optimization
graduation remains blocked.

## Explicit budgets (future)

Define a deterministic logical charge model independently of physical
allocation and optimization. A budget must state unit, scope, charge point,
release policy, overflow handling and exhaustion outcome. Logical operation
budgets and logical live-byte budgets are distinct. Physical RSS, allocator
metadata, stack, foreign allocations and OS overcommit are not equivalent
to logical bytes. No budget syntax or catchable exhaustion is accepted here.

## Validation plan

1. Inventory all allocator entry points and size arithmetic, including
   large mapping rounding, collection growth, tracker overhead and FFI.
2. Introduce a test-only allocator wrapper that fails a chosen nonzero
   request; preserve old storage on failed resize. No production fault
   injection environment variable is needed.
3. Test zero-size operations, allocation and resize failure, overflow,
   nested values, partial construction and failure diagnostics in subprocesses.
4. Independently compare successful output and semantic failure order.
   For physical fault injection, test each execution strategy's safety
   contract rather than equating allocation ordinal across strategies.
5. If logical budgets are later accepted, compare identical logical charges
   and exhaustion points across optimized and reference execution.
6. Record requested bytes, peak live bytes, allocation/resize/free counts
   separately from physical RSS and debug tracker overhead.

## Immediate audit candidates

Linux big_len and big_reserve contain size rounding/addition that require
a demonstrated upper bound or checked arithmetic. Tracker counters and
resize transient peaks need documented measurement semantics. These are
audit candidates, not confirmed reachable vulnerabilities.

## Exit

Accepted ADR, independent failure tests and sabotage evidence before
graduating allocation-changing passes. Continue module design in parallel.
Remote validation is currently blocked; this proposal changes no runtime.
