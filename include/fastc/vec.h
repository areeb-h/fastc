/*
 * fastc/vec.h — typed growable arrays.
 *
 *   typedef Vec(int) IntVec;               // name each Vec type once
 *
 *   owned(vec) IntVec xs = vec_new(heap);  // freed at end of scope
 *   vec_push(&xs, 1);
 *   vec_push(&xs, 2);
 *   at(xs, 0) = 10;                        // bounds-checked
 *   for_each(x, xs) printf("%d\n", *x);
 *   int last = vec_pop(&xs);
 *
 * Mutating operations take a pointer (&xs) so mutation is visible at the
 * call site. Growth may move the elements: don't keep pointers into a Vec
 * across a push/insert/reserve.
 */
#ifndef FASTC_VEC_H
#define FASTC_VEC_H

#include "alloc.h"

#include <stdlib.h>

#define Vec(T) struct { T *ptr; usize len, cap; Allocator al; usize esize; }

/* Same layout as any Vec(T); used by the out-of-line helpers. */
typedef struct {
    void *ptr;
    usize len, cap;
    Allocator al;
    usize esize;
} FcVecRaw;

#define vec_new(alloc) { .al = (alloc) }

void fc_vec_reserve(FcVecRaw *v, usize min_cap, usize esize, usize ealign);
void fc_vec_open_gap(FcVecRaw *v, usize index, usize esize, usize ealign, const char *file, int line);
void fc_vec_close_gap(FcVecRaw *v, usize index, usize esize, void *out, const char *file, int line);
void fc_vec_drop(FcVecRaw *v);
void fc_drop_vec(void *vec);

#define fc__vraw(v) ({ _Static_assert(sizeof *(v) == sizeof(FcVecRaw), "expected a pointer to a Vec(T)"); (FcVecRaw *)(v); })
#define fc__esize(v) sizeof *(v)->ptr
#define fc__ealign(v) _Alignof(__typeof__(*(v)->ptr))

/* Make room for at least n more elements. */
#define vec_reserve(v, n) do {                                                \
    __typeof__(v) fc__v = (v);                                                \
    fc_vec_reserve(fc__vraw(fc__v), fc__v->len + (n), fc__esize(fc__v), fc__ealign(fc__v)); \
} while (0)

/* Append one element (compound literals are fine: vec_push(&ps, (P){1, 2})). */
#define vec_push(v, ...) do {                                                 \
    __typeof__(v) fc__v = (v);                                                \
    __typeof__(*fc__v->ptr) fc__x = (__VA_ARGS__);                            \
    fc_vec_reserve(fc__vraw(fc__v), fc__v->len + 1, fc__esize(fc__v), fc__ealign(fc__v)); \
    fc__v->ptr[fc__v->len++] = fc__x;                                         \
} while (0)

/* Remove and return the last element; panics when empty. */
#define vec_pop(v) ({                                                         \
    __typeof__(v) fc__v = (v);                                                \
    if (fc__v->len == 0) fc_panic_at(__FILE__, __LINE__, "vec_pop() on empty Vec"); \
    fc__v->ptr[--fc__v->len];                                                 \
})

/* The last element as an lvalue; panics when empty. */
#define vec_last(v) (*({                                                      \
    __typeof__(v) fc__v = (v);                                                \
    if (fc__v->len == 0) fc_panic_at(__FILE__, __LINE__, "vec_last() on empty Vec"); \
    &fc__v->ptr[fc__v->len - 1];                                              \
}))

/* Insert at index (0..len), shifting later elements right. */
#define vec_insert(v, index, ...) do {                                        \
    __typeof__(v) fc__v = (v);                                                \
    __typeof__(*fc__v->ptr) fc__x = (__VA_ARGS__);                            \
    usize fc__at = (index);                                                   \
    fc_vec_open_gap(fc__vraw(fc__v), fc__at, fc__esize(fc__v), fc__ealign(fc__v), __FILE__, __LINE__); \
    fc__v->ptr[fc__at] = fc__x;                                               \
} while (0)

/* Remove and return the element at index, shifting later elements left. */
#define vec_remove(v, index) ({                                               \
    __typeof__(v) fc__v = (v);                                                \
    __typeof__(*fc__v->ptr) fc__out;                                          \
    fc_vec_close_gap(fc__vraw(fc__v), (index), sizeof fc__out, &fc__out, __FILE__, __LINE__); \
    fc__out;                                                                  \
})

/* Remove and return the element at index, moving the last one into its
 * place. O(1), does not preserve order. */
#define vec_swap_remove(v, index) ({                                          \
    __typeof__(v) fc__v = (v);                                                \
    usize fc__at = (index);                                                   \
    if (fc__at >= fc__v->len) fc_panic_bounds(__FILE__, __LINE__, fc__at, fc__v->len); \
    __typeof__(*fc__v->ptr) fc__out = fc__v->ptr[fc__at];                     \
    fc__v->ptr[fc__at] = fc__v->ptr[--fc__v->len];                            \
    fc__out;                                                                  \
})

#define vec_clear(v) ((void)((v)->len = 0))
#define vec_drop(v)  fc_vec_drop(fc__vraw(v))

/* Sort with a qsort-style comparator: int cmp(const void *a, const void *b). */
#define vec_sort(v, cmp) do {                                                 \
    __typeof__(v) fc__v = (v);                                                \
    if (fc__v->len > 1) qsort(fc__v->ptr, fc__v->len, fc__esize(fc__v), (cmp)); \
} while (0)

#endif
