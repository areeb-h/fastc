/* Reductions the compiler proves it may call in place of a loop. */
#include "fastc/rt.h"

/* Allocation-free periodic reduction. Failure leaves the accumulator unchanged. */
bool fc_periodic_dot(i64 n, i64 p, i64 q, i64 *total) {
    if (p < 1 || p > 65536 || q < 1 || q > 65536) return false;
    if (n <= 0) return true;
    u64 a = (u64)p, b = (u64)q;
    while (b) { u64 r = a % b; a = b; b = r; }
    u64 period = (u64)p / a * (u64)q;
    if (period > 65536) return false;
    u64 count = (u64)n;
    u64 room = (u64)INT64_MAX - (u64)*total;
    if (room > (u64)INT64_MAX) room = (u64)INT64_MAX;
    u64 full = count / period, tail = count % period;
    u64 limit = full ? period : tail, sum = 0, rest = 0;
    for (u64 i = 0; i < limit; i++) {
        u64 term = (i % (u64)p) * (i % (u64)q);
        sum += term;
        if (i < tail) rest += term;
    }
    /* Each term is below 2^32 and at most 2^16 terms are scanned,
     * so sum and rest fit u64. Check the exact increment before
     * multiplying; it must fit both i64 and the accumulator room. */
    if (rest > room || (sum && full > (room - rest) / sum)) return false;
    *total += (i64)(full * sum + rest);
    return true;
}

/* Guarded gap-count reduction. A failed guard never modifies total. */
bool fc_pair_distance(const FcArr *a, i64 n, i64 lo, i64 hi, i64 *total) {
    if (n <= 1) return true;
    if ((u64)n > a->len || (u64)n > UINT32_MAX || hi < lo) return false;
    u64 span = (u64)hi - (u64)lo;
    if (span >= 4096) return false;
    u64 count = (u64)n, pairs = count * (count - 1) / 2;
    u64 room = (u64)INT64_MAX - (u64)*total;
    if (pairs <= count + span + 1) return false;
    if (span && (pairs > room / span || pairs > (u64)INT64_MAX / span)) return false;
    const FcType *et = fc_arr_et(a);
    if (et != &fc_t_int && et != &fc_t_byte && et != &fc_t_i8 &&
        et != &fc_t_u16 && et != &fc_t_i16 && et != &fc_t_u32 && et != &fc_t_i32)
        return false;
    u64 bins[4096] = {0};
    for (usize i = 0; i < (usize)n; i++) {
        i64 x;
        if (et == &fc_t_int) x = ((const i64 *)a->data)[i];
        else if (et == &fc_t_byte) x = ((const uint8_t *)a->data)[i];
        else if (et == &fc_t_i8) x = ((const int8_t *)a->data)[i];
        else if (et == &fc_t_u16) x = ((const uint16_t *)a->data)[i];
        else if (et == &fc_t_i16) x = ((const int16_t *)a->data)[i];
        else if (et == &fc_t_u32) x = ((const uint32_t *)a->data)[i];
        else x = ((const int32_t *)a->data)[i];
        if (x < lo || x > hi) return false;
        bins[(u64)x - (u64)lo]++;
    }
    u64 prefix = 0, sum = 0;
    for (usize i = 0; i < span; i++) {
        prefix += bins[i];
        sum += prefix * (count - prefix);
    }
    *total += (i64)sum;
    return true;
}
