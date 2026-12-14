/* String operations from ADR 0010. Offsets are byte offsets. A result that
 * is a run of its input's bytes is a view of 64 bytes or more (ADR 0050)
 * and a new string below; other results are new strings, sized before they
 * are allocated. */
#define _GNU_SOURCE /* memmem: linear-time search in glibc and musl */
#include "fastc/rt.h"

#include <stdlib.h>

static bool is_cont(char c) {
    return ((unsigned char)c & 0xC0) == 0x80;
}

static bool is_space(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

/* The longest string: its size plus the larger header can't overflow. */
#define STR_MAX (SIZE_MAX / 2 - sizeof(FcStrX))

/* A new plain string of len bytes, NUL-terminated, for the caller to
 * fill. */
static FcStr *str_alloc(usize len) {
    if (len > STR_MAX) fc_panic(FC_LOC, "string too large: %zu bytes", len);
    FcStr *s = fc_grow(fc_rt_al, NULL, 0, sizeof(FcStr) + len + 1);
    char *data = (char *)(s + 1);
    data[len] = '\0';
    s->h.rc = 1;
    s->len = len;
    s->ptr = data;
    return s;
}

static char *str_data(FcStr *s) {
    return (char *)(s + 1);
}

FcStr *fc_str_new(const char *bytes, usize len) {
    FcStr *s = str_alloc(len);
    if (len) memcpy(str_data(s), bytes, len);
    return s;
}

/* s's bytes from lo, n of them: s itself for all of it, a copy under 64
 * bytes, and a view of s's root from 64. A borrowed view on the stack
 * (fc_str_slice_view) is never given back, since it can't outlive its
 * frame. */
static FcStr *str_part(const FcStr *s, usize lo, usize n) {
    FcStr *owner = fc_str_owner(s);
    bool on_stack = s->h.rc < 0 && owner;
    if (lo == 0 && n == s->len && !on_stack) return fc_str_retain((FcStr *)s);
    if (n < 64) return fc_str_new(s->ptr + lo, n);
    FcStr *root = owner ? owner : (FcStr *)s;
    FcStrX *v = fc_alloc(fc_rt_al, sizeof(FcStrX));
    v->s.h.rc = 1;
    v->s.len = n;
    v->s.ptr = s->ptr + lo;
    v->cap = 0;
    v->owner = fc_str_retain(root);
    return &v->s;
}

/* ---------------------------------------------------------------- slices */

/* Checks that byte offset i is a place s can be cut: in 0..=len and not
 * inside a character. The message names the character it would split. */
static usize cut(const FcStr *s, i64 i, const char *what, const char *f, int l) {
    if (i < 0 || (u64)i > s->len)
        fc_panic(f, l, "slice %s %lld is out of range for a string of %zu bytes", what, (long long)i, s->len);
    usize at = (usize)i;
    if (at < s->len && is_cont(s->ptr[at])) {
        usize start = at;
        while (start > 0 && is_cont(s->ptr[start])) start--;
        usize end = start + 1;
        while (end < s->len && is_cont(s->ptr[end])) end++;
        fc_panic(f, l, "slice %s %lld is inside the character \"%.*s\" at bytes %zu to %zu", what, (long long)i,
                 (int)(end - start), s->ptr + start, start, end - 1);
    }
    return at;
}

FcStrX fc_str_slice_view(const FcStr *s, i64 a, i64 b, const char *f, int l) {
    usize lo = cut(s, a, "start", f, l), hi = cut(s, b, "end", f, l);
    if (lo > hi) fc_panic(f, l, "slice start %zu is after its end %zu", lo, hi);
    /* Borrowed: the owner isn't retained, but a view made from this one
     * points at the real root, never at this header on the stack. */
    FcStr *owner = fc_str_owner(s);
    return FC_STR_FIXED(hi - lo, s->ptr + lo, owner ? owner : (FcStr *)s);
}

FcStr *fc_str_slice(const FcStr *s, i64 a, i64 b, const char *f, int l) {
    usize lo = cut(s, a, "start", f, l), hi = cut(s, b, "end", f, l);
    if (lo > hi) fc_panic(f, l, "slice start %zu is after its end %zu", lo, hi);
    return str_part(s, lo, hi - lo);
}

FcStr *fc_str_slice_from(const FcStr *s, i64 a, const char *f, int l) {
    usize lo = cut(s, a, "start", f, l);
    return str_part(s, lo, s->len - lo);
}

/* ---------------------------------------------------------------- building */

void fc_str_push(FcStr **slot, const FcStr *x) {
    FcStr *s = *slot;
    usize len = s->len, n = x->len;
    if (n == 0) return;
    if (n > STR_MAX - len) fc_panic(FC_LOC, "string too large: %zu + %zu bytes", len, n);
    usize need = len + n;
    /* Appended in place only to a string with room it alone holds. A plain
     * string has none, so its first push gives it room, as an FcStrX. */
    bool plain = fc_str_plain(s);
    usize cap = fc_str_cap(s);
    if (s->h.rc != 1 || plain || fc_str_owner(s) || need > cap) {
        /* Doubling keeps a loop of pushes linear. */
        usize grown = need > 2 * cap ? need : 2 * cap;
        if (grown < 15) grown = 15;
        FcStrX *c;
        if (s->h.rc == 1 && !fc_str_owner(s) && x != s) {
            /* Ours alone: grow the block. A plain string's bytes sit after
             * the smaller header, so they move up to their new place. */
            usize had = plain ? sizeof(FcStr) + len + 1 : sizeof(FcStrX) + cap + 1;
            c = fc_grow(fc_rt_al, s, had, sizeof(FcStrX) + grown + 1);
            if (plain) memmove(c + 1, (char *)c + sizeof(FcStr), len);
        } else {
            /* Shared, a literal or view, or pushing onto itself: copy, then
             * let go. */
            c = fc_grow(fc_rt_al, NULL, 0, sizeof(FcStrX) + grown + 1);
            memcpy(c + 1, s->ptr, len);
            memcpy((char *)(c + 1) + len, x->ptr, n);
            c->s.h.rc = 1;
            fc_str_release(s);
            x = NULL;
        }
        c->s.ptr = (const char *)(c + 1);
        c->cap = grown;
        c->owner = NULL;
        s = &c->s;
    }
    char *data = (char *)s->ptr;
    if (x) memcpy(data + len, x->ptr, n);
    data[need] = '\0';
    s->len = need;
    *slot = s;
}

FcStr *fc_str_repeat(const FcStr *s, i64 k, const char *f, int l) {
    if (k < 0) fc_panic(f, l, "repeat count %lld is negative", (long long)k);
    usize len;
    if (__builtin_mul_overflow(s->len, (usize)k, &len) || len > STR_MAX)
        fc_panic(f, l, "repeat would make a string of %zu x %lld bytes, which is too large", s->len, (long long)k);
    FcStr *r = str_alloc(len);
    for (i64 i = 0; i < k; i++) memcpy(str_data(r) + (usize)i * s->len, s->ptr, s->len);
    return r;
}

FcStr *fc_str_join(const FcArr *parts, const FcStr *sep) {
    FcStr *const *p = parts->data;
    usize total = 0;
    for (usize i = 0; i < parts->len; i++) {
        usize add = p[i]->len + (i ? sep->len : 0);
        if (__builtin_add_overflow(total, add, &total)) fc_panic(FC_LOC, "string too large");
    }
    FcStr *r = str_alloc(total);
    char *d = str_data(r);
    for (usize i = 0; i < parts->len; i++) {
        if (i) {
            memcpy(d, sep->ptr, sep->len);
            d += sep->len;
        }
        memcpy(d, p[i]->ptr, p[i]->len);
        d += p[i]->len;
    }
    return r;
}

FcStr *fc_str_replace(const FcStr *s, const FcStr *old, const FcStr *new, const char *f, int l) {
    if (old->len == 0) fc_panic(f, l, "replace needs text to look for, not an empty string");
    usize count = 0;
    for (const char *at = s->ptr, *end = s->ptr + s->len; (at = memmem(at, (usize)(end - at), old->ptr, old->len));
         at += old->len)
        count++;
    usize len = s->len;
    if (new->len >= old->len) {
        usize grow;
        if (__builtin_mul_overflow(count, new->len - old->len, &grow) || __builtin_add_overflow(len, grow, &len) ||
            len > STR_MAX)
            fc_panic(f, l, "replace would make a string too large");
    } else {
        len -= count * (old->len - new->len);
    }
    FcStr *r = str_alloc(len);
    char *d = str_data(r);
    const char *at = s->ptr, *end = s->ptr + s->len;
    for (const char *hit; (hit = memmem(at, (usize)(end - at), old->ptr, old->len)); at = hit + old->len) {
        memcpy(d, at, (usize)(hit - at));
        d += hit - at;
        memcpy(d, new->ptr, new->len);
        d += new->len;
    }
    memcpy(d, at, (usize)(end - at));
    return r;
}

static FcStr *mapped(const FcStr *s, char lo, char hi, int shift) {
    FcStr *r = fc_str_new(s->ptr, s->len);
    char *d = str_data(r);
    for (usize i = 0; i < r->len; i++)
        if (d[i] >= lo && d[i] <= hi) d[i] = (char)(d[i] + shift);
    return r;
}

FcStr *fc_str_lower(const FcStr *s) {
    return mapped(s, 'A', 'Z', 'a' - 'A');
}

FcStr *fc_str_upper(const FcStr *s) {
    return mapped(s, 'a', 'z', 'A' - 'a');
}

static FcStr *trimmed(const FcStr *s, bool start, bool end) {
    usize a = 0, b = s->len;
    while (start && a < b && is_space(s->ptr[a])) a++;
    while (end && b > a && is_space(s->ptr[b - 1])) b--;
    return str_part(s, a, b - a);
}

FcStr *fc_str_trim(const FcStr *s) {
    return trimmed(s, true, true);
}

FcStr *fc_str_trim_start(const FcStr *s) {
    return trimmed(s, true, false);
}

FcStr *fc_str_trim_end(const FcStr *s) {
    return trimmed(s, false, true);
}

/* ---------------------------------------------------------------- searching */

bool fc_str_find_from(const FcStr *s, const FcStr *x, i64 at, i64 *out, const char *f, int l) {
    if (at < 0 || (u64)at > s->len)
        fc_panic(f, l, "find_from offset %lld is out of range for a string of %zu bytes", (long long)at, s->len);
    if (x->len == 0) return *out = at, true;
    const char *hit = memmem(s->ptr + at, s->len - (usize)at, x->ptr, x->len);
    if (!hit) return false;
    *out = hit - s->ptr;
    return true;
}

/* KMP over both strings read backwards, so it is O(n + m) like memmem. */
bool fc_str_find_last(const FcStr *s, const FcStr *x, i64 *out) {
    usize n = s->len, m = x->len;
    if (m == 0) return *out = (i64)n, true;
    if (m > n) return false;
    const char *t = s->ptr, *p = x->ptr;
    usize *fail = fc_grow(fc_rt_al, NULL, 0, fc_mul_size(m, sizeof(usize)));
    fail[0] = 0;
    for (usize i = 1, k = 0; i < m; i++) {
        while (k && p[m - 1 - i] != p[m - 1 - k]) k = fail[k - 1];
        if (p[m - 1 - i] == p[m - 1 - k]) k++;
        fail[i] = k;
    }
    bool found = false;
    for (usize i = 0, k = 0; i < n; i++) {
        char c = t[n - 1 - i];
        while (k && c != p[m - 1 - k]) k = fail[k - 1];
        if (c == p[m - 1 - k]) k++;
        if (k == m) {
            *out = (i64)(n - 1 - i);
            found = true;
            break;
        }
    }
    fc_free(fc_rt_al, fail, m * sizeof(usize));
    return found;
}

bool fc_str_contains(const FcStr *s, const FcStr *x) {
    return x->len == 0 || memmem(s->ptr, s->len, x->ptr, x->len) != NULL;
}

bool fc_str_starts_with(const FcStr *s, const FcStr *p) {
    return p->len <= s->len && memcmp(s->ptr, p->ptr, p->len) == 0;
}

bool fc_str_ends_with(const FcStr *s, const FcStr *p) {
    return p->len <= s->len && memcmp(s->ptr + s->len - p->len, p->ptr, p->len) == 0;
}

bool fc_str_strip_prefix(const FcStr *s, const FcStr *p, FcStr **out) {
    if (!fc_str_starts_with(s, p)) return false;
    *out = fc_str_new(s->ptr + p->len, s->len - p->len);
    return true;
}

bool fc_str_strip_suffix(const FcStr *s, const FcStr *p, FcStr **out) {
    if (!fc_str_ends_with(s, p)) return false;
    *out = fc_str_new(s->ptr, s->len - p->len);
    return true;
}

bool fc_str_split_once(const FcStr *s, const FcStr *sep, FcStr **a, FcStr **b, const char *f, int l) {
    if (sep->len == 0) fc_panic(f, l, "split_once needs a separator, not an empty string");
    const char *hit = memmem(s->ptr, s->len, sep->ptr, sep->len);
    if (!hit) return false;
    usize at = (usize)(hit - s->ptr);
    *a = str_part(s, 0, at);
    *b = str_part(s, at + sep->len, s->len - at - sep->len);
    return true;
}

/* ---------------------------------------------------------------- pieces */

/* Each fc_str_next_* gives the piece of s after offset *at in *piece,
 * releasing the one before, and returns false when there are none left.
 * A `for` loop calls it directly; the array methods collect its pieces. */

static bool give(FcStr **piece, const FcStr *s, usize from, usize n) {
    fc_str_release(*piece);
    *piece = str_part(s, from, n);
    return true;
}

static bool done(FcStr **piece) {
    fc_str_release(*piece);
    *piece = NULL;
    return false;
}

bool fc_str_next_split(const FcStr *s, const FcStr *sep, usize *at, FcStr **piece, const char *f, int l) {
    if (sep->len == 0) fc_panic(f, l, "split needs a separator, not an empty string");
    usize from = *at;
    if (from > s->len) return done(piece); /* past the end: after the last piece */
    const char *hit = memmem(s->ptr + from, s->len - from, sep->ptr, sep->len);
    usize to = hit ? (usize)(hit - s->ptr) : s->len;
    *at = hit ? to + sep->len : s->len + 1;
    return give(piece, s, from, to - from);
}

bool fc_str_next_lines(const FcStr *s, usize *at, FcStr **piece) {
    usize from = *at;
    if (from >= s->len) return done(piece);
    const char *nl = memchr(s->ptr + from, '\n', s->len - from);
    usize to = nl ? (usize)(nl - s->ptr) : s->len;
    *at = nl ? to + 1 : s->len;
    if (nl && to > from && s->ptr[to - 1] == '\r') to--;
    return give(piece, s, from, to - from);
}

bool fc_str_next_words(const FcStr *s, usize *at, FcStr **piece) {
    usize from = *at;
    while (from < s->len && is_space(s->ptr[from])) from++;
    if (from == s->len) return done(piece);
    usize to = from;
    while (to < s->len && !is_space(s->ptr[to])) to++;
    *at = to;
    return give(piece, s, from, to - from);
}

bool fc_str_next_chars(const FcStr *s, usize *at, FcStr **piece) {
    usize from = *at;
    if (from >= s->len) return done(piece);
    usize to = from + 1;
    while (to < s->len && is_cont(s->ptr[to])) to++;
    *at = to;
    return give(piece, s, from, to - from);
}

/* Moves each piece into a new [str]. */
#define COLLECT(call)                                                                                                  \
    FcArr *a = fc_arr_new(&fc_t_str, 0);                                                                               \
    FcStr *piece = NULL;                                                                                               \
    usize at = 0;                                                                                                      \
    while (call) {                                                                                                     \
        fc_arr_push(&a, &piece);                                                                                       \
        piece = NULL;                                                                                                  \
    }                                                                                                                  \
    return a;

FcArr *fc_str_split(const FcStr *s, const FcStr *sep, const char *f, int l) {
    COLLECT(fc_str_next_split(s, sep, &at, &piece, f, l))
}

FcArr *fc_str_lines(const FcStr *s) {
    COLLECT(fc_str_next_lines(s, &at, &piece))
}

FcArr *fc_str_words(const FcStr *s) {
    COLLECT(fc_str_next_words(s, &at, &piece))
}

FcArr *fc_str_chars(const FcStr *s) {
    COLLECT(fc_str_next_chars(s, &at, &piece))
}

/* ---------------------------------------------------------------- bytes and numbers */

FcArr *fc_str_bytes(const FcStr *s) {
    FcArr *a = fc_arr_new(&fc_t_byte, s->len);
    if (s->len) memcpy(a->data, s->ptr, s->len);
    a->len = s->len;
    return a;
}

const char *fc_cstr_borrow(const FcStr *s, const char *f, int l) {
    if (s->len == 0) return "";
    if (memchr(s->ptr, 0, s->len)) fc_panic(f, l, "a string passed to C contains a NUL byte, where C would stop reading");
    if (s->ptr[s->len] == '\0') return s->ptr;
    char *p = fc_alloc(fc_rt_al, s->len + 1);
    memcpy(p, s->ptr, s->len);
    p[s->len] = '\0';
    return p;
}

void fc_cstr_done(const FcStr *s, const char *p) {
    if (s->len != 0 && p != s->ptr) fc_free(fc_rt_al, (void *)p, s->len + 1);
}

FcArr *fc_cstr_bytes(const char *p, const char *f, int l) {
    if (!p) fc_panic(f, l, "a C function returned NULL where it was declared to return a string");
    usize n = strlen(p);
    FcArr *a = fc_arr_new(&fc_t_byte, n);
    if (n) memcpy(a->data, p, n);
    a->len = n;
    return a;
}

i64 fc_utf8_invalid_at(const unsigned char *p, usize n) {
    usize i = 0;
    while (i < n) {
        /* ASCII eight bytes at a time: most text is mostly ASCII. */
        while (n - i >= 8) {
            u64 w;
            memcpy(&w, p + i, 8);
            if (w & 0x8080808080808080ULL) break;
            i += 8;
        }
        if (i >= n) break;
        unsigned char c = p[i];
        if (c < 0x80) {
            i++;
            continue;
        }
        /* The ranges of RFC 3629: no overlong forms, surrogates, or code
         * points past U+10FFFF. lo..hi bounds the second byte. */
        usize len;
        unsigned char lo = 0x80, hi = 0xBF;
        if (c >= 0xC2 && c <= 0xDF) len = 2;
        else if (c == 0xE0) len = 3, lo = 0xA0;
        else if (c == 0xED) len = 3, hi = 0x9F;
        else if (c >= 0xE1 && c <= 0xEF) len = 3;
        else if (c == 0xF0) len = 4, lo = 0x90;
        else if (c == 0xF4) len = 4, hi = 0x8F;
        else if (c >= 0xF1 && c <= 0xF3) len = 4;
        else return (i64)i;
        if (n - i < len || p[i + 1] < lo || p[i + 1] > hi) return (i64)i;
        for (usize k = 2; k < len; k++)
            if ((p[i + k] & 0xC0) != 0x80) return (i64)i;
        i += len;
    }
    return -1;
}

/* A whole decimal float: [+-]digits[.digits][(e|E)[+-]digits]. Nothing
 * else, so no spaces, hex, `inf` or `nan`. */
bool fc_str_to_float(const FcStr *s, f64 *out) {
    const char *p = s->ptr, *end = p + s->len;
    usize digits = 0;
    if (p < end && (*p == '+' || *p == '-')) p++;
    while (p < end && *p >= '0' && *p <= '9') p++, digits++;
    if (!digits) return false;
    if (p < end && *p == '.') {
        p++;
        digits = 0;
        while (p < end && *p >= '0' && *p <= '9') p++, digits++;
        if (!digits) return false;
    }
    if (p < end && (*p == 'e' || *p == 'E')) {
        p++;
        if (p < end && (*p == '+' || *p == '-')) p++;
        digits = 0;
        while (p < end && *p >= '0' && *p <= '9') p++, digits++;
        if (!digits) return false;
    }
    if (p != end) return false;
    /* strtod reads until it stops, and a view's bytes run on into its
     * root's, so it parses a copy that ends at len. The C locale reads `.`. */
    char small[64];
    char *text = s->len < sizeof small ? small : fc_alloc(fc_rt_al, s->len + 1);
    memcpy(text, s->ptr, s->len);
    text[s->len] = '\0';
    *out = strtod(text, NULL);
    if (text != small) fc_free(fc_rt_al, text, s->len + 1);
    return true;
}

/* ------------------------------------------------------------ JSON scans */

/* FC_JSON_SCALAR leaves the vector loops out, to test and compare the
 * byte loop every target has. */
#if defined(__SSE2__) && !defined(FC_JSON_SCALAR)
#define FC_JSON_SSE2 1
#include <emmintrin.h>
#elif defined(__ARM_NEON) && !defined(FC_JSON_SCALAR)
#define FC_JSON_NEON 1
#include <arm_neon.h>
#endif

static bool json_escaped(unsigned char c) {
    return c == '"' || c == '\\' || c < 0x20;
}

i64 fc_str_json_plain_end(const FcStr *s, i64 at, const char *f, int l) {
    if (at < 0 || (u64)at > s->len)
        fc_panic(f, l, "byte index %lld is out of range for a string of %zu bytes", (long long)at, s->len);
    const unsigned char *p = (const unsigned char *)s->ptr;
    usize n = s->len, i = (usize)at;
#if defined(FC_JSON_SSE2)
    const __m128i quote = _mm_set1_epi8('"'), slash = _mm_set1_epi8('\\'), low = _mm_set1_epi8(0x1f);
    for (; n - i >= 16; i += 16) {
        __m128i v = _mm_loadu_si128((const __m128i *)(p + i));
        /* max(v, 0x1f) == 0x1f exactly when v <= 0x1f, unsigned */
        __m128i hit = _mm_or_si128(_mm_or_si128(_mm_cmpeq_epi8(v, quote), _mm_cmpeq_epi8(v, slash)),
                                   _mm_cmpeq_epi8(_mm_max_epu8(v, low), low));
        int bits = _mm_movemask_epi8(hit);
        if (bits) return (i64)(i + (usize)__builtin_ctz((unsigned)bits));
    }
#elif defined(FC_JSON_NEON)
    const uint8x16_t quote = vdupq_n_u8('"'), slash = vdupq_n_u8('\\'), low = vdupq_n_u8(0x1f);
    for (; n - i >= 16; i += 16) {
        uint8x16_t v = vld1q_u8(p + i);
        uint8x16_t hit = vorrq_u8(vorrq_u8(vceqq_u8(v, quote), vceqq_u8(v, slash)), vcleq_u8(v, low));
        if (vmaxvq_u8(hit)) break; /* the loop below finds which byte */
    }
#endif
    for (; i < n; i++)
        if (json_escaped(p[i])) return (i64)i;
    return (i64)n;
}
