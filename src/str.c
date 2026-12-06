#include "fastc/str.h"

#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static bool is_space(char c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\v' || c == '\f';
}

static bool bytes_eq(const char *a, const char *b, usize n) {
    return n == 0 || memcmp(a, b, n) == 0;
}

Str str_from_cstr(const char *cstr) {
    return cstr ? (Str){ cstr, strlen(cstr) } : (Str){ "", 0 };
}

bool str_eq(Str a, Str b) {
    return a.len == b.len && bytes_eq(a.ptr, b.ptr, a.len);
}

int str_cmp(Str a, Str b) {
    usize n = a.len < b.len ? a.len : b.len;
    int c = n ? memcmp(a.ptr, b.ptr, n) : 0;
    if (c) return c;
    return (a.len > b.len) - (a.len < b.len);
}

bool str_starts_with(Str s, Str prefix) {
    return s.len >= prefix.len && bytes_eq(s.ptr, prefix.ptr, prefix.len);
}

bool str_ends_with(Str s, Str suffix) {
    return s.len >= suffix.len && bytes_eq(s.ptr + s.len - suffix.len, suffix.ptr, suffix.len);
}

OptIndex str_find(Str hay, Str needle) {
    if (needle.len == 0) return Some(OptIndex, 0);
    if (needle.len > hay.len) return None(OptIndex);
    usize last = hay.len - needle.len;
    for (usize i = 0; i <= last; i++) {
        const char *hit = memchr(hay.ptr + i, needle.ptr[0], last - i + 1);
        if (!hit) break;
        i = (usize)(hit - hay.ptr);
        if (bytes_eq(hit, needle.ptr, needle.len)) return Some(OptIndex, i);
    }
    return None(OptIndex);
}

Str str_trim(Str s) {
    while (s.len && is_space(s.ptr[0])) s.ptr++, s.len--;
    while (s.len && is_space(s.ptr[s.len - 1])) s.len--;
    return s;
}

u64 str_hash(Str s) {
    u64 h = 0xcbf29ce484222325ull;
    for (usize i = 0; i < s.len; i++) {
        h ^= (u8)s.ptr[i];
        h *= 0x100000001b3ull;
    }
    return h;
}

I64Result str_parse_i64(Str s) {
    if (s.len == 0) return Err(I64Result, ERR_PARSE, "empty string is not a number");
    bool neg = s.ptr[0] == '-';
    usize i = (s.ptr[0] == '-' || s.ptr[0] == '+') ? 1 : 0;
    if (i == s.len) return Err(I64Result, ERR_PARSE, "sign without digits");

    /* Accumulate as a negative number so INT64_MIN parses. */
    i64 n = 0;
    for (; i < s.len; i++) {
        char c = s.ptr[i];
        if (c < '0' || c > '9') return Err(I64Result, ERR_PARSE, "not a decimal integer");
        if (__builtin_mul_overflow(n, 10, &n) || __builtin_sub_overflow(n, c - '0', &n))
            return Err(I64Result, ERR_OVERFLOW, "integer does not fit in i64");
    }
    if (!neg) {
        if (n == INT64_MIN) return Err(I64Result, ERR_OVERFLOW, "integer does not fit in i64");
        n = -n;
    }
    return Ok(I64Result, n);
}

bool str_split_next(Str *rest, Str sep, Str *piece) {
    ensure(sep.len > 0, "separator must not be empty");
    if (!rest->ptr) return false; /* exhausted */
    OptIndex hit = str_find(*rest, sep);
    if (hit.some) {
        *piece = (Str){ rest->ptr, hit.value };
        rest->ptr += hit.value + sep.len;
        rest->len -= hit.value + sep.len;
    } else {
        *piece = *rest;
        *rest = (Str){ NULL, 0 };
    }
    return true;
}

bool str_next_word(Str *rest, Str *word) {
    Str s = *rest;
    while (s.len && is_space(s.ptr[0])) s.ptr++, s.len--;
    if (s.len == 0) {
        *rest = s;
        return false;
    }
    usize n = 0;
    while (n < s.len && !is_space(s.ptr[n])) n++;
    *word = (Str){ s.ptr, n };
    *rest = (Str){ s.ptr + n, s.len - n };
    return true;
}

Str str_clone(Allocator a, Str s) {
    char *p = mem_alloc(a, s.len + 1, 1);
    if (s.len) memcpy(p, s.ptr, s.len);
    return (Str){ p, s.len };
}

Str str_lower(Allocator a, Str s) {
    Str out = str_clone(a, s);
    char *p = (char *)out.ptr;
    for (usize i = 0; i < out.len; i++)
        if (p[i] >= 'A' && p[i] <= 'Z') p[i] = (char)(p[i] - 'A' + 'a');
    return out;
}

void str_free(Allocator a, Str s) {
    mem_free(a, (void *)s.ptr, s.len + 1);
}

/* ---------------------------------------------------------------- StrBuf */

static void strbuf_reserve(StrBuf *b, usize extra) {
    usize need;
    if (__builtin_add_overflow(b->len, extra, &need) || __builtin_add_overflow(need, (usize)1, &need))
        panic("StrBuf size overflow");
    if (need <= b->cap) return;
    ensure(b->al.fn != NULL, "StrBuf has no allocator; initialize it with strbuf_new(alloc)");
    usize cap = b->cap ? b->cap : 16;
    while (cap < need) cap = fc_mul_size(cap, 2);
    b->ptr = mem_realloc(b->al, b->ptr, b->cap, cap, 1);
    b->cap = cap;
}

void strbuf_append(StrBuf *b, Str s) {
    strbuf_reserve(b, s.len);
    if (s.len) memcpy(b->ptr + b->len, s.ptr, s.len);
    b->len += s.len;
    b->ptr[b->len] = '\0';
}

void strbuf_append_char(StrBuf *b, char c) {
    strbuf_append(b, (Str){ &c, 1 });
}

void strbuf_appendf(StrBuf *b, const char *fmt, ...) {
    va_list ap, ap2;
    va_start(ap, fmt);
    va_copy(ap2, ap);
    int n = vsnprintf(NULL, 0, fmt, ap);
    va_end(ap);
    ensure(n >= 0, "invalid format string");
    strbuf_reserve(b, (usize)n);
    vsnprintf(b->ptr + b->len, (usize)n + 1, fmt, ap2);
    va_end(ap2);
    b->len += (usize)n;
}

Str strbuf_str(const StrBuf *b) {
    return b->ptr ? (Str){ b->ptr, b->len } : (Str){ "", 0 };
}

const char *strbuf_cstr(const StrBuf *b) {
    return b->ptr ? b->ptr : "";
}

void strbuf_clear(StrBuf *b) {
    b->len = 0;
    if (b->ptr) b->ptr[0] = '\0';
}

void strbuf_drop(StrBuf *b) {
    if (b->ptr) mem_free(b->al, b->ptr, b->cap);
    b->ptr = NULL;
    b->len = b->cap = 0;
}

void fc_drop_strbuf(void *strbuf) {
    strbuf_drop(strbuf);
}
