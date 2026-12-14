# ADR 0066: Systems and memory foundations

- **Status:** Direction accepted 2026-12-13: the shared ownership
  analysis, the strategies of section 2 and the order of slices. S1
  (RI0) is implemented, ADR 0067's O1 gives the first, observational
  `explain resources`, S2's `borrow` is implemented as ADR 0067's
  O2b (experimental), and S5's regions as its O5 (experimental, with
  reference counts kept: O5 revises section 5's "none of them is
  reference-counted" and its exit check to "counts unchanged"), and
  S7's owned blocks as its O6 (experimental, with `memory.alloc(T, n)`
  taking the type as an argument, and no `alloc_uninit`); nothing else
  here is. Each slice's details and syntax are accepted in
  its own revision of this ADR, with RI0's measurements (ADR 0059),
  before its code.
- **Date:** 2026-12-13
- **Builds on:** ADR 0042 (C interop: handles, `ffi`, `ptr`), ADR 0006
  (sized integers), ADRs 0035–0037 (ownership in continuations), ADR
  0049 and 0050 (slices and views sharing their source), ADR 0053
  (capabilities in `fastc.lock`), ADR 0059 (resource efficiency, RI0 and
  RI2), ADR 0062 section 6 (scoped values), ADR 0064 section 4 (removing
  copies and counts), ADR 0065 (levels), the
  [resource exhaustion contract](../resource-exhaustion-contract.md), the
  [concurrency contract](../concurrency-contract.md) and
  `runtime/include/fastc/alloc.h`.

## Context

A review proposed making manual memory control part of the language,
not something reached only through C: several allocation strategies in
one program, scoped regions, pools, explicit layouts, memory mapping, an
unsafe boundary, resource contracts checked by the compiler, and
`fastc explain --resources`. Its aim: write a cache engine, a database's
storage layer or an AI runtime in fastc, rather than in C wrapped by
fastc. Its philosophy: automatic by default, explicit when necessary,
unrestricted when deliberately requested, verified wherever possible.

What fastc has on 2026-12-13:

| Proposal | Today |
| --- | --- |
| Automatic memory | Reference counting with copy-on-write for arrays, strings and maps; records of scalars are C structs passed by value. No garbage collector. |
| Stack allocation | Scalars and records of scalars, decided by the compiler, not the programmer. |
| An allocator interface | `FcAlloc` in `alloc.h`: one function and a context, so the runtime can already allocate from something other than `malloc`. Nothing in the language selects one. |
| Detecting misuse | At run time only, in `--debug` builds: the tracker catches leaks, double frees, wrong-size frees and writes past a block. |
| Raw memory | Only through C (ADR 0042): `ptr` handles with a declared destructor, calls marked with the `ffi` effect. |
| Layout | Compiler-chosen. Narrow layouts (ADRs 0028–0031) depend on that freedom. |
| Scoped lifetimes | None. ADR 0062 section 6 forbids transactions, cursors and secret memory until a scoped-values ADR exists. |
| Ownership facts | ADR 0035's final-read transfer for continuation frames; `FASTC_OWNERSHIP_TRANSFER` for straight-line literals (since replaced by ADR 0067 O3's moves at the last use); the parameter-escape classifier in `research/`, which is not a proof. |
| Explaining resources | ADR 0059's RI2, accepted, not implemented. |

Three things in the proposal need correcting before they become decisions:

- **Static detection of every misuse of `alloc` and `free` is not
  available for an unrestricted API.** Use after free, double free and
  leaks along every path are decidable only when the type system makes
  a block a value that must be used exactly once, or when the program
  is proved. This ADR uses the first approach.
- **Resource contracts can only promise what the compiler decides.**
  Allocations, reference-count operations, copies and blocking calls
  are decided when compiling. Stack bytes are known only after the C
  compiler, and timings never are. A contract therefore names only the
  first kind of fact.
- **The comparison with C, Rust, Zig and Go is a direction, not a
  result.** FastCache written entirely in fastc is a target. Its
  performance is claimed only once measured under ADR 0064 section 10's
  rules.

## Decision

### 1. One ownership and lifetime analysis, shared

Everything below rests on one analysis, decided in its own ADR (the
ownership foundation, [ADR 0067](0067-ownership-foundation.md)), which also serves ADR 0064 section 4 and ADR
0062 section 6. That ADR has to deliver, per function and as facts the
checker and emitter both read:

- for each value: unique or possibly shared, and where it is last used;
- for each parameter: only read (borrowed), retained, or consumed;
- for each value: whether it escapes a scope, through a return, a
  store, a capture or a send to another worker;
- for each path: which owned values are still live at its end.

It extends ADR 0035's final-read and live-bit machinery rather than
adding a second model. Its facts are reported by `fastc explain
resources` (section 9) before any later slice relies on them.

### 2. Strategies, from automatic to unchecked

| Strategy | Who decides | How misuse is caught | Slice |
| --- | --- | --- | --- |
| Reference counting, copy-on-write | The compiler | Can't be misused | Today |
| Borrowed parameters, reuse in place | The compiler, from section 1 | Can't be misused | S2 |
| Regions | The programmer picks a scope | Escape refused when compiling | S5 |
| Pools | The programmer | Stale handles detected at run time, as none | S6 |
| Owned blocks (manual heap) | The programmer | Leak, double free, use after free refused when compiling; bounds checked | S7 |
| Mapped memory | The programmer | Bounds checked; lifetime by reference count | S4 |
| Static storage | The programmer | A fixed size; no allocation after start | later |
| Raw memory | The programmer, inside `unsafe` | Not caught: the programmer's responsibility | S9 |

A program mixes them freely. A value from one strategy passed to code
that doesn't know about it behaves like any other value of its type,
or is refused with an explanation. It is never silently copied.

### 3. Borrowing, inferred and checkable (S2)

Parameters that a function only reads are borrowed: neither retained nor
released (ADR 0064 section 4). The analysis infers this. Writing
`borrow` on a parameter asks the compiler to check it, and is an error
when the function retains, stores or returns the value:

```
fn lookup(cache: borrow Cache, key: str) -> Value? { … }
```

`borrow` changes no meaning. Removing it from a correct program changes
neither behaviour nor generated code. No lifetime annotations: a value
that must outlive a call is retained, as today.

### 4. Memory mapping (S4)

`std.memory.map(path) -> [byte] fails IoError` maps a file read-only and
returns it as a slice whose source is the mapping. ADR 0049's sharing
rules apply unchanged: slices of it share it, the last release unmaps it
(an ADR 0042 handle with `munmap` as its destructor), and reads are
bounds-checked. Writable mappings need an explicit `flush` and a defined
answer to a failed write-back, so they wait for a later revision.

### 5. Regions (S5)

```
region scratch {
    pixels = [0u32].repeat(1920 * 1080)
    process(pixels)
}
```

- Arrays, strings and maps created inside the block are allocated from
  the region (an `FcAlloc` over chunks), and none of them is
  reference-counted. All of them are freed together when the block ends,
  by any path, including a failure leaving it.
- A value from the region may not escape the block: returned, stored in
  something older, captured by a function value, or sent to a worker.
  This is the scoped-values check of ADR 0062 section 6, refused when
  compiling with the path that escapes. To keep a result, copy it out
  explicitly, with `.copy()`. That copy is the only one.
- `region scratch(limit: 8 * MiB)` makes the size a user-defined limit.
  The resource exhaustion contract requires a defined behaviour for
  that, which the slice's revision decides (a panic naming the region,
  or `fails RegionFull`). Without a limit, a region grows by chunks and
  physical exhaustion is fatal, as everywhere else.
- Exit check, counted by RI0: a request handler using a region performs
  one chunk allocation per request and zero reference-count operations
  on region values.

### 6. Pools (S6)

`Pool[T]` holds values of one type in fixed slots. `pool.add(v)` gives a
`Slot[T]` handle, a generational index, and `pool.get(h)` gives `T?`:
none once the slot is removed, even after it is reused. Use after free
is therefore an observable none, not undefined behaviour, and it costs
one comparison. Pools serve cache entries and reusable objects without a
per-object allocation.

### 7. Owned blocks: the manual heap (S7)

```
import std.memory

buffer = memory.alloc[byte](4096)?
buffer[0] = 42
memory.free(buffer)
```

- `Block[T]` is the first linear type: every path must consume it
  exactly once, by `free`, by returning it, or by passing it to a
  parameter that consumes it. A path that drops it is a compile error
  (a leak). Using it after `free` is a compile error. A second `free`
  is impossible, because the first consumed it.
- Indexing is bounds-checked, unless the analysis proves the index in
  range. Memory is zeroed (`fc_alloc` already zeroes), so there are no
  uninitialized reads. `alloc_uninit` exists only inside `unsafe`.
- A block can't be copied implicitly, shared, captured or put in a
  reference-counted container. Holding blocks in a collection waits for
  an explicit rule, so the guarantee doesn't silently weaken.
- Linear types are a change to the checker, so S7's revision adds the
  grammar, the formatter, diagnostics and the editor, as the language
  change contract requires.

### 8. Layout (S3)

Layout stays the compiler's choice unless a type asks:

- `layout(c)`: C's field order and alignment, for interop and files.
- `layout(packed)`: no padding. A 20-byte record is 20 bytes. Fields are
  read and written by copying, never by reference, so an unaligned
  access is never generated.
- `align(64)`: on a type, for cache-line separation.
- Byte order is explicit where it matters: `bytes.read_u32_le(i)`,
  `bytes.write_u64_be(i, v)` on `[byte]`, not a property of the record.
- Overlapping fields (C unions) are sum types in safe code; a raw
  overlay is `unsafe`.

`fastc explain layout T` prints each field's offset and size and the
total, and a golden test fixes them. A layout annotation is part of the
type's public contract: changing it is a compatibility change (ADR 0065).

### 9. Resource contracts and `fastc explain resources` (S8)

ADR 0059's RI2 is the command: `fastc explain resources app.fc`, also
`--json`. For each function it reports, with the reason for each item:
heap allocations, reference-count operations, copies of payloads,
blocking calls, and failure points. A contract states some of them:

```
fn lookup(cache: borrow Cache, key: str) -> Value?
    resources(heap: 0, counts: 0, copies: 0, blocking: false) { … }
```

- The compiler rejects the function when it can't establish every
  claim, naming the operation and the line that breaks it, as `explain`
  would report it.
- The counts are of what the generated code does in every optimization
  profile. RI0's runtime counters verify them in tests, so a contract
  and the counters can't disagree unnoticed.
- Contracts name only facts decided when compiling: no stack bytes, no
  time.
- Calls into C are opaque: a contract crossing an `extern` function
  fails unless that declaration states the same resources. That makes
  it a trusted claim, recorded like `unsafe` (section 10).

### 10. The unsafe boundary (S9)

`unsafe { … }` is an effect, like `ffi`. Inside it: raw pointers,
offsets, unchecked reads and writes, uninitialized blocks and overlays.
Rules:

- A function using `unsafe` is marked so in `fastc docs` and in its
  module's API. A package using it is listed with that capability in
  `fastc.lock` (ADR 0053).
- `gate.sh` counts `unsafe` blocks in std and the examples, and docs
  quote the count from the gate, not from prose (the Helix lesson in
  `helix-lessons.md`).
- Atomics and memory barriers are not `unsafe`. They belong to the
  concurrency contract's API, with its memory model. Volatile access,
  inline assembly and system calls without libc wait until a target
  needs them, each in its own revision.

S9 comes last on purpose. Each earlier slice removes a reason to reach
for raw memory. The boundary is added only when a measured case shows
that regions, pools, blocks and layouts can't express it.

## Order of implementation

| Slice | What | Needs |
| --- | --- | --- |
| S0 | The ownership foundation ADR (section 1): [ADR 0067](0067-ownership-foundation.md), accepted | ADR 0064 section 4 and ADR 0062 section 6 agree on its facts |
| S1 | RI0: allocations, counts, copies, CPU time, peak memory, page faults (ADR 0059 section 2). Implemented 2026-12-13 | none |
| S2 | Borrowing inferred, then `borrow` checked; `explain resources` (its first form, observational, landed with ADR 0067's O1 on 2026-12-13). Inferred borrowing for loops landed as ADR 0067's O2; `borrow` landed as O2b on 2026-12-14 (experimental) | S0, S1 |
| S3 | `layout(c)`, `layout(packed)`, `align`, byte-order reads, `explain layout`. Accepted and implemented (experimental) in [ADR 0069](0069-record-layouts.md) (2026-12-14), with `align` and `extern` records (S3b) left; the read benchmark misses its 2× bound at 4.0× | none: independent of S0 |
| S4 | Read-only `memory.map` | ADR 0042 handles |
| S5 | Regions. Landed as ADR 0067's O5 on 2026-12-14 (experimental), counts kept, no `limit:` yet | S0's escape facts |
| S6 | Pools | generics (ADR 0058) |
| S7 | Linear owned blocks. Landed as ADR 0067's O6 on 2026-12-14 (experimental), plain elements only | S0; a checker change |
| S8 | Resource contracts | S1, S2 and the facts S5 to S7 add |
| S9 | `unsafe` | a measured case for it |

S1 is the next item on the roadmap regardless. S3 can go in parallel,
because it touches type layout, not ownership. Every slice enters as
Experimental (ADR 0065), names what would graduate it, and is counted
by RI0 in the gate.

## Not decided here

- The syntax of each construct. The forms above are illustrative, and
  each slice's revision settles its grammar against the constitution's
  admission rules.
- Whether collections take an allocator parameter (`[T] in region`)
  beyond the region block.
- Static storage for embedded targets, which needs a target first.
- Whether resource contracts appear on interfaces (ADR 0058), so
  generic code can require them.

## Consequences

- No new memory model: every strategy lowers onto `FcAlloc`, and every
  check onto one ownership analysis shared with the numerics work.
- The common cases (borrowing, reuse in place, regions) need no
  annotations, and the explicit ones are checked. Only `unsafe` gives
  up checking, and it is counted.
- FastCache in fastc becomes possible from S5 to S7. Its performance
  against C remains a target until measured.
- ADR 0062 section 6's prerequisite is met by S0 and S5, not by a
  separate design.

## Rejected alternatives

- **C's `malloc` and `free` in safe code**, checked only at run time.
  The debug tracker already does that. The point is refusing misuse
  before the program runs.
- **Rust-style lifetime annotations.** Regions and linear blocks cover
  the cases the proposal names, with no annotations. Inference handles
  borrowing. A value that must live longer is retained.
- **A garbage collector**, for any strategy. It contradicts the
  pay-for-what-you-use runtime (ADR 0059) and predictable latency.
- **`unsafe` first, safe layers later.** Code written against raw
  pointers stays raw. Starting with checked layers keeps `unsafe` rare
  enough to count.
