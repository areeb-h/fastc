# ADR 0050 — String views

- **Status:** Accepted 2026-12-12. Implemented, experimental
  (`string_views` in `capabilities-v1.json`, ADR 0065).
- **Date:** 2026-12-12

## Context

ADR 0049 made array slices of 64 bytes or more share their source's
elements, and left strings for their own decision. Strings differ in two
ways:

- **A heap string is one allocation:** `FcStr { h, len, ptr, cap }` with
  its bytes right after the header, NUL-terminated, and `ptr` pointing at
  them. A literal's `ptr` points at static bytes, with a negative count.
- **C reads strings up to a NUL.** `fc_cstr_borrow` passes `ptr` when the
  byte after the string is a NUL and copies otherwise.

Today `s[a..b]`, `s[a..]`, `trim`, `split_once`, `split`, `lines` and
`words` all copy. A loop that consumes its input from the front,
`rest = rest[n..]`, copies everything after the cut each time: quadratic
in the input. Splitting a 10 MB log copies all 10 MB again.

There is already one view: `fc_str_slice_view`, a header on the C stack
with a count of -1, which string `match` uses where the compiler sees
the slice doesn't outlive its source.

**A bug that views make reachable:** `fc_str_to_float` checks that the
number fills the string, then calls `strtod(s->ptr, NULL)`, which reads
until it stops. For a view, it can read past the end into its source:
`"1.5e5"[0..3]` is `"1.5"`, but `strtod` would read `1.5e5`. Today's
views never reach `to_float`, so no program hits it yet.

What views do not change: a view still needs a header, one allocation,
as a short copy does. **They save copying, not allocations.** A string
under 64 bytes costs the same either way, so `std.http`'s request pieces
(a method, a path, header names and values) get nothing from this. The
gain is in large slices and in consuming input from the front.

## Decision

### 1. A slice of 64 bytes or more shares its source

```c
typedef struct FcStr {
    FcObj h;
    usize len;
    const char *ptr;      /* heap strings: bytes follow this header */
    usize cap;            /* room before the NUL; 0 for a view */
    struct FcStr *owner;  /* a view's root, which keeps its bytes */
} FcStr;
```

> **Amended by ADR 0080, L1 (2026-12-14):** this header is now split.
> Every string is a 24-byte `FcStr { h, len, ptr }`; `cap` and `owner`
> live in a 40-byte `FcStrX` that only views, literals and strings with
> room use, and `fc_str_owner(s)` and `fc_str_cap(s)` read them. Views
> work as this ADR describes.

- No syntax changes. `s[a..b]` and every result above that is a run of
  its input's bytes (`s[a..]`, `trim`, `trim_start`, `trim_end`, both
  parts of `split_once`, and the pieces of `split`, `lines` and `words`)
  go through one helper. It makes a view from 64 bytes and a copy below.
- **A view points at its root,** never at another view. A view of a
  literal points at the literal, whose count stays negative.
- **A view is a value like any string.** `push` on a view copies it into
  a string of its own first. `fc_str_push` treats `owner != NULL` as
  shared; a view's `cap` is 0, so the in-place path never takes it.
- **Freeing a view frees its header and releases its root.**
- A slice of the whole string is the string itself, retained.

### 2. C and NUL

- A view that runs to its root's end has the root's NUL after it, and
  `fc_cstr_borrow` passes it without copying, as now.
- A view that stops earlier is copied for the call, as `fc_cstr_borrow`
  already does for any string not followed by a NUL. That copy is the
  cost of a view at the C boundary, and a short-lived one.

### 3. Nothing reads past `len`

- `fc_str_to_float` parses from a bounded copy: the string's bytes and a
  NUL in a buffer on the stack (or the heap above 64 bytes), so `strtod`
  stops at `len`. That fixes the bug for today's views and tomorrow's.
- The runtime is audited for every other read that relies on a NUL
  (`strtod`, `strlen`, `%s`). The audit for this ADR found only
  `fc_str_to_float`; `fmt.c`'s `strtod` and `atoi` read its own
  buffers.

## Consequences

- `rest = rest[n..]` is linear; slicing and splitting large text stop
  copying it.
- Every string header grows by 8 bytes, a heap string's one allocation
  included.
- A view keeps its whole source alive: one 100-byte line from `lines()`
  of a 10 MB file holds the 10 MB until the line goes. Pieces under 64
  bytes are copies and hold nothing. `fastc docs` and the quickstart say
  so.
- `std.http` doesn't get faster. Its pieces are short, and they would
  need an allocation either way.

Exit checks:

- goldens: views and copies from every operation in section 1, changed
  apart from their sources; a view outliving its source; `"1.5e5"[0..3]`
  converts to 1.5; views passed to C, ending at their root's end and
  before it;
- the runtime test checks one allocation per view and every byte freed,
  with and without the sanitizers;
- a micro-benchmark: consuming a 1 MiB string 16 bytes at a time with
  `rest = rest[16..]` goes from quadratic to linear time;
- `bench/http/` no slower.

## Rejected alternatives

- **Keeping copies.** Simple, but it leaves the quadratic loop and the
  copying, which is why array slices became views.
- **Views without a header,** a pointer and length passed by value. That
  saves the allocation too, but `str` would stop being one pointer,
  which changes every function, record and collection holding one. It
  belongs with an ownership redesign, if ever.
- **Views only where the compiler proves the source outlives them,** as
  `match` does now. That keeps the allocation saving where it applies,
  and stays. It doesn't cover a slice stored or returned, the common
  case.
- **Making views NUL-terminated by copying on the first C call and
  caching the copy.** It adds a field and a hidden allocation to save a
  copy that a C call of a short-lived string rarely repeats.
- **A different threshold for strings.** 64 bytes is the array rule, and
  for the same reason: below it, a copy costs what the header does.

## Implementation status

As of 2026-12-12, every part of the decision above is implemented:

- `FcStr` gained `owner`. One helper, `str_part` in `runtime/src/str.c`,
  serves `s[a..b]`, `s[a..]`, the three `trim`s, `split_once`, and every
  piece of `split`, `lines`, `words` and `chars` (walked by a `for` loop or
  collected into an array): the string itself for all of it, a copy under
  64 bytes, a view of the root from 64.
- `fc_str_push` treats a view as shared and copies it before changing
  it. `fc_str_free` on a view frees its header and releases its root.
- The compiler-internal stack view that string `match` uses records its
  source's root in `owner`, so a heap view made from it points at the
  real root. It has a negative count and is never freed.
- `fc_str_to_float` parses a copy that ends at `len`.
- The compiler changed only in spelling out the new field in the static
  literals and native-export headers it emits. The checker is unchanged.
- **Details settled in implementation:** `chars()` pieces go through the
  same helper; a character is at most 4 bytes, so they stay copies.

Measured on this machine (Ryzen 7700X under WSL2), consuming a string 16
bytes at a time with `rest = rest[16..]`:

| Input | Before (commit b08db63) | With views |
|---|---|---|
| 256 KiB | 0.02 s | 0.00 s |
| 1 MiB | 0.47 s | 0.00 s |
| 4 MiB | 17.14 s | 0.01 s |
| 16 MiB | not run | 0.03 s |
| 64 MiB | not run | 0.12 s |

`bench/http/` (one thread, plaintext, three alternating runs): 107,807
to 110,466 requests a second against axum's 80,833 to 82,536, at the same
24.5 allocations a request. Both servers measured slightly below the runs
for ADR 0049, so the drift is the machine's, not this change's.

Tests: `tests/golden/string_views.fc` (views and copies from slices,
`trim`, `split_once`, `split`, `lines` and `words`, changed apart from
their sources; a view outliving its source; slices of views; a number cut
from a longer one; views passed to C, ending at their root's end and
before), and `test_string_views` in `runtime/tests/test_main.c` (one
allocation per view, every byte freed under the accounting allocator,
with and without the sanitizers).
