#include "fastc/rt.h"

#include <stdlib.h>

/* ---------------------------------------------------------------- buffer
 *
 * A buffer's heap block is laid out as a string's: room for an FcStr
 * header, the bytes, and one byte for the NUL. Finishing the buffer turns
 * the block into the string, shrunk to its length, instead of copying the
 * text into a new one, so a large result is never held twice.
 */

#define BUF_HDR sizeof(FcStr)

/* The block holding cap bytes. */
static usize buf_block(usize cap) {
    if (cap > SIZE_MAX / 2 - BUF_HDR) fc_panic(FC_LOC, "string too large: %zu bytes", cap);
    return BUF_HDR + cap + 1;
}

/* Whether b's bytes are a heap block of its own. */
static bool buf_heap(const FcBuf *b) {
    return b->ptr && b->ptr != b->small && !b->fixed;
}

void fc_buf_add_slow(FcBuf *b, const char *s, usize n) {
    usize need;
    if (__builtin_add_overflow(b->len, n, &need)) fc_panic(FC_LOC, "string too large");
    if (need > b->cap && b->fixed) {
        usize room = b->cap - b->len;
        if (room) memcpy(b->ptr + b->len, s, room);
        b->len = b->cap;
        b->cut = true;
        return;
    }
    if (need > b->cap) {
        if (!b->cap && need <= sizeof b->small) {
            b->ptr = b->small;
            b->cap = sizeof b->small;
        } else {
            usize cap = b->cap ? b->cap : sizeof b->small;
            while (cap < need) cap = fc_mul_size(cap, 2);
            if (buf_heap(b)) {
                b->ptr = (char *)fc_grow(fc_rt_al, b->ptr - BUF_HDR, buf_block(b->cap), buf_block(cap)) + BUF_HDR;
            } else {
                char *block = fc_grow(fc_rt_al, NULL, 0, buf_block(cap));
                if (b->len) memcpy(block + BUF_HDR, b->ptr, b->len);
                if (b->secret) {
                    fc_secret_track(block);
                    fc_wipe(b->small, sizeof b->small);
                }
                b->ptr = block + BUF_HDR;
            }
            b->cap = cap;
        }
    }
    if (n) memcpy(b->ptr + b->len, s, n);
    b->len = need;
}

static void add_char(FcBuf *b, char c) {
    fc_buf_add(b, &c, 1);
}

static void add_cstr(FcBuf *b, const char *s) {
    fc_buf_add(b, s, strlen(s));
}

/* Marks what b holds as secret: its heap block, now or once it has one,
 * is tracked, and its inline bytes are wiped when it leaves them. A fixed
 * buffer's memory is its owner's. */
void fc_buf_seal(FcBuf *b) {
    if (b->fixed) return;
    b->secret = true;
    if (buf_heap(b)) fc_secret_track(b->ptr - BUF_HDR);
}

void fc_buf_drop(FcBuf *b) {
    if (buf_heap(b)) fc_free(fc_rt_al, b->ptr - BUF_HDR, buf_block(b->cap));
    else if (b->secret) fc_wipe(b->small, sizeof b->small);
    *b = (FcBuf){ 0 };
}

FcStr *fc_buf_finish(FcBuf *b) {
    if (!buf_heap(b)) {
        FcStr *s = fc_str_new(b->ptr ? b->ptr : "", b->len);
        if (b->secret) fc_secret_track_str(s);
        fc_buf_drop(b);
        return s;
    }
    usize len = b->len;
    FcStr *s = (FcStr *)(b->ptr - BUF_HDR);
    if (b->cap != len) s = fc_grow(fc_rt_al, s, buf_block(b->cap), buf_block(len));
    char *data = (char *)(s + 1);
    data[len] = '\0';
    s->h.rc = 1;
    s->len = len;
    s->ptr = data; /* plain: exactly len bytes after the header */
    *b = (FcBuf){ 0 };
    return s;
}


/* ---------------------------------------------------------------- values */

/* 10^0 .. 10^22: every one is exactly a double. */
static const f64 fc_pow10[23] = {
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11,
    1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
};

/* The shortest correctly rounded digits of x > 0 (or 0) that read back as
 * x, as the snprintf("%.*e")/strtod loop finds them, for up to 15 digits;
 * false to leave x to that loop.
 *
 * For p digits it computes n = round(x * 10^s) (or x / 10^-s) with one
 * rounded operation, so n is within 0.22 of the exact x * 10^s, and keeps
 * n only if n / 10^s (or n * 10^-s) is exactly x. That check is exact:
 * n < 2^53 and 10^|s| are both doubles, and one IEEE operation rounds
 * correctly (Clinger's fast path), as strtod does. A kept n is the
 * correctly rounded p digits: any other p-digit decimal is at least
 * 10^(e-p+1) >= 10^(e-14) away, more than twice x's rounding interval
 * (under 2.3e-16 x), so it can't be nearer. And when the correctly
 * rounded p digits read back as x, n equals them: x * 10^s is then within
 * 0.11 of an integer, and n rounds the computed value to it. */
static bool shortest_fast(f64 x, char *digits, int *nd, int *exp) {
    if (x == 0) {
        digits[0] = '0';
        *nd = 1;
        *exp = 0;
        return true;
    }
    if (!(x >= 1e-7 && x < 1e15)) return false;
    /* e: 10^e <= x < 10^(e+1), found from the table. Below 1 the products
     * may round; a wrong e is caught below by n's digit count. */
    int e = 0;
    if (x >= 1) {
        while (e < 14 && x >= fc_pow10[e + 1]) e++;
    } else {
        e = -1;
        while (e > -7 && x * fc_pow10[-e] < 1) e--;
    }
    for (int p = 1; p <= 15; p++) {
        int s = p - 1 - e;
        if (s > 22 || s < -22) return false;
        f64 y = s >= 0 ? x * fc_pow10[s] : x / fc_pow10[-s];
        f64 n = nearbyint(y);
        /* n has p digits, or p + 1 when it rounded up to 10^p; anything
         * else means log10 was off by one: leave x to the loop. */
        if (n < fc_pow10[p - 1] || n > fc_pow10[p]) return false;
        f64 back = s >= 0 ? n / fc_pow10[s] : n * fc_pow10[-s];
        if (back != x) continue;
        u64 v = (u64)n;
        char tmp[24];
        int len = 0;
        do tmp[len++] = (char)('0' + v % 10); while (v /= 10);
        for (int i = 0; i < len; i++) digits[i] = tmp[len - 1 - i];
        *nd = len;
        *exp = e + (len - p); /* one more when n rounded up to 10^p */
        return true;
    }
    return false;
}

static void fmt_float(FcBuf *b, f64 x, int prec) {
    char tmp[64];
    if (isnan(x)) { add_cstr(b, "nan"); return; }
    if (isinf(x)) { add_cstr(b, x < 0 ? "-inf" : "inf"); return; }
    if (prec >= 0) {
        /* Fixed notation can be long (1e300 has 301 digits before the
         * point): a result that doesn't fit tmp is written in full into
         * a block of its own size. */
        int n = snprintf(tmp, sizeof tmp, "%.*f", prec, x);
        if (n < 0) fc_panic(FC_LOC, "formatting a float failed");
        if ((usize)n < sizeof tmp) {
            fc_buf_add(b, tmp, (usize)n);
            return;
        }
        usize size = (usize)n + 1;
        char *big = fc_alloc(fc_rt_al, size);
        if (snprintf(big, size, "%.*f", prec, x) != n) fc_panic(FC_LOC, "formatting a float failed");
        fc_buf_add(b, big, (usize)n);
        fc_free(fc_rt_al, big, size);
        return;
    }
    /* Shortest digits that read back as the same double, laid out like
     * Python's repr: fixed notation for 1e-4 <= |x| < 1e16, else scientific. */
    char digits[32];
    int nd = 0, exp = 0;
    if (x < 0 || (x == 0 && signbit(x))) add_char(b, '-');
    if (!shortest_fast(fabs(x), digits, &nd, &exp)) {
        int p;
        for (p = 1; p <= 17; p++) {
            snprintf(tmp, sizeof tmp, "%.*e", p - 1, x);
            if (strtod(tmp, NULL) == x) break;
        }
        const char *q = tmp;
        if (*q == '-') q++;
        nd = 0;
        for (; *q && *q != 'e'; q++)
            if (*q != '.') digits[nd++] = *q;
        exp = atoi(q + 1);
    }
    while (nd > 1 && digits[nd - 1] == '0') nd--; /* "1.50e+00" -> 15 */
    if (exp >= -4 && exp < 16) {
        if (exp >= 0) {
            for (int i = 0; i <= exp; i++) add_char(b, i < nd ? digits[i] : '0');
            add_char(b, '.');
            if (nd > exp + 1) fc_buf_add(b, digits + exp + 1, (usize)(nd - exp - 1));
            else add_char(b, '0');
        } else {
            add_cstr(b, "0.");
            for (int i = 0; i < -exp - 1; i++) add_char(b, '0');
            fc_buf_add(b, digits, (usize)nd);
        }
    } else {
        add_char(b, digits[0]);
        if (nd > 1) {
            add_char(b, '.');
            fc_buf_add(b, digits + 1, (usize)(nd - 1));
        }
        snprintf(tmp, sizeof tmp, "e%c%02d", exp < 0 ? '-' : '+', exp < 0 ? -exp : exp);
        add_cstr(b, tmp);
    }
}

static void fmt_repr_str(FcBuf *b, const FcStr *s) {
    if (fc_secret_any_live() && fc_secret_str_is_tracked(s)) fc_buf_seal(b);
    add_char(b, '"');
    for (usize i = 0; i < s->len; i++) {
        char c = s->ptr[i];
        switch (c) {
        case '"':  add_cstr(b, "\\\""); break;
        case '\\': add_cstr(b, "\\\\"); break;
        case '\n': add_cstr(b, "\\n"); break;
        case '\t': add_cstr(b, "\\t"); break;
        default:   add_char(b, c);
        }
    }
    add_char(b, '"');
}

/* An integer in decimal; `bits` is its two's-complement value when negative. */
static void fmt_int(FcBuf *b, bool negative, u64 bits) {
    char tmp[21];
    usize n = 0;
    if (negative) tmp[n++] = '-';
    n += fc_fmt_u64(tmp + n, negative ? 0u - bits : bits); /* INT64_MIN's magnitude fits a u64 */
    fc_buf_add(b, tmp, n);
}

void fc_buf_int(FcBuf *b, i64 v) { fmt_int(b, v < 0, (u64)v); }

/* A value of type T at p, which may be misaligned: a field of a
 * `layout(packed)` record is read through its bytes. */
#define LOAD(T, p) ({ T load_v_; memcpy(&load_v_, (p), sizeof load_v_); load_v_; })

/* `x` units of 10^-scale, at most 39 digits: every digit of the scale is
 * written, and at least one before the point. Returns the length. */
usize fc_dec_text(char *out, fc_i128 x, int scale) {
    char rev[FC_DEC_TEXT];
    int n = 0;
    unsigned __int128 m = x < 0 ? (unsigned __int128)0 - (unsigned __int128)x : (unsigned __int128)x;
    while (m || n <= scale) {
        /* 19 digits at a time, so that most divisions are of 64 bits. */
        const u64 chunk = UINT64_C(10000000000000000000);
        u64 part = m >> 64 ? (u64)(m % chunk) : (u64)m % chunk;
        m = m >> 64 ? m / chunk : (unsigned __int128)((u64)m / chunk);
        for (int i = 0; i < 19 && (m || part || n <= scale); i++, part /= 10) rev[n++] = (char)('0' + part % 10);
    }
    usize w = 0;
    if (x < 0) out[w++] = '-';
    while (n > 0) {
        out[w++] = rev[--n];
        if (n == scale && n > 0) out[w++] = '.';
    }
    return w;
}

/* repr = true quotes strings (used for elements inside arrays). */
static void fmt_plain(FcBuf *b, const FcType *t, const void *val, int prec, bool repr) {
    switch (t->kind) {
    case FC_T_INT: {
        i64 v = LOAD(i64, val);
        fmt_int(b, v < 0, (u64)v);
        break;
    }
    case FC_T_FIXED: {
        if (t->is_signed) {
            i64 v = t->size == 1 ? LOAD(int8_t, val) : t->size == 2 ? LOAD(int16_t, val) : LOAD(int32_t, val);
            fmt_int(b, v < 0, (u64)v);
        } else {
            u64 v = t->size == 1 ? LOAD(uint8_t, val) : t->size == 2 ? LOAD(uint16_t, val) : t->size == 4 ? LOAD(uint32_t, val) : LOAD(u64, val);
            fmt_int(b, false, v);
        }
        break;
    }
    case FC_T_FLOAT: fmt_float(b, LOAD(f64, val), prec); break;
    case FC_T_DEC: {
        char text[FC_DEC_TEXT];
        fc_buf_add(b, text, fc_dec_text(text, t->size == 8 ? (fc_i128)LOAD(i64, val) : LOAD(fc_i128, val), t->scale));
        break;
    }
    case FC_T_BOOL:  add_cstr(b, LOAD(bool, val) ? "true" : "false"); break;
    case FC_T_STR: {
        const FcStr *s = LOAD(FcStr *, val);
        if (repr) fmt_repr_str(b, s);
        else fc_buf_str(b, s);
        break;
    }
    case FC_T_ARR: {
        const FcArr *a = LOAD(FcArr *, val);
        usize es = fc_type_size(fc_arr_et(a));
        add_char(b, '[');
        for (usize i = 0; i < a->len; i++) {
            if (i) add_cstr(b, ", ");
            fmt_plain(b, fc_arr_et(a), (char *)a->data + i * es, prec, true);
        }
        add_char(b, ']');
        break;
    }
    case FC_T_HANDLE: add_cstr(b, t->name); break;
    case FC_T_MAP: {
        const FcMap *m = LOAD(FcMap *, val);
        add_char(b, '{');
        usize i = 0, k = 0;
        for (const char *e; (e = fc_map_next(m, &i)); k++) {
            if (k) add_cstr(b, ", ");
            fmt_plain(b, m->kt, e + 8, prec, true);
            add_cstr(b, ": ");
            fmt_plain(b, m->vt, e + m->voff, prec, true);
        }
        add_char(b, '}');
        break;
    }
    case FC_T_REC:
    case FC_T_SUM: {
        if (t->show) { /* a type with its own text: a `Uuid` */
            t->show(b, val);
            break;
        }
        if (t->opaque) { /* a function value, or a secret: `Secret(…)` */
            add_cstr(b, t->name);
            if (t->kind == FC_T_REC) add_cstr(b, "(\u2026)");
            break;
        }
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, val, &n, &name);
        if (!name && t->kind == FC_T_SUM) { /* a present `T?`, or an error in a union: just the value */
            fmt_plain(b, f[0].type, (const char *)val + f[0].offset, prec, repr);
            break;
        }
        if (!name) { /* a tuple */
            add_char(b, '(');
            for (usize i = 0; i < n; i++) {
                if (i) add_cstr(b, ", ");
                fmt_plain(b, f[i].type, (const char *)val + f[i].offset, prec, true);
            }
            add_char(b, ')');
            break;
        }
        add_cstr(b, name);
        if (n == 0) break; /* a variant without fields: just `Red` */
        add_char(b, '(');
        for (usize i = 0; i < n; i++) {
            if (i) add_cstr(b, ", ");
            add_cstr(b, f[i].name);
            add_cstr(b, ": ");
            fmt_plain(b, f[i].type, (const char *)val + f[i].offset, prec, true);
        }
        add_char(b, ')');
        break;
    }
    }
}

void fc_fmt_repr(FcBuf *b, const FcType *t, const void *val) {
    fmt_plain(b, t, val, -1, true);
}

void fc_fmt(FcBuf *b, const FcType *t, const void *val, const FcSpec *spec) {
    if (!spec || spec->width < 0) {
        fmt_plain(b, t, val, spec ? spec->prec : -1, false);
        return;
    }
    /* The value goes in place, then the padding, then the left padding
     * is moved in front of it: nothing is allocated. */
    usize start = b->len;
    fmt_plain(b, t, val, spec->prec, false);
    usize n = b->len - start;
    /* Width counts characters, not bytes. */
    usize chars = 0;
    for (usize i = start; i < b->len; i++)
        if (((unsigned char)b->ptr[i] & 0xC0) != 0x80) chars++;
    usize pad = (usize)spec->width > chars ? (usize)spec->width - chars : 0;
    char align = spec->align ? spec->align : (t->kind == FC_T_INT || t->kind == FC_T_FIXED || t->kind == FC_T_FLOAT || t->kind == FC_T_DEC ? '>' : '<');
    /* `0` (numbers only, refused for other types by the checker) puts the
     * zeros after a sign: "-0042". `nan` and `inf` have no digits to pad,
     * so they are right-aligned with spaces. */
    char fill = ' ';
    usize at = start;
    if (align == '0') {
        align = '>';
        usize sign = n > 0 && b->ptr[start] == '-' ? 1 : 0;
        if (n > sign && b->ptr[start + sign] >= '0' && b->ptr[start + sign] <= '9') {
            fill = '0';
            at = start + sign;
            n -= sign;
        }
    }
    usize left = align == '>' ? pad : align == '^' ? pad / 2 : 0;
    for (usize i = 0; i < pad; i++) add_char(b, ' ');
    if (left && !b->cut) {
        memmove(b->ptr + at + left, b->ptr + at, n);
        memset(b->ptr + at, fill, left);
    }
}

/* The overflow paths of fc_add and fc_sub under FC_CHECK_RECOVER (checked.h):
 * the first operand comes back from the wrapped result, exactly, since
 * wrapping addition and subtraction invert each other. `known` (debug
 * builds) passes the operand too, and a recovery that differs is a
 * compiler bug. */
void fc_add_overflow(i64 r, i64 b, i64 a, bool known, const char *f, int l) {
    i64 got = (i64)((u64)r - (u64)b);
    if (known && got != a) fc_panic(f, l, "overflow fact violated (compiler bug): recovered operand %lld, not %lld", (long long)got, (long long)a);
    fc_panic(f, l, "integer overflow: %lld + %lld", (long long)got, (long long)b);
}

void fc_sub_overflow(i64 r, i64 b, i64 a, bool known, const char *f, int l) {
    i64 got = (i64)((u64)r + (u64)b);
    if (known && got != a) fc_panic(f, l, "overflow fact violated (compiler bug): recovered operand %lld, not %lld", (long long)got, (long long)a);
    fc_panic(f, l, "integer overflow: %lld - %lld", (long long)got, (long long)b);
}
