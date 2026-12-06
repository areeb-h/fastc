/*
 * fastc/core.h — the basics everything else builds on.
 *
 *   - short integer names (i32, u64, usize, ...)
 *   - `let` / `var` type inference
 *   - panic(), ensure() with file:line and a real message
 *   - bounds-checked indexing: at(), slice(), for_each(), for_range()
 *   - owned(kind): scope-based cleanup, like Rust's Drop
 */
#ifndef FASTC_CORE_H
#define FASTC_CORE_H

#if !defined(__GNUC__)
#error "fastc needs GCC or Clang: it uses typeof, statement expressions and __attribute__((cleanup))."
#endif

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/* ---------------------------------------------------------------- types */

typedef int8_t    i8;
typedef int16_t   i16;
typedef int32_t   i32;
typedef int64_t   i64;
typedef uint8_t   u8;
typedef uint16_t  u16;
typedef uint32_t  u32;
typedef uint64_t  u64;
typedef size_t    usize;
typedef ptrdiff_t isize;
typedef float     f32;
typedef double    f64;

/* `let x = 5;` is an immutable binding, `var y = 5;` a mutable one.
 * Define FC_NO_KEYWORDS before including fastc to opt out. */
#ifndef FC_NO_KEYWORDS
#define let const __auto_type
#define var __auto_type
#endif

#define countof(arr) (sizeof(arr) / sizeof((arr)[0]))

#define min(a, b) ({ __typeof__(a) fc__a = (a); __typeof__(b) fc__b = (b); fc__a < fc__b ? fc__a : fc__b; })
#define max(a, b) ({ __typeof__(a) fc__a = (a); __typeof__(b) fc__b = (b); fc__a > fc__b ? fc__a : fc__b; })

/* ---------------------------------------------------------------- panics */

_Noreturn void fc_panic_at(const char *file, int line, const char *fmt, ...)
    __attribute__((format(printf, 3, 4)));
_Noreturn void fc_ensure_failed(const char *file, int line, const char *cond, const char *fmt, ...)
    __attribute__((format(printf, 4, 5)));
_Noreturn void fc_panic_bounds(const char *file, int line, usize index, usize len);
_Noreturn void fc_panic_range(const char *file, int line, usize lo, usize hi, usize len);

/* Print "panic at file:line: message" and abort. */
#define panic(...) fc_panic_at(__FILE__, __LINE__, __VA_ARGS__)

/* Like assert(), but never compiled out and with an optional message:
 *   ensure(n > 0);
 *   ensure(n > 0, "n was %d", n); */
#define ensure(cond, ...) \
    ((cond) ? (void)0 : fc_ensure_failed(__FILE__, __LINE__, #cond, ": " __VA_ARGS__))

#define todo()       panic("not yet implemented")
#define impossible() panic("entered code that should be impossible to reach")

/* Overflow-checked a * b for sizes; panics instead of wrapping. */
usize fc_mul_size(usize a, usize b);

/* ---------------------------------------------------------------- views */

/* A borrowed view: pointer + length. Name your slice types once:
 *   typedef Slice(int) IntSlice;                                  */
#define Slice(T) struct { T *ptr; usize len; }
typedef Slice(u8) Bytes;

/* Make a Slice(T) view over a C array. */
#define slice_of(SliceT, array) ((SliceT){ (array), countof(array) })

/* Bounds-checked element access. Works on anything with .ptr and .len
 * (Str, Slice, Vec, StrBuf) and yields an lvalue:
 *   at(xs, 2) = 10;   int y = at(xs, 0);                            */
#define at(seq, i) (*({                                                   \
    __typeof__(seq) fc__q = (seq);                                        \
    usize fc__i = (usize)(i);                                             \
    if (fc__i >= fc__q.len) fc_panic_bounds(__FILE__, __LINE__, fc__i, fc__q.len); \
    &fc__q.ptr[fc__i];                                                    \
}))

/* Bounds-checked sub-view [lo, hi) of a Str or Slice(T). */
#define slice(seq, lo, hi) ({                                             \
    __typeof__(seq) fc__q = (seq);                                        \
    _Static_assert(sizeof fc__q == sizeof(void *) + sizeof(usize),        \
                   "slice() works on Str and Slice(T) views, not containers"); \
    usize fc__lo = (usize)(lo), fc__hi = (usize)(hi);                     \
    if (fc__lo > fc__hi || fc__hi > fc__q.len)                            \
        fc_panic_range(__FILE__, __LINE__, fc__lo, fc__hi, fc__q.len);    \
    (__typeof__(seq)){ fc__q.ptr + fc__lo, fc__hi - fc__lo };             \
})
#define slice_from(seq, lo) ({ __typeof__(seq) fc__s = (seq); slice(fc__s, (lo), fc__s.len); })

/* for_each(p, xs) { *p ... }  — p is a pointer to each element.
 * `seq` is evaluated more than once, so pass a plain variable. */
#define for_each(it, seq)                                                     \
    for (__typeof__((seq).ptr) it = (seq).ptr,                                \
             fc__end_##it = (seq).len ? (seq).ptr + (seq).len : (seq).ptr;    \
         it < fc__end_##it; ++it)

/* for_range(i, 0, n) { ... }  — i is a usize, hi is evaluated once. */
#define for_range(i, lo, hi) for (usize i = (lo), fc__hi_##i = (hi); i < fc__hi_##i; ++i)

/* ---------------------------------------------------------------- cleanup */

/* Run a destructor when the variable goes out of scope (any return/break):
 *   owned(vec)    IntVec xs = vec_new(heap);
 *   owned(map)    Counts c  = map_new(heap);
 *   owned(strbuf) StrBuf b  = strbuf_new(heap);
 *   owned(arena)  Arena  a  = arena_new(heap);
 *   owned(malloc) char  *s  = strdup("hi");                           */
#define owned(kind) __attribute__((cleanup(fc_drop_##kind)))

void fc_drop_malloc(void *ptr_to_ptr);

#endif
