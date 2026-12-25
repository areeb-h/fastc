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
    bool secret = fc_secret_str_is_tracked(s);
    if (n < 64) {
        FcStr *r = fc_str_new(s->ptr + lo, n);
        if (secret) fc_secret_track_str(r);
        return r;
    }
    FcStr *root = owner ? owner : (FcStr *)s;
    FcStrX *v = fc_alloc(fc_rt_al, sizeof(FcStrX));
    v->s.h.rc = 1;
    v->s.len = n;
    v->s.ptr = s->ptr + lo;
    v->cap = 0;
    v->owner = fc_str_retain(root);
    if (secret) fc_secret_track(&v->s);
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
    bool secret = fc_secret_str_is_tracked(s) || fc_secret_str_is_tracked(x);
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
            if (secret) fc_secret_track(&c->s);
            fc_str_release(s);
            x = NULL;
        }
        c->s.ptr = (const char *)(c + 1);
        c->cap = grown;
        c->owner = NULL;
        s = &c->s;
    }
    if (secret && s->h.rc > 0) fc_secret_track(s);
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
    if (fc_secret_str_is_tracked(s)) fc_secret_track_str(r);
    for (i64 i = 0; i < k; i++) memcpy(str_data(r) + (usize)i * s->len, s->ptr, s->len);
    return r;
}

FcStr *fc_str_join(const FcArr *parts, const FcStr *sep) {
    FcStr *const *p = parts->data;
    usize total = 0;
    bool secret = fc_secret_arr_is_tracked(parts) || fc_secret_str_is_tracked(sep);
    for (usize i = 0; i < parts->len; i++) {
        usize add = p[i]->len + (i ? sep->len : 0);
        if (__builtin_add_overflow(total, add, &total)) fc_panic(FC_LOC, "string too large");
        if (!secret && fc_secret_str_is_tracked(p[i])) secret = true;
    }
    FcStr *r = str_alloc(total);
    if (secret) fc_secret_track_str(r);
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
    if (fc_secret_str_is_tracked(s) || fc_secret_str_is_tracked(new)) fc_secret_track_str(r);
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

/* ---------------------------------------------------------------- case */

/* Shifts the ASCII letters lo..lo+25 in d[0..n) by shift; gives every
 * byte ORed together. Inlined with constants, so it vectorizes. */
static inline __attribute__((always_inline)) unsigned char ascii_cased(char *d, usize n, char lo, char shift) {
    unsigned char any = 0;
    for (usize i = 0; i < n; i++) {
        any |= (unsigned char)d[i];
        d[i] = (char)(d[i] + ((unsigned char)(d[i] - lo) < 26 ? shift : 0));
    }
    return any;
}

/* Protocol text (header names, schemes): ASCII letters only, whatever
 * else the string holds (ADR 0122). */
FcStr *fc_str_ascii_lower(const FcStr *s) {
    FcStr *r = fc_str_new(s->ptr, s->len);
    if (fc_secret_str_is_tracked(s)) fc_secret_track_str(r);
    ascii_cased(str_data(r), r->len, 'A', 'a' - 'A');
    return r;
}

FcStr *fc_str_ascii_upper(const FcStr *s) {
    FcStr *r = fc_str_new(s->ptr, s->len);
    if (fc_secret_str_is_tracked(s)) fc_secret_track_str(r);
    ascii_cased(str_data(r), r->len, 'a', 'A' - 'a');
    return r;
}

/* Unicode's full default case conversion (ADR 0122): tables generated
 * from the pinned Unicode version, no locale, Final_Sigma for lower().
 * ASCII text takes the loop above. Bytes that aren't UTF-8 are kept. */
#include "case_data.h"

#define COUNT(a) (sizeof(a) / sizeof((a)[0]))

/* The code point at p[0..n), n > 0, and its length; 0 when the bytes
 * there aren't one well-formed UTF-8 sequence (then one byte is kept). */
static usize utf8_at(const unsigned char *p, usize n, uint32_t *cp) {
    unsigned char b = p[0];
    usize len = b < 0x80 ? 1 : b >= 0xC2 && b <= 0xDF ? 2 : b >= 0xE0 && b <= 0xEF ? 3 : b >= 0xF0 && b <= 0xF4 ? 4 : 0;
    if (len == 0 || len > n) return 0;
    uint32_t c = len == 1 ? b : b & (0x7F >> len);
    for (usize i = 1; i < len; i++) {
        if ((p[i] & 0xC0) != 0x80) return 0;
        c = c << 6 | (p[i] & 0x3F);
    }
    if ((len == 3 && (c < 0x800 || (c >= 0xD800 && c <= 0xDFFF))) || (len == 4 && (c < 0x10000 || c > 0x10FFFF))) return 0;
    *cp = c;
    return len;
}

/* The code point ending just before p[end], and where it starts; false
 * at the start or at bytes that aren't UTF-8. */
static bool utf8_before(const unsigned char *p, usize end, uint32_t *cp, usize *start) {
    usize i = end;
    while (i > 0 && end - i < 4) {
        i--;
        if ((p[i] & 0xC0) == 0x80) continue;
        if (utf8_at(p + i, end - i, cp) != end - i) return false;
        *start = i;
        return true;
    }
    return false;
}

static usize utf8_len(uint32_t cp) {
    return cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
}

static char *utf8_put(char *d, uint32_t cp) {
    if (cp < 0x80) {
        *d++ = (char)cp;
    } else if (cp < 0x800) {
        *d++ = (char)(0xC0 | cp >> 6);
        *d++ = (char)(0x80 | (cp & 0x3F));
    } else if (cp < 0x10000) {
        *d++ = (char)(0xE0 | cp >> 12);
        *d++ = (char)(0x80 | (cp >> 6 & 0x3F));
        *d++ = (char)(0x80 | (cp & 0x3F));
    } else {
        *d++ = (char)(0xF0 | cp >> 18);
        *d++ = (char)(0x80 | (cp >> 12 & 0x3F));
        *d++ = (char)(0x80 | (cp >> 6 & 0x3F));
        *d++ = (char)(0x80 | (cp & 0x3F));
    }
    return d;
}

/* The index of the last entry whose first code point (the low 21 bits)
 * is at most cp, or n when there is none. */
static usize last_at_most(const uint32_t *t, usize n, uint32_t cp) {
    usize lo = 0, hi = n;
    while (lo < hi) {
        usize mid = lo + (hi - lo) / 2;
        if ((t[mid] & 0x1FFFFF) <= cp) lo = mid + 1;
        else hi = mid;
    }
    return lo == 0 ? n : lo - 1;
}

static bool in_ranges(const uint32_t *t, usize n, uint32_t cp) {
    usize i = last_at_most(t, n, cp);
    return i < n && cp - (t[i] & 0x1FFFFF) <= t[i] >> 21;
}

/* What cp becomes: up to three code points in out, and how many. */
static usize case_of(uint32_t cp, bool upper, uint32_t out[3]) {
    const uint16_t (*multi)[4] = upper ? case_upper_multi : case_lower_multi;
    usize nmulti = upper ? COUNT(case_upper_multi) : COUNT(case_lower_multi);
    usize lo = 0, hi = nmulti;
    while (cp < 0x10000 && lo < hi) {
        usize mid = lo + (hi - lo) / 2;
        if (multi[mid][0] == cp) {
            usize k = 0;
            while (k < 3 && multi[mid][k + 1]) out[k] = multi[mid][k + 1], k++;
            return k;
        }
        if (multi[mid][0] < cp) lo = mid + 1;
        else hi = mid;
    }
    const uint32_t *runs = upper ? case_upper_runs : case_lower_runs;
    const int32_t *delta = upper ? case_upper_delta : case_lower_delta;
    usize n = upper ? COUNT(case_upper_runs) : COUNT(case_lower_runs);
    usize i = last_at_most(runs, n, cp);
    out[0] = cp;
    if (i < n) {
        uint32_t start = runs[i] & 0x1FFFFF, count = (runs[i] >> 21 & 0x7F) + 1, stride = (runs[i] >> 28 & 1) + 1;
        uint32_t k = cp - start;
        if (k % stride == 0 && k / stride < count) out[0] = (uint32_t)((int32_t)cp + delta[i]);
    }
    return 1;
}

/* Unicode's Final_Sigma: a capital sigma at p[at] after a cased letter
 * and before none, case-ignorable characters between. Each scan stops at
 * the first character that isn't case-ignorable, so a string's sigmas
 * read each character at most twice between them. */
static bool final_sigma(const unsigned char *p, usize n, usize at) {
    usize i = at, start;
    uint32_t c;
    bool cased = false;
    while (utf8_before(p, i, &c, &start)) {
        if (!in_ranges(case_ignorable, COUNT(case_ignorable), c)) {
            cased = in_ranges(case_cased, COUNT(case_cased), c);
            break;
        }
        i = start;
    }
    if (!cased) return false;
    for (i = at + 2; i < n;) {
        usize len = utf8_at(p + i, n - i, &c);
        if (len == 0) return true;
        if (!in_ranges(case_ignorable, COUNT(case_ignorable), c)) return !in_ranges(case_cased, COUNT(case_cased), c);
        i += len;
    }
    return true;
}

/* Maps s->ptr[from..] into d, or only measures it when d is NULL; the
 * bytes before `from` are ASCII. Gives the length of the mapped part, or
 * SIZE_MAX when that doesn't fit (up to 3 bytes out per byte in: U+0390
 * is 2 bytes, its capital 6). */
static usize case_map(const FcStr *s, usize from, bool upper, char *d) {
    const unsigned char *p = (const unsigned char *)s->ptr;
    usize n = s->len, total = 0;
    for (usize i = from; i < n;) {
        uint32_t cp, out[3];
        usize len = utf8_at(p + i, n - i, &cp), k;
        if (len == 0) {
            if (d) *d++ = (char)p[i];
            if (__builtin_add_overflow(total, 1, &total)) return SIZE_MAX;
            i++;
            continue;
        }
        if (cp < 0x80) {
            out[0] = upper ? (cp >= 'a' && cp <= 'z' ? cp - 32 : cp) : (cp >= 'A' && cp <= 'Z' ? cp + 32 : cp);
            k = 1;
        } else if (!upper && cp == 0x3A3) {
            out[0] = final_sigma(p, n, i) ? 0x3C2 : 0x3C3;
            k = 1;
        } else {
            k = case_of(cp, upper, out);
        }
        for (usize j = 0; j < k; j++) {
            if (d) d = utf8_put(d, out[j]);
            if (__builtin_add_overflow(total, utf8_len(out[j]), &total)) return SIZE_MAX;
        }
        i += len;
    }
    return total;
}

static FcStr *cased(const FcStr *s, bool upper) {
    /* Most text is ASCII: mapped as ASCII, and kept unless a byte had
     * its top bit set (one loop, which vectorizes). */
    bool secret = fc_secret_str_is_tracked(s);
    FcStr *r = fc_str_new(s->ptr, s->len);
    if (secret) fc_secret_track_str(r);
    char *d = str_data(r);
    if ((upper ? ascii_cased(d, r->len, 'a', 'A' - 'a') : ascii_cased(d, r->len, 'A', 'a' - 'A')) < 0x80) return r;
    fc_str_release(r);
    usize ascii = 0;
    while ((unsigned char)s->ptr[ascii] < 0x80) ascii++;
    usize rest = case_map(s, ascii, upper, NULL);
    if (rest > STR_MAX - ascii) fc_panic(FC_LOC, "string too large: %zu + %zu bytes", ascii, rest);
    r = str_alloc(ascii + rest);
    if (secret) fc_secret_track_str(r);
    d = str_data(r);
    memcpy(d, s->ptr, ascii);
    if (upper) ascii_cased(d, ascii, 'a', 'A' - 'a');
    else ascii_cased(d, ascii, 'A', 'a' - 'A');
    case_map(s, ascii, upper, d + ascii);
    return r;
}

FcStr *fc_str_lower(const FcStr *s) {
    return cased(s, false);
}

FcStr *fc_str_upper(const FcStr *s) {
    return cased(s, true);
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
    if (fc_secret_str_is_tracked(s)) fc_secret_track_str(*out);
    return true;
}

bool fc_str_strip_suffix(const FcStr *s, const FcStr *p, FcStr **out) {
    if (!fc_str_ends_with(s, p)) return false;
    *out = fc_str_new(s->ptr, s->len - p->len);
    if (fc_secret_str_is_tracked(s)) fc_secret_track_str(*out);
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
    if (fc_secret_str_is_tracked(s)) fc_secret_track_arr(a);
    return a;
}

const char *fc_cstr_borrow(const FcStr *s, const char *f, int l) {
    if (s->len == 0) return "";
    if (memchr(s->ptr, 0, s->len)) fc_panic(f, l, "a string passed to C contains a NUL byte, where C would stop reading");
    if (s->ptr[s->len] == '\0') return s->ptr;
    char *p = fc_alloc(fc_rt_al, s->len + 1);
    memcpy(p, s->ptr, s->len);
    p[s->len] = '\0';
    if (fc_secret_str_is_tracked(s)) fc_secret_track(p);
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
