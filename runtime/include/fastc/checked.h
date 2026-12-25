/* Checked int arithmetic and the loop helpers emit_c's copies without
 * checks call (split from rt.h; included from it, after FcArr). */
#ifndef FASTC_CHECKED_H
#define FASTC_CHECKED_H

/* ---------------------------------------------------------------- checked math */

/* FC_CHECK_RECOVER (ADR 0124): the overflow path gets the wrapped result
 * and the second operand and recovers the first (`r - b` for a sum, `r + b`
 * for a difference, in wrapping arithmetic, which inverts the wrapped
 * operation exactly), so the fast path needn't keep the first operand alive
 * past the operation: the C compiler can add in place (`run += x; jo`)
 * instead of copying the running value first. Same message, same operands.
 * Debug builds also pass the first operand and report a wrong recovery as
 * a compiler bug. */
__attribute__((noreturn, cold)) void fc_add_overflow(i64 r, i64 b, i64 a, bool known, const char *f, int l);
__attribute__((noreturn, cold)) void fc_sub_overflow(i64 r, i64 b, i64 a, bool known, const char *f, int l);
#if defined(FC_CHECK_RECOVER) && defined(FC_DEBUG)
#define FC_RECOVER_A(a) (a), true
#else
#define FC_RECOVER_A(a) 0, false
#endif
static inline i64 fc_add(i64 a, i64 b, const char *f, int l) {
    i64 r;
#ifdef FC_CHECK_RECOVER
    if (__builtin_expect(__builtin_add_overflow(a, b, &r), 0)) fc_add_overflow(r, b, FC_RECOVER_A(a), f, l);
#else
    if (__builtin_add_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld + %lld", (long long)a, (long long)b);
#endif
    return r;
}
/* Whether x can grow by k on every iteration of a..b (a..=b if incl)
 * and stay an int: the guard of a counter hoisted out of a loop. */
static inline bool fc_room(i64 x, i64 k, i64 a, i64 b, bool incl) {
    if (incl ? a > b : a >= b) return true;
    u64 n = (u64)b - (u64)a, room = (u64)INT64_MAX - (u64)x, total;
    if (incl && ++n == 0) return false;
    return !__builtin_mul_overflow((u64)k, n, &total) && total <= room;
}
/* The default branch emit_c gives an if-chain of literal assignments
 * (ADR 0124, ifchain.rs): GCC turns the chain into a table only when its
 * last `if` has an `else` assigning too. Clang needs no such branch (and
 * warns about the self-assignment). */
#if defined(__GNUC__) && !defined(__clang__)
#define FC_CHAIN_DEFAULT(x) ((x) = (x))
#else
#define FC_CHAIN_DEFAULT(x) ((void)0)
#endif
/* Whether every element of int array `a` has room to grow by `k` per
 * iteration of a loop from `a0` to `b` (ADR 0124, emit_c's incr.rs): the
 * OR of the elements bounds each nonnegative one and is negative if any
 * is. Scans only when `a` is no longer than the trip count. */
/* `len` elements at `p`: read through the pointer the caller's block
   reaches them by, which may be `restrict`. */
static inline bool fc_counts_room_at(const i64 *p, usize len, i64 k, i64 a0, i64 b, bool incl) {
    if (incl ? a0 > b : a0 >= b) return true;
    u64 n = (u64)b - (u64)a0 + (incl ? 1u : 0u);
    if (n != 0 && len > n) return false;
    u64 acc = 0;
    for (usize q = 0; q < len; q++) acc |= (u64)p[q];
    return (i64)acc >= 0 && fc_room((i64)acc, k, a0, b, incl);
}
static inline bool fc_counts_room(const FcArr *a, i64 k, i64 a0, i64 b, bool incl) {
    return fc_counts_room_at((const i64 *)a->data, a->len, k, a0, b, incl);
}
static inline i64 fc_sub(i64 a, i64 b, const char *f, int l) {
    i64 r;
#ifdef FC_CHECK_RECOVER
    if (__builtin_expect(__builtin_sub_overflow(a, b, &r), 0)) fc_sub_overflow(r, b, FC_RECOVER_A(a), f, l);
#else
    if (__builtin_sub_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld - %lld", (long long)a, (long long)b);
#endif
    return r;
}
static inline i64 fc_mul(i64 a, i64 b, const char *f, int l) {
    i64 r;
    if (__builtin_mul_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld * %lld", (long long)a, (long long)b);
    return r;
}
static inline i64 fc_neg(i64 a, const char *f, int l) {
    if (a == INT64_MIN) fc_panic(f, l, "integer overflow: -(%lld)", (long long)a);
    return -a;
}
/* Euclidean division and remainder: the remainder is never negative. */
static inline i64 fc_idiv(i64 a, i64 b, const char *f, int l) {
    if (b == 0) fc_panic(f, l, "integer division by zero");
    if (a == INT64_MIN && b == -1) fc_panic(f, l, "integer overflow: %lld // -1", (long long)a);
    i64 q = a / b, r = a % b;
    if (r < 0) q = b > 0 ? q - 1 : q + 1;
    return q;
}
static inline i64 fc_mod(i64 a, i64 b, const char *f, int l) {
    if (b == 0) fc_panic(f, l, "integer remainder by zero");
    if (b == -1) return 0;
    i64 r = a % b;
    if (r < 0) r = b > 0 ? r + b : r - b;
    return r;
}
static inline i64 fc_iabs(i64 a, const char *f, int l) {
    if (a == INT64_MIN) fc_panic(f, l, "integer overflow: abs(%lld)", (long long)a);
    return a < 0 ? -a : a;
}

/* ------------------------------------------------ checks left out (ADR 0012) */

/* What emit_c writes where a range fact shows a check can't fail: plain C
 * in release builds. Debug builds check the fact and report a wrong one as
 * a compiler bug. The `32` forms also hold operands and result to 32 bits. */
#ifdef FC_DEBUG
static inline i64 fc_range_int(bool bad, i64 r, const char *f, int l) {
    if (bad) fc_panic(f, l, "overflow fact violated (compiler bug): arithmetic proven not to overflow overflowed");
    return r;
}
static inline bool fc_range_wide(i64 x) { return x < INT32_MIN || x > INT32_MAX; }
#define FC_RANGE_FN(name) \
    static inline i64 fc_range_##name(i64 a, i64 b, const char *f, int l) { \
        i64 r; \
        bool bad = __builtin_##name##_overflow(a, b, &r); \
        return fc_range_int(bad, r, f, l); \
    } \
    static inline i64 fc_range_##name##32(i64 a, i64 b, const char *f, int l) { \
        i64 r = fc_range_##name(a, b, f, l); \
        return fc_range_int(fc_range_wide(a) || fc_range_wide(b) || fc_range_wide(r), r, f, l); \
    }
FC_RANGE_FN(add)
FC_RANGE_FN(sub)
FC_RANGE_FN(mul)
#undef FC_RANGE_FN
static inline i64 fc_range_abs(i64 a, bool narrow, const char *f, int l) {
    bool bad = a == INT64_MIN || (narrow && (fc_range_wide(a) || a == INT32_MIN));
    return fc_range_int(bad, bad ? 0 : a < 0 ? -a : a, f, l);
}
static inline double fc_range_float(double x, const char *f, int l) {
    if (x != x) fc_panic(f, l, "float fact violated (compiler bug): a value proven not to be NaN is NaN");
    return x;
}
static inline usize fc_range_idx(usize len, i64 i, const char *f, int l) {
    if (i < 0 || (u64)i >= len) fc_panic(f, l, "bounds fact violated (compiler bug): index %lld was proven in bounds (count %zu)", (long long)i, len);
    return (usize)i;
}
#define FC_RANGE_ADD(a, b, f, l) fc_range_add((a), (b), (f), (l))
#define FC_RANGE_SUB(a, b, f, l) fc_range_sub((a), (b), (f), (l))
#define FC_RANGE_MUL(a, b, f, l) fc_range_mul((a), (b), (f), (l))
#define FC_RANGE_ADD32(a, b, f, l) fc_range_add32((a), (b), (f), (l))
#define FC_RANGE_SUB32(a, b, f, l) fc_range_sub32((a), (b), (f), (l))
#define FC_RANGE_MUL32(a, b, f, l) fc_range_mul32((a), (b), (f), (l))
#define FC_RANGE_PART(a, b, f, l) ((int32_t)fc_range_add32((a), (b), (f), (l)))
#define FC_RANGE_ABS(a, f, l) fc_range_abs((a), false, (f), (l))
#define FC_RANGE_ABS32(a, f, l) fc_range_abs((a), true, (f), (l))
#define FC_RANGE_FLOAT(x, f, l) fc_range_float((x), (f), (l))
#define FC_RANGE_IDX(n, i, f, l) fc_range_idx((n), (i), (f), (l))
#else
#define FC_RANGE_ADD(a, b, f, l) ((a) + (b))
#define FC_RANGE_SUB(a, b, f, l) ((a) - (b))
#define FC_RANGE_MUL(a, b, f, l) ((a) * (b))
#define FC_RANGE_ADD32(a, b, f, l) ((int64_t)((int32_t)(a) + (int32_t)(b)))
#define FC_RANGE_SUB32(a, b, f, l) ((int64_t)((int32_t)(a) - (int32_t)(b)))
#define FC_RANGE_MUL32(a, b, f, l) ((int64_t)((int32_t)(a) * (int32_t)(b)))
#define FC_RANGE_PART(a, b, f, l) ((a) + (int32_t)(b))
#define FC_RANGE_ABS(a, f, l) ((int64_t)__builtin_llabs((long long)(a)))
#define FC_RANGE_ABS32(a, f, l) ((int64_t)__builtin_abs((int)(a)))
#define FC_RANGE_FLOAT(x, f, l) (x)
#define FC_RANGE_IDX(n, i, f, l) (i)
#endif

#endif
