#include "fastc/vec.h"

#include <string.h>

void fc_vec_reserve(FcVecRaw *v, usize min_cap, usize esize, usize ealign) {
    if (min_cap <= v->cap) return;
    ensure(v->al.fn != NULL, "Vec has no allocator; initialize it with vec_new(alloc)");
    usize cap = v->cap ? fc_mul_size(v->cap, 2) : 8;
    if (cap < min_cap) cap = min_cap;
    v->ptr = mem_realloc(v->al, v->ptr, v->cap * esize, fc_mul_size(cap, esize), ealign);
    v->cap = cap;
    v->esize = esize;
}

void fc_vec_open_gap(FcVecRaw *v, usize index, usize esize, usize ealign, const char *file, int line) {
    if (index > v->len) fc_panic_at(file, line, "insert index %zu out of bounds (len %zu)", index, v->len);
    fc_vec_reserve(v, v->len + 1, esize, ealign);
    unsigned char *p = v->ptr;
    memmove(p + (index + 1) * esize, p + index * esize, (v->len - index) * esize);
    v->len++;
}

void fc_vec_close_gap(FcVecRaw *v, usize index, usize esize, void *out, const char *file, int line) {
    if (index >= v->len) fc_panic_bounds(file, line, index, v->len);
    unsigned char *p = v->ptr;
    memcpy(out, p + index * esize, esize);
    memmove(p + index * esize, p + (index + 1) * esize, (v->len - index - 1) * esize);
    v->len--;
}

void fc_vec_drop(FcVecRaw *v) {
    if (v->ptr) mem_free(v->al, v->ptr, v->cap * v->esize);
    v->ptr = NULL;
    v->len = v->cap = 0;
}

void fc_drop_vec(void *vec) {
    fc_vec_drop(vec);
}
