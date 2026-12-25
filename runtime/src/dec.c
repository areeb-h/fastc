/* Exact decimals (ADR 0086). A `decimal[P, S]` is an integer count of
 * 10^-S with at most P <= 38 digits, so its magnitude is below 10^38 and
 * any two of them add without leaving an unsigned 128-bit integer
 * (2^128 > 3.4 * 10^38). Sums and products are emitted inline: their types
 * hold every result. Everything here may round, or refuse a value. */
#include "fastc/rt.h"
#include <stdlib.h>

typedef unsigned __int128 u128;

/* 10^n, for 0 <= n <= 38. */
static u128 pow10_u(int n) {
    static const u64 low[20] = {
        UINT64_C(1), UINT64_C(10), UINT64_C(100), UINT64_C(1000), UINT64_C(10000), UINT64_C(100000), UINT64_C(1000000),
        UINT64_C(10000000), UINT64_C(100000000), UINT64_C(1000000000), UINT64_C(10000000000), UINT64_C(100000000000),
        UINT64_C(1000000000000), UINT64_C(10000000000000), UINT64_C(100000000000000), UINT64_C(1000000000000000),
        UINT64_C(10000000000000000), UINT64_C(100000000000000000), UINT64_C(1000000000000000000), UINT64_C(10000000000000000000),
    };
    return n < 20 ? (u128)low[n] : (u128)low[19] * low[n - 19];
}

static u128 magnitude(fc_i128 x) { return x < 0 ? (u128)0 - (u128)x : (u128)x; }
static fc_i128 with_sign(u128 m, bool neg) { return neg ? -(fc_i128)m : (fc_i128)m; }

/* Quotient and remainder, in 64 bits when both fit: several times faster. */
static u128 divide(u128 a, u128 b, u128 *rem) {
    if (!((a | b) >> 64)) {
        *rem = (u64)a % (u64)b;
        return (u64)a / (u64)b;
    }
    *rem = a % b;
    return a / b;
}

/* Whether the magnitude below a discarded part goes up by one. `half` is
 * the discarded part against one half: -1, 0 or 1. Called only when
 * something is discarded. */
static bool rounds_up(int mode, bool neg, bool odd, int half) {
    switch ((FcRounding)mode) {
    case FC_HALF_EVEN: return half > 0 || (half == 0 && odd);
    case FC_HALF_UP:   return half >= 0;
    case FC_HALF_DOWN: return half > 0;
    case FC_UP:        return true;
    case FC_DOWN:      return false;
    case FC_CEILING:   return !neg;
    case FC_FLOOR:     return neg;
    }
    return false;
}

/* r against d - r, for 0 < r < d. */
static int against_half(u128 r, u128 d) {
    u128 rest = d - r;
    return r > rest ? 1 : r == rest ? 0 : -1;
}

/* `x` without its last `drop` digits. */
fc_i128 fc_dec_round(fc_i128 x, int drop, int mode) {
    bool neg = x < 0;
    u128 d = pow10_u(drop), r;
    u128 q = divide(magnitude(x), d, &r);
    if (r && rounds_up(mode, neg, q & 1, against_half(r, d))) q++;
    return with_sign(q, neg);
}

/* (x + y) mod b for x, y < b, adding 1 to *carry when it wraps. */
static u128 add_mod(u128 x, u128 y, u128 b, unsigned *carry) {
    u128 s = x + y;
    if (s < b) return s;
    ++*carry;
    return s - b;
}

/* a * 10^e / b, rounded once; false when b is 0. The checker made the
 * result's type wide enough for the quotient. */
bool fc_dec_div(fc_i128 a, fc_i128 b, int e, int mode, fc_i128 *out) {
    if (b == 0) return false;
    bool neg = (a < 0) != (b < 0);
    u128 d = magnitude(b), r;
    u128 q = divide(magnitude(a), d, &r);
    int half;
    if (e >= 0) {
        /* Long division, one decimal digit at a time. */
        for (; e > 0 && r; e--) {
            if (d <= ~(u128)0 / 10) {
                q = q * 10 + divide(r * 10, d, &r);
                continue;
            }
            /* r * 10 may not fit: 2r, 4r, 5r and 10r, each reduced by d. */
            unsigned c1 = 0, c2 = 0, c3 = 0, c4 = 0;
            u128 r2 = add_mod(r, r, d, &c1);
            u128 r4 = add_mod(r2, r2, d, &c2);
            u128 r5 = add_mod(r4, r, d, &c3);
            r = add_mod(r5, r5, d, &c4);
            q = q * 10 + (2 * (2 * c1 + c2 + c3) + c4);
        }
        q *= pow10_u(e);
        if (!r) {
            *out = with_sign(q, neg);
            return true;
        }
        half = against_half(r, d);
    } else {
        /* The digits dropped from the quotient decide, and the remainder
         * only breaks what would be a tie or exact. */
        u128 p = pow10_u(-e), low;
        q = divide(q, p, &low);
        if (!low && !r) {
            *out = with_sign(q, neg);
            return true;
        }
        half = low ? against_half(low, p) : -1;
        if (half == 0 && r) half = 1;
    }
    if (rounds_up(mode, neg, q & 1, half)) q++;
    *out = with_sign(q, neg);
    return true;
}

fc_i128 fc_dec_quotient(fc_i128 a, fc_i128 b, int e, int mode, const char *f, int l) {
    fc_i128 q;
    if (!fc_dec_div(a, b, e, mode, &q)) fc_panic(f, l, "decimal division by zero");
    return q;
}

/* `x`, of scale `from`, as a `decimal[digits, scale]`; false when it has
 * other digits than zeros past `scale`, or too many digits. */
bool fc_dec_fit(fc_i128 x, int from, int digits, int scale, fc_i128 *out) {
    u128 m = magnitude(x), r = 0;
    if (from > scale) {
        m = divide(m, pow10_u(from - scale), &r);
        if (r || m >= pow10_u(digits)) return false;
    } else {
        if (m >= pow10_u(digits - (scale - from))) return false;
        m *= pow10_u(scale - from);
    }
    *out = with_sign(m, x < 0);
    return true;
}

fc_i128 fc_dec_fitted(fc_i128 x, int from, int digits, int scale, const char *f, int l) {
    fc_i128 r;
    if (!fc_dec_fit(x, from, digits, scale, &r)) {
        char text[FC_DEC_TEXT];
        usize n = fc_dec_text(text, x, from);
        fc_panic(f, l, "decimal %.*s does not fit in decimal[%d, %d]", (int)n, text, digits, scale);
    }
    return r;
}

/* Digits with an optional sign and point, a digit on each side of it.
 * False for anything else, and for a value that isn't exactly a
 * `decimal[digits, scale]`. */
bool fc_dec_read(const FcStr *s, int digits, int scale, fc_i128 *out) {
    usize i = 0, n = s->len;
    bool neg = false, point = false, any = false;
    if (i < n && (s->ptr[i] == '-' || s->ptr[i] == '+')) neg = s->ptr[i++] == '-';
    u128 v = 0, limit = pow10_u(digits);
    int places = 0;
    for (; i < n; i++) {
        char c = s->ptr[i];
        if (c == '.' && !point && any) {
            point = true;
            any = false;
            continue;
        }
        if (c < '0' || c > '9') return false;
        any = true;
        if (point && places == scale) {
            if (c != '0') return false;
            continue;
        }
        if (point) places++;
        if (v >= limit / 10) return false; /* one digit too many, before it could wrap */
        v = v * 10 + (unsigned)(c - '0');
    }
    if (!any) return false;
    if (v >= pow10_u(digits - (scale - places))) return false;
    *out = with_sign(v * pow10_u(scale - places), neg);
    return true;
}

double fc_dec_to_float(fc_i128 x, int scale) {
    char text[FC_DEC_TEXT + 1];
    text[fc_dec_text(text, x, scale)] = 0;
    return strtod(text, NULL); /* correctly rounded */
}

/* Exact in any order: the 128-bit total wraps, and `wraps` counts how
 * often, so only the final value is held to `digits`. */
fc_i128 fc_dec_sum(const FcArr *a, int digits, int scale, const char *f, int l) {
    fc_i128 total = 0;
    i64 wraps = 0;
    bool wide = fc_type_size(fc_arr_et(a)) == sizeof(fc_i128);
    for (usize i = 0; i < a->len; i++) {
        fc_i128 x = wide ? (fc_i128)((const fc_dec *)a->data)[i] : (fc_i128)((const i64 *)a->data)[i];
        if (__builtin_add_overflow(total, x, &total)) wraps += x < 0 ? -1 : 1;
    }
    if (wraps || magnitude(total) >= pow10_u(digits)) fc_panic(f, l, "decimal overflow: a sum does not fit in decimal[%d, %d]", digits, scale);
    return total;
}
