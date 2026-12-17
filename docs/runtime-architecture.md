# Runtime architecture and ABI (RAA)

Status: proposed engineering plan, not a certified ABI or accepted language change.

## Existing contracts

The generated C runtime header exposes object layouts, type descriptors, checked arithmetic and a global allocator. Strings and arrays use reference counting and copy-on-write. An array created with up to 1 KiB of elements holds them in the same allocation as its header, one allocation instead of two; growing past that moves them to a block of their own, and the header never moves (2026-12-12, measured as 31.5 to 24.5 allocations per `std.http` request). A slice of 64 bytes or more is a view: its own header pointing into its root's elements or bytes, which it keeps alive (ADRs 0049 and 0050). A string view isn't NUL-terminated unless it ends where its root does, so a `cstr` argument copies it for the call. Parameters are borrowed and returned values owned. Native classifier export currently exposes version 1, borrowed ASCII input, scalar output, and explicit lifecycle. It is not a general stable foreign ABI. Continuation and research bridges also use the legacy lifecycle.

### Ownership checks on the engineering branch

Heap reference counts stay positive until the last release. Retaining a
finalized value or overflowing a count stops through the runtime panic
path. Fixed strings and shared empty maps keep their immortal headers.
The runtime validates a sum's tag against its descriptor before selecting
a variant. These checks assume accessible object storage and trusted
descriptors. They cannot validate an arbitrary foreign pointer.

On a resize or free, a region checks the caller's size against the
recorded size of each separately allocated block. This covers large
blocks and all blocks under the tracker. Smaller blocks in release
builds share chunks without individual headers. The region checks
alignment and containment within the used bytes of a chunk, which
cannot establish each block's exact boundaries. Nested regions forward
requests for outer allocations to their parent. Resizing a separate
block keeps its old entry until the root allocator succeeds.

Each open JSON array has one element descriptor from the first push
through the final take, including after a spill. Cancelling a resumable
decoder releases pending elements in place and drops existing spills.
It leaves the caller's open arrays intact and creates no temporary result
arrays. Normal decoding and parse errors still use the ordinary take path.

## Design rules

- Preserve source semantics, failure ordering, checked arithmetic and ownership.
- Separate internal generated calling conventions, compiler/runtime contracts and external foreign interfaces.
- Keep legacy lifecycle entry points working. Do not change object layouts or exported signatures silently.
- Infer capabilities conservatively; unknown operations require the runtime. Never infer absence of allocation from scalar return types alone.
- Debug builds retain tracking. Release builds should link only required services.
- Do not introduce per-call context overhead for functions that do not need it.
- Context isolation requires allocator provenance and explicit lifetime rules; merely replacing globals with TLS is insufficient.
- No concurrency safety claims until reference counts, allocator state, scheduler and cross-thread ownership are audited.
- Foreign pointers, errors, panic containment, version negotiation and ownership must have explicit contracts.

## Work packages and exit criteria

| ID | Work | Acceptance evidence |
| --- | --- | --- |
| RAA1 | Inventory runtime symbols, layouts, flags and callers | Checked inventory including continuation, partition, exports and research |
| RAA2 | Lifecycle compatibility | Legacy explicit tracking and release paths tested, leak exit 70 retained |
| RAA3 | Capability inference | Conservative typed analysis, transitive calls, unknown fallback, differential tests |
| RAA4 | Lifecycle elision | Allocation-free release omits heap initialization; debug and partition behavior preserved |
| RAA5 | Context design | Allocator provenance, object lifetime and context ownership ADR before layout changes |
| RAA6 | Context implementation | Independent contexts and cross-context misuse tests |
| RAA7 | Concurrency | Scheduler and ownership audit, stress and race testing |
| RAA8 | External ABI | Versioned narrow interface, explicit error and panic contract, compatibility tests |
| RAA9 | Resource regression | Scalar, collections, allocation, concurrency and embedding measurements |
| RAA10 | Certification | Full gate, ABI consumer tests, documented limitations |

## Migration

First preserve the existing lifecycle and establish executable regression tests. Next introduce conservative capability inference behind a proof boundary; partitioned builds retain initialization until whole-program evidence is available. Context and object layout changes require a separate accepted ADR. External version 1 classifier exports remain unchanged unless a documented migration is approved.

## Current evidence

RO3 at 376eb2b reduced rounding text/data/bss to 5283/728/64 bytes but broke explicit tracking in non-debug runtime builds. The lifecycle split at 9809335 restores the legacy implementation and selects separate release entry points. Its full consumer validation is pending. No general runtime-free, isolated-context or thread-safe ABI claim is established.
