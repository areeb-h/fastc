# ADR 0049 — Array slices and `append`

- **Status:** Accepted 2026-12-12. Implemented, experimental (ADR
  0065): it was listed as supported without a recorded validation.
- **Date:** 2026-12-12

## Context

Strings slice by byte offsets: `s[a..b]`, `s[a..]` and `s[..b]` (ADR
0002). Arrays can't be sliced. The checker says "only strings can be
sliced". Nor can one array be added to another: `.append` is refused with
"use `.push(x)`", one element at a time.

So code that works on bytes copies in loops:

```fastc
mut out: [byte] = []
for i in start..end {
    out.push(data[i])
}
```

`std.http` did this for every request it read and every response it
sent. A profile in the ADR 0048 work found a fifth of the server's time
in these copies. The module now calls a C `memcpy` helper instead
(`fastc_http_get`, `fastc_http_put`). That works, but a program that
isn't in `std` can't do the same without its own C shim.

How arrays behave today:

- An array is a value. `b = a` shares one buffer and counts the
  references. Changing a shared array (`push`, `a[i] = x` on a `mut`)
  copies it first (`fc_arr_unique`), so `b` never sees a change to `a`.
- An array created with up to 1 KiB of elements holds them in its
  header's allocation; larger ones, and arrays that outgrow that room,
  keep them in a block of their own (`FcArr { h, et, len, cap, data,
  room }`).
- Strings already have a view: `fc_str_slice_view` gives a slice that
  borrows its source, used where the compiler can see the slice doesn't
  outlive it (string `match`).

Go slices share their buffer, and an `append` to one can overwrite
another's elements. Rust's slices are free but need lifetimes, and an
owned copy needs `.to_vec()`. fastc has neither aliasing writes nor
lifetimes.

## Decision

### 1. Syntax

Arrays slice with the forms strings use:

```fastc
head = data[0..end]     # elements 0 up to end
rest = data[used..]     # from used to the end
first = data[..4]       # the first four
out.append(more)        # adds every element of more to out
```

- Bounds are ints and offsets from the start, as for strings. A negative
  literal bound is refused with the same help. `a > b`, or a bound past
  `count()`, panics with both bounds and the count.
- `a == b` gives an empty array. `xs[..]` and `xs[..=b]` stay errors, as
  for strings.
- The slice has the array's element type. Slicing works on every element
  type, not only bytes.
- `append(xs)` needs a `mut` array of the same element type, and adds
  `xs`'s elements in order. `a.append(a)` doubles `a`.
- `.append` stops getting the "use `.push(x)`" help. `.concat`, `.extend`
  and `.push_all` get "use `.append(xs)`".

### 2. A slice shares its source's buffer

A slice of 64 bytes or more is a view: a new header pointing into the
source's elements, holding a reference to the source. Nothing is copied.
A shorter slice is copied, because the copy costs about what the header
does and keeps nothing else alive.

```c
typedef struct FcArr {
    FcObj h;
    const FcType *et;
    usize len, cap;
    void *data;
    usize room;            /* inline element space, added 2026-12-12 */
    struct FcArr *owner;   /* NULL: data is this array's own */
} FcArr;
```

> **Amended by ADR 0080, L2 (2026-12-15):** this header is now split.
> Every array is a 40-byte `FcArr { h, et_tagged, len, cap, data }`;
> `room` and `owner` live in a 56-byte `FcArrX` that only slices and
> arrays whose inline elements outgrew their room use. Two low bits of
> the type pointer record the kind, `fc_arr_et(a)` reads the type, and
> `fc_arr_owner(a)` and `fc_arr_is_slice(a)` replace reads of `owner`.
> Slices work as this ADR describes.

- **A view is a value like any array.** Changing it copies its elements
  into a buffer of its own first, as changing a shared array does today.
  `fc_arr_unique` treats `owner != NULL` as shared, so nothing else needs
  to change.
- **Slicing a view points at the root,** not at the view, so chains of
  slices don't build chains of owners.
- **Dropping a view releases its owner**; the owner's buffer is freed
  when its last view goes.
- **The cost:** a view keeps its whole source buffer alive. Ten bytes
  sliced from a 1 MiB read hold the megabyte until the slice goes. That
  is a memory cost, and visible: `fastc docs` and the quickstart say so.
  Below 64 bytes it can't happen, because those slices are copies.

### 3. `append` grows in place

When `out` is unshared and owns its buffer, `append` grows it by
doubling and copies `xs` with one `memcpy` for plain element types, or
retains each element for counted ones (strings, arrays, records). A
shared `out` or a view is copied first, as `push` does.

### 4. Elements that are counted

Slicing `[str]` or `[[int]]` shares the elements: a view retains
nothing per element, because the root still holds them. A copy (the
short-slice case, or a view about to change) retains each element.

## Consequences

- `std.http`'s `slice` and `joined` helpers, and the two C copy
  functions, go away: `c.input[used..]`, `out.append(res.body)`.
- Reading the rest of a buffer after a request (`c.input[used..]`) costs
  a header, not a copy of everything after it.
- Every array gains a pointer (8 bytes) in its header.
- `[byte]` passed to C as a buffer (ADR 0042) is unchanged: a view's
  `data` points at its first element, so C sees the same pointer and
  length. A `mut [byte]` argument makes the array unique first, which
  copies a view.
- The goldens and examples that copy with loops (`std_http_fuzz.fc` has
  its own `slice`) can use slices.

Exit checks:

- goldens for every bound form, the panics and the refused forms, on
  `[int]`, `[byte]`, `[str]` and an array of records, in debug with the
  sanitizers and in release;
- a golden showing that changing a view, or appending to it, leaves its
  source unchanged, and the reverse;
- the leak checks pass with views outliving their source variable;
- `std.http` uses slices and `append`, with `bench/http/` no slower;
- a micro-benchmark: slicing 1 MiB costs the same as slicing 1 KiB.

## Rejected alternatives

- **Always copying.** Simple and keeps nothing alive, but slicing the
  rest of a buffer after each request copies everything after it, which
  is the cost this ADR removes.
- **Go's sharing, with writes visible through other slices.** Fast, but
  a program's arrays would stop being values. fastc's value semantics are
  why nothing can change an array you hold.
- **Rust-style borrowed slices with lifetimes.** Zero cost and no hidden
  retention, but a new kind of type and the annotations that come with
  it. ADR 0002 keeps fastc without lifetimes.
- **Views only where the compiler proves the slice doesn't outlive its
  source,** as string `match` does. That covers less: a slice stored in a
  record or returned, the `c.input[used..]` case, would copy.
- **Copying a view when it is a small part of its source** (say under a
  quarter) to bound retention. It makes memory and speed depend on a
  ratio a reader can't see. The 64-byte rule depends on the slice alone.
- **`+` for joining arrays.** It reads as a new array each time, so
  `out = out + x` in a loop would look as cheap as `append` while
  copying.
- **Naming it `extend` or `push_all`.** `append` is the common name, and
  the others get help pointing to it.

## Not decided here

- **String views.** `s[a..b]` could share its source the same way, with
  `FcStr` gaining the owner field. Strings are NUL-terminated for C, and a
  view isn't, so `cstr` arguments would copy views. That trade wants its
  own measurements. (Decided in [ADR 0050](0050-string-views.md).)
- A `copy()` to drop a large source on purpose. Appending a view to an
  empty `mut` array does it today.

## Implementation status

As of 2026-12-12, every part of the decision above is implemented:

- Checker: `xs[a..b]` and `xs[a..]` on any array type lower to
  `Builtin::ArraySlice` and `ArraySliceFrom`; `append` lowers to
  `HExprKind::Append`, its own node, so passes that read `Push` as one
  element per step (construction loops, the symbolic and periodic
  pipelines) never misread it. Mutation tracking (bounds hoisting,
  specialization, effects, continuations) and integer narrowing handle
  it; narrowing declines an array that is appended to or sliced.
- Runtime: `fc_arr_slice`, `fc_arr_slice_from` and `fc_arr_append`.
  `FcArr` gained `owner`; `fc_arr_unique` treats a view as shared, and
  `fc_arr_reserve_range` declines one. A view's capacity equals its
  length, so the push fast path and the construction-loop guard, which
  check for room, decline it without another test.
- **Details settled in implementation:** a slice of the whole array is
  the array itself, retained, with no allocation. `.concat`, `.extend`
  and `.push_all` on arrays get "use `.append(xs)`"; `.append` on a
  string still gets "use `.push(x)`", which appends a string. A string
  element in an `append` argument of the wrong type is reported at the
  element (`expected int, found str (array element)`).
- `std.http` cuts its input and output with slices and joins them with
  `append`; its two copy helpers are gone. A response is still written
  into one buffer of its exact size by `fastc_http_take_response`:
  building the head and then appending the body moved the head out of
  its inline room, one more allocation a request (25.5 against 24.5).
- Measured 2026-12-12 on `bench/http/` (one thread, plaintext, three
  alternating runs): 110,042 to 112,665 requests a second against axum's
  81,939 to 83,162, with the same 24.5 allocations a request as before
  slices. The runs just before measured 113,074 to 115,557; that is
  within this machine's run-to-run spread (WSL2), but not shown to be.
- A million slices of 1 KiB and of 1 MiB each took 0.01 s.

Tests: `tests/golden/array_slices.fc` (every bound form on `[int]`,
`[str]`, `[byte]` and records, views and copies changing apart from
their sources, a view returned past its source, slices of slices,
`append` of itself), `tests/golden/err_array_slices.fc`,
`tests/golden/panic_slice.fc`, and `test_array_slices` in
`runtime/tests/test_main.c` (one allocation per view, every byte freed
under the accounting allocator, with and without the sanitizers).
`examples/collections/slices.fc` is checked by `examples/check.sh`.

## Revised by ADR 0070 (2026-12-15)

- **The panics on each kind of element:** met. `crates/cli/tests/slice_panics.rs`
  runs a start past the end, a start before 0 and an end past the
  count on `[int]`, `[byte]`, `[str]` and an array of records, in both
  profiles. Each panics with exit 101 and `slice A..B out of bounds
  (count N)` at its line, after the program's earlier output. Before,
  only `panic_slice.fc` existed (an end past the count on `[int]`).
- **"`bench/http/` no slower":** replaced. The throughput was measured
  within WSL2's run-to-run spread, and ADR 0065 says a noisy
  measurement supports no claim. Two deterministic counts replace it:
  - `std.http` takes the same 24.5 allocations a request with slices
    as before them, as counted above;
  - `slices_share_their_array` in `crates/cli/tests/resources.rs`
    takes a hundred slices of a 1,000- and a 100,000-element array.
    Each takes the same 103 allocations (3 for the array, one header
    a view), and the bytes allocated differ only by the larger
    array's own elements.
- **"Slicing 1 MiB costs the same as slicing 1 KiB":** the same RI0
  test shows it by count, not time. A view's cost doesn't depend on
  its length.
- **Evaluation order of the bounds:** low before high, as written
  (`tests/golden/evaluation_order.fc`, and the language spec's rule).

