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

#endif
