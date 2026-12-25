/* The freestanding C library of fastc's browser build (ADR 0076, section 4).
 *
 * A browser-local view is the same C the native build compiles, linked for
 * wasm32 against this file instead of a system libc. The host gives each
 * interaction a fresh instance: it writes the request into the input buffer,
 * calls fc_wasm_run, and reads standard output back. Nothing outlives the
 * instance, so the allocator only bumps and `free` keeps nothing.
 *
 * Correctness is the native build's: integer and string formatting follow
 * C99, floats print the exact decimal value rounded half to even (as glibc
 * does in the default rounding mode), and strtod rounds correctly. A program
 * that would exit or abort records its status and traps, which ends the
 * instance; the host reads the status from fc_wasm_status. */
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------ host face */

#define FC_WASM_INPUT_MAX (64u * 1024u)
#define FC_WASM_HEAP_MAX (64u * 1024u * 1024u)

struct FcWasmFile {
    char *ptr;
    size_t len, cap;
    bool full; /* bytes past the cap were dropped: the host refuses the run */
};

static struct FcWasmFile files[3];
FILE *stdin = &files[0], *stdout = &files[1], *stderr = &files[2];

static char input[FC_WASM_INPUT_MAX];
static size_t input_len, input_pos;
static int status = -1; /* -1: still running */

int main(void);

__attribute__((export_name("fc_wasm_input"))) char *fc_wasm_input(size_t len) {
    if (len > sizeof input) return NULL;
    input_len = len;
    input_pos = 0;
    return input;
}

__attribute__((export_name("fc_wasm_run"))) int fc_wasm_run(void) {
    status = main();
    return status;
}

__attribute__((export_name("fc_wasm_status"))) int fc_wasm_status(void) { return status; }
__attribute__((export_name("fc_wasm_out_ptr"))) const char *fc_wasm_out_ptr(void) { return stdout->ptr; }
__attribute__((export_name("fc_wasm_out_len"))) size_t fc_wasm_out_len(void) { return stdout->full ? (size_t)-1 : stdout->len; }
__attribute__((export_name("fc_wasm_err_ptr"))) const char *fc_wasm_err_ptr(void) { return stderr->ptr; }
__attribute__((export_name("fc_wasm_err_len"))) size_t fc_wasm_err_len(void) { return stderr->len; }

_Noreturn void _exit(int code) {
    status = code & 0xff;
    __builtin_trap();
}
_Noreturn void exit(int code) { _exit(code); }
_Noreturn void abort(void) { _exit(134); }

/* There is no time, file or environment in a view; atexit hooks report
 * resource use, which the browser build doesn't track. */
int atexit(void (*fn)(void)) {
    (void)fn;
    return 0;
}
char *getenv(const char *name) {
    (void)name;
    return NULL;
}

/* Map hashing is seeded to resist flooding by a remote peer; a browser-local
 * view hashes only what its own page holds, so a fixed seed is enough. */
int getentropy(void *buf, size_t len) {
    unsigned char *p = buf;
    uint64_t x = 0x9e3779b97f4a7c15ull;
    for (size_t i = 0; i < len; i++) {
        x ^= x >> 33;
        x *= 0xff51afd7ed558ccdull;
        p[i] = (unsigned char)(x >> 56);
    }
    return 0;
}

/* --------------------------------------------------------------- memory */

extern unsigned char __heap_base;
static uintptr_t heap_top;

void *malloc(size_t n) {
    if (!heap_top) heap_top = (uintptr_t)&__heap_base;
    uintptr_t start = (heap_top + 15) & ~(uintptr_t)15;
    if (n > FC_WASM_HEAP_MAX || start + 16 + n > FC_WASM_HEAP_MAX) return NULL;
    uintptr_t end = start + 16 + n; /* 16 header bytes keep the size */
    size_t have = __builtin_wasm_memory_size(0) * 65536u;
    if (end > have) {
        size_t pages = (end - have + 65535u) / 65536u;
        if (__builtin_wasm_memory_grow(0, pages) == (size_t)-1) return NULL;
    }
    *(size_t *)start = n;
    heap_top = end;
    return (void *)(start + 16);
}

void *calloc(size_t n, size_t size) {
    if (size && n > (size_t)-1 / size) return NULL;
    void *p = malloc(n * size);
    if (p) memset(p, 0, n * size);
    return p;
}

void free(void *p) { (void)p; }

void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    size_t old = *(size_t *)((char *)p - 16);
    if (n <= old) {
        *(size_t *)((char *)p - 16) = n;
        return p;
    }
    void *q = malloc(n);
    if (q) memcpy(q, p, old);
    return q;
}

void *memcpy(void *restrict d, const void *restrict s, size_t n) {
    unsigned char *a = d;
    const unsigned char *b = s;
    while (n--) *a++ = *b++;
    return d;
}

void *memmove(void *d, const void *s, size_t n) {
    unsigned char *a = d;
    const unsigned char *b = s;
    if (a < b) {
        while (n--) *a++ = *b++;
    } else {
        while (n--) a[n] = b[n];
    }
    return d;
}

void *memset(void *d, int c, size_t n) {
    unsigned char *a = d;
    while (n--) *a++ = (unsigned char)c;
    return d;
}

int memcmp(const void *x, const void *y, size_t n) {
    const unsigned char *a = x, *b = y;
    for (size_t i = 0; i < n; i++)
        if (a[i] != b[i]) return a[i] < b[i] ? -1 : 1;
    return 0;
}

void *memchr(const void *s, int c, size_t n) {
    const unsigned char *a = s;
    for (size_t i = 0; i < n; i++)
        if (a[i] == (unsigned char)c) return (void *)(a + i);
    return NULL;
}

void *memmem(const void *h, size_t hn, const void *nd, size_t nn) {
    if (!nn) return (void *)h;
    if (nn > hn) return NULL;
    const unsigned char *a = h;
    for (size_t i = 0; i + nn <= hn; i++)
        if (a[i] == *(const unsigned char *)nd && !memcmp(a + i, nd, nn)) return (void *)(a + i);
    return NULL;
}

size_t strlen(const char *s) {
    size_t n = 0;
    while (s[n]) n++;
    return n;
}

int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) a++, b++;
    return (unsigned char)*a - (unsigned char)*b;
}

int strncmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) {
        if (*a != *b) return (unsigned char)*a - (unsigned char)*b;
        if (!*a) return 0;
    }
    return 0;
}

int atoi(const char *s) {
    bool neg = false;
    int v = 0;
    while (*s == ' ' || (*s >= '\t' && *s <= '\r')) s++;
    if (*s == '+' || *s == '-') neg = *s++ == '-';
    while (*s >= '0' && *s <= '9') v = v * 10 + (*s++ - '0');
    return neg ? -v : v;
}

/* ------------------------------------------------------------- streams */

#define FC_WASM_OUT_MAX (8u * 1024u * 1024u)

static void put(FILE *f, const char *p, size_t n) {
    if (f == stdin || f->full) return;
    if (n > FC_WASM_OUT_MAX - f->len) {
        f->full = true;
        return;
    }
    if (f->len + n > f->cap) {
        size_t cap = f->cap ? f->cap : 4096;
        while (cap < f->len + n) cap *= 2;
        char *q = realloc(f->ptr, cap);
        if (!q) {
            f->full = true;
            return;
        }
        f->ptr = q;
        f->cap = cap;
    }
    memcpy(f->ptr + f->len, p, n);
    f->len += n;
}

int getchar(void) { return input_pos < input_len ? (unsigned char)input[input_pos++] : EOF; }

int fputc(int c, FILE *f) {
    char b = (char)c;
    put(f, &b, 1);
    return (unsigned char)c;
}
int putchar(int c) { return fputc(c, stdout); }
int fputs(const char *s, FILE *f) {
    put(f, s, strlen(s));
    return 0;
}
size_t fwrite(const void *p, size_t size, size_t n, FILE *f) {
    if (size && n > (size_t)-1 / size) return 0;
    put(f, p, size * n);
    return n;
}
int fflush(FILE *f) {
    (void)f;
    return 0;
}

/* The host reads a run's output when the call returns, so there is no
 * buffering mode to choose: every mode is accepted and changes nothing. */
int setvbuf(FILE *f, char *buf, int mode, size_t size) {
    (void)f; (void)buf; (void)size;
    return mode == _IOFBF || mode == _IOLBF || mode == _IONBF ? 0 : -1;
}

/* --------------------------------------------- exact decimals of doubles */

/* An unsigned big integer, least significant 32-bit limb first. 2^1024 and
 * 5^1074 * 2^53 both fit in 90 limbs; parsing 800 digits scaled by up to
 * 10^1130 needs about 120 more. */
#define BIG_LIMBS 260
typedef struct {
    uint32_t d[BIG_LIMBS];
    int n;
} Big;

static void big_set(Big *b, uint64_t v) {
    b->n = 0;
    while (v) {
        b->d[b->n++] = (uint32_t)v;
        v >>= 32;
    }
}

static void big_mul_small(Big *b, uint32_t m, uint32_t add) {
    uint64_t carry = add;
    for (int i = 0; i < b->n; i++) {
        uint64_t t = (uint64_t)b->d[i] * m + carry;
        b->d[i] = (uint32_t)t;
        carry = t >> 32;
    }
    if (carry) {
        if (b->n == BIG_LIMBS) __builtin_trap();
        b->d[b->n++] = (uint32_t)carry;
    }
}

static void big_shl(Big *b, int bits) {
    int limbs = bits / 32, r = bits % 32;
    if (!b->n) return;
    if (b->n + limbs + 1 > BIG_LIMBS) __builtin_trap();
    b->d[b->n + limbs] = 0;
    for (int i = b->n - 1; i >= 0; i--) {
        uint64_t v = (uint64_t)b->d[i] << r;
        b->d[i + limbs + 1] |= (uint32_t)(v >> 32);
        b->d[i + limbs] = (uint32_t)v;
    }
    for (int i = 0; i < limbs; i++) b->d[i] = 0;
    b->n += limbs + 1;
    while (b->n && !b->d[b->n - 1]) b->n--;
}

/* Divides by `m`, returning the remainder. */
static uint32_t big_div_small(Big *b, uint32_t m) {
    uint64_t rem = 0;
    for (int i = b->n - 1; i >= 0; i--) {
        uint64_t t = (rem << 32) | b->d[i];
        b->d[i] = (uint32_t)(t / m);
        rem = t % m;
    }
    while (b->n && !b->d[b->n - 1]) b->n--;
    return (uint32_t)rem;
}

static int big_cmp(const Big *a, const Big *b) {
    if (a->n != b->n) return a->n < b->n ? -1 : 1;
    for (int i = a->n - 1; i >= 0; i--)
        if (a->d[i] != b->d[i]) return a->d[i] < b->d[i] ? -1 : 1;
    return 0;
}

static void big_sub(Big *a, const Big *b) { /* a -= b, a >= b */
    int64_t borrow = 0;
    for (int i = 0; i < a->n; i++) {
        int64_t t = (int64_t)a->d[i] - (i < b->n ? b->d[i] : 0) - borrow;
        borrow = t < 0;
        a->d[i] = (uint32_t)(t + (borrow ? (int64_t)1 << 32 : 0));
    }
    while (a->n && !a->d[a->n - 1]) a->n--;
}

static int big_bits(const Big *b) {
    if (!b->n) return 0;
    return 32 * (b->n - 1) + (32 - __builtin_clz(b->d[b->n - 1]));
}

static int big_bit(const Big *b, int i) {
    return i / 32 < b->n ? (int)((b->d[i / 32] >> (i % 32)) & 1) : 0;
}

/* The exact decimal digits of a finite, non-negative double: `digits` holds
 * them without leading zeros (just "0" for zero), and the value is
 * 0.digits * 10^point. Returns the digit count. */
static int exact_digits(double x, char *digits, int *point) {
    union {
        double f;
        uint64_t u;
    } v = {x};
    int ebits = (int)((v.u >> 52) & 0x7ff);
    uint64_t m = v.u & ((1ull << 52) - 1);
    int e;
    if (ebits) {
        m |= 1ull << 52;
        e = ebits - 1075;
    } else {
        e = -1074;
    }
    if (!m) {
        digits[0] = '0';
        *point = 1;
        return 1;
    }
    Big b;
    big_set(&b, m);
    int frac = 0; /* the value is b / 10^frac */
    if (e > 0) {
        big_shl(&b, e);
    } else {
        for (int i = 0; i < -e; i++) big_mul_small(&b, 5, 0);
        frac = -e;
    }
    char rev[1200];
    int n = 0;
    while (b.n) {
        uint32_t r = big_div_small(&b, 1000000000u);
        for (int i = 0; i < 9; i++) {
            rev[n++] = (char)('0' + r % 10);
            r /= 10;
        }
    }
    while (n > 1 && rev[n - 1] == '0') n--;
    for (int i = 0; i < n; i++) digits[i] = rev[n - 1 - i];
    *point = n - frac;
    return n;
}

/* Rounds digits[0..n) to keep `keep` of them, half to even on the exact
 * value; a carry out of the top shifts the point. Returns the new count
 * (which may be `keep` + 0 with *point moved). */
static int round_digits(char *digits, int n, int keep, int *point) {
    if (keep >= n) return n;
    if (keep < 0) return 0;
    bool up;
    if (digits[keep] > '5') {
        up = true;
    } else if (digits[keep] < '5') {
        up = false;
    } else {
        bool rest = false;
        for (int i = keep + 1; i < n; i++)
            if (digits[i] != '0') rest = true;
        up = rest || (keep > 0 && (digits[keep - 1] - '0') % 2 == 1);
        /* keep == 0 and an exact half: the digit before is an implied 0 */
    }
    if (up) {
        int i = keep - 1;
        while (i >= 0 && digits[i] == '9') digits[i--] = '0';
        if (i >= 0) {
            digits[i]++;
        } else {
            memmove(digits + 1, digits, (size_t)keep);
            digits[0] = '1';
            (*point)++;
            return keep + 1;
        }
    }
    return keep;
}

typedef struct {
    char *out;
    size_t cap, len;
    FILE *f;
} Sink;

static void emit(Sink *s, const char *p, size_t n) {
    if (s->f) {
        put(s->f, p, n);
    } else {
        for (size_t i = 0; i < n; i++) {
            if (s->len + 1 < s->cap) s->out[s->len] = p[i];
            s->len++;
        }
        return;
    }
    s->len += n;
}

static void emit_pad(Sink *s, char c, int n) {
    while (n-- > 0) emit(s, &c, 1);
}

/* %.*e and %.*f (and %g, which picks between them) of a double. */
static void fmt_double(Sink *s, double x, char conv, int prec, int width, bool left, bool zero) {
    char buf[1400];
    int len = 0;
    union {
        double f;
        uint64_t u;
    } v = {x};
    bool neg = v.u >> 63;
    if (neg) x = -x;
    if (__builtin_isnan(x) || __builtin_isinf(x)) {
        const char *w = __builtin_isnan(x) ? "nan" : "inf";
        if (neg) buf[len++] = '-';
        memcpy(buf + len, w, 3);
        len += 3;
        zero = false;
    } else {
        static char digits[1200];
        int point;
        int n = exact_digits(x, digits, &point);
        bool is_zero = n == 1 && digits[0] == '0';
        if (prec < 0) prec = 6;
        if (conv == 'g') {
            int p = prec ? prec : 1;
            int pt = point;
            int k = is_zero ? 1 : round_digits(digits, n, p, &pt);
            (void)k;
            int x10 = is_zero ? 0 : pt - 1;
            n = exact_digits(x, digits, &point); /* restore for the real pass */
            if (x10 >= -4 && x10 < p) {
                conv = 'f';
                prec = p - 1 - x10;
            } else {
                conv = 'e';
                prec = p - 1;
            }
            /* %g drops trailing zeros (no # flag in fastc's formats) */
            char tmp[1400];
            Sink t = {tmp, sizeof tmp, 0, NULL};
            fmt_double(&t, x, conv, prec, 0, false, false);
            size_t tl = t.len < sizeof tmp ? t.len : sizeof tmp - 1;
            size_t epos = tl;
            for (size_t i = 0; i < tl; i++)
                if (tmp[i] == 'e') epos = i;
            size_t end = epos;
            if (memchr(tmp, '.', epos)) {
                while (end > 0 && tmp[end - 1] == '0') end--;
                if (end > 0 && tmp[end - 1] == '.') end--;
            }
            if (neg) buf[len++] = '-';
            memcpy(buf + len, tmp, end);
            len += (int)end;
            memcpy(buf + len, tmp + epos, tl - epos);
            len += (int)(tl - epos);
            goto pad;
        }
        if (neg) buf[len++] = '-';
        if (conv == 'e') {
            int x10 = 0;
            if (!is_zero) {
                n = round_digits(digits, n, prec + 1, &point);
                x10 = point - 1;
            }
            buf[len++] = is_zero ? '0' : digits[0];
            if (prec > 0) buf[len++] = '.';
            for (int i = 1; i <= prec && len < (int)sizeof buf - 8; i++)
                buf[len++] = (!is_zero && i < n) ? digits[i] : '0';
            buf[len++] = 'e';
            buf[len++] = x10 < 0 ? '-' : '+';
            int a = x10 < 0 ? -x10 : x10;
            if (a >= 100) buf[len++] = (char)('0' + a / 100);
            buf[len++] = (char)('0' + a / 10 % 10);
            buf[len++] = (char)('0' + a % 10);
        } else {
            /* keep every digit left of the point and `prec` right of it */
            int keep = point + prec;
            if (!is_zero) {
                if (keep < 0) {
                    n = 0;
                } else {
                    n = round_digits(digits, n, keep, &point);
                }
            }
            if (is_zero || n == 0) {
                buf[len++] = '0';
            } else if (point <= 0) {
                buf[len++] = '0';
            } else {
                for (int i = 0; i < point && len < (int)sizeof buf - 2; i++) buf[len++] = i < n ? digits[i] : '0';
            }
            if (prec > 0) {
                buf[len++] = '.';
                for (int i = 0; i < prec && len < (int)sizeof buf - 1; i++) {
                    int at = point + i; /* digit index of 10^-(i+1) */
                    buf[len++] = (!is_zero && at >= 0 && at < n) ? digits[at] : '0';
                }
            }
        }
    }
pad:;
    int padn = width - len;
    if (left) {
        emit(s, buf, (size_t)len);
        emit_pad(s, ' ', padn);
    } else if (zero && padn > 0) {
        int sign = buf[0] == '-';
        emit(s, buf, (size_t)sign);
        emit_pad(s, '0', padn);
        emit(s, buf + sign, (size_t)(len - sign));
    } else {
        emit_pad(s, ' ', padn);
        emit(s, buf, (size_t)len);
    }
}

/* ---------------------------------------------------------- formatting */

static void fmt_uint(Sink *s, uint64_t u, bool neg, int base, bool upper, int width, int prec, bool left,
                     bool zero) {
    char tmp[24];
    int n = 0;
    const char *dig = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    do {
        tmp[n++] = dig[u % (unsigned)base];
        u /= (unsigned)base;
    } while (u);
    if (prec == 0 && n == 1 && tmp[0] == '0') n = 0;
    int digits = n > prec ? n : prec;
    int total = digits + neg;
    if (!left && !(zero && prec < 0)) emit_pad(s, ' ', width - total);
    if (neg) emit(s, "-", 1);
    if (!left && zero && prec < 0) emit_pad(s, '0', width - total);
    emit_pad(s, '0', digits - n);
    while (n) emit(s, &tmp[--n], 1);
    if (left) emit_pad(s, ' ', width - total);
}

static void vformat(Sink *s, const char *fmt, va_list ap) {
    for (const char *p = fmt; *p; p++) {
        if (*p != '%') {
            const char *q = p;
            while (*q && *q != '%') q++;
            emit(s, p, (size_t)(q - p));
            p = q - 1;
            continue;
        }
        p++;
        bool left = false, zero = false;
        for (;; p++) {
            if (*p == '-') left = true;
            else if (*p == '0') zero = true;
            else if (*p == '+' || *p == ' ' || *p == '#') __builtin_trap(); /* unused by fastc */
            else break;
        }
        int width = 0, prec = -1;
        if (*p == '*') {
            width = va_arg(ap, int);
            if (width < 0) left = true, width = -width;
            p++;
        } else {
            while (*p >= '0' && *p <= '9') width = width * 10 + (*p++ - '0');
        }
        if (*p == '.') {
            p++;
            prec = 0;
            if (*p == '*') {
                prec = va_arg(ap, int);
                p++;
            } else {
                while (*p >= '0' && *p <= '9') prec = prec * 10 + (*p++ - '0');
            }
        }
        int size = 0; /* 1 long, 2 long long, 3 size_t */
        if (*p == 'l') {
            size = 1;
            if (*++p == 'l') size = 2, p++;
        } else if (*p == 'z') {
            size = 3;
            p++;
        }
        switch (*p) {
        case 'd':
        case 'i': {
            int64_t v = size == 2 ? va_arg(ap, long long)
                      : size == 1 ? va_arg(ap, long)
                      : size == 3 ? (int64_t)va_arg(ap, ptrdiff_t)
                                  : va_arg(ap, int);
            fmt_uint(s, v < 0 ? 0 - (uint64_t)v : (uint64_t)v, v < 0, 10, false, width, prec, left, zero);
            break;
        }
        case 'u':
        case 'x':
        case 'X': {
            uint64_t v = size == 2 ? va_arg(ap, unsigned long long)
                       : size == 1 ? va_arg(ap, unsigned long)
                       : size == 3 ? va_arg(ap, size_t)
                                   : va_arg(ap, unsigned);
            fmt_uint(s, v, false, *p == 'u' ? 10 : 16, *p == 'X', width, prec, left, zero);
            break;
        }
        case 'p':
            emit(s, "0x", 2);
            fmt_uint(s, (uintptr_t)va_arg(ap, void *), false, 16, false, 0, -1, false, false);
            break;
        case 'c': {
            char c = (char)va_arg(ap, int);
            if (!left) emit_pad(s, ' ', width - 1);
            emit(s, &c, 1);
            if (left) emit_pad(s, ' ', width - 1);
            break;
        }
        case 's': {
            const char *str = va_arg(ap, const char *);
            if (!str) str = "(null)";
            size_t n = 0;
            while ((prec < 0 || n < (size_t)prec) && str[n]) n++;
            if (!left) emit_pad(s, ' ', width - (int)n);
            emit(s, str, n);
            if (left) emit_pad(s, ' ', width - (int)n);
            break;
        }
        case 'e':
        case 'f':
        case 'g':
            fmt_double(s, va_arg(ap, double), *p, prec, width, left, zero);
            break;
        case '%':
            emit(s, "%", 1);
            break;
        default:
            __builtin_trap(); /* a conversion fastc's runtime never asks for */
        }
    }
}

int vsnprintf(char *out, size_t n, const char *fmt, va_list ap) {
    Sink s = {out, n, 0, NULL};
    vformat(&s, fmt, ap);
    if (n) out[s.len < n ? s.len : n - 1] = '\0';
    return (int)s.len;
}

int snprintf(char *out, size_t n, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vsnprintf(out, n, fmt, ap);
    va_end(ap);
    return r;
}

int vfprintf(FILE *f, const char *fmt, va_list ap) {
    Sink s = {NULL, 0, 0, f};
    vformat(&s, fmt, ap);
    return (int)s.len;
}

int fprintf(FILE *f, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vfprintf(f, fmt, ap);
    va_end(ap);
    return r;
}

int printf(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vfprintf(stdout, fmt, ap);
    va_end(ap);
    return r;
}

/* ------------------------------------------------------------- parsing */

static double make_double(uint64_t mant, int exp2) { /* mant * 2^exp2, exact */
    union {
        double f;
        uint64_t u;
    } v;
    if (!mant) return 0.0;
    /* mant has at most 53 bits; normalise into the IEEE layout */
    int bits = 64 - __builtin_clzll(mant);
    int e = exp2 + bits - 1; /* exponent of the top bit */
    if (e > 1023) {
        v.u = 0x7ffull << 52;
        return v.f;
    }
    if (e < -1022) { /* subnormal: the caller already rounded to 2^-1074 */
        v.u = mant << (exp2 + 1074);
        return v.f;
    }
    v.u = ((uint64_t)(e + 1023) << 52) | ((mant << (53 - bits)) & ((1ull << 52) - 1));
    return v.f;
}

/* Correctly rounded (half to even) decimal to double. fastc hands it only
 * text it has validated as [+-]digits[.digits][(e|E)[+-]digits]. */
double strtod(const char *str, char **end) {
    const char *p = str;
    bool neg = false;
    if (*p == '+' || *p == '-') neg = *p++ == '-';
    /* Significant digits beyond 800 can't change the rounding of a double
     * (an exact halfway point has at most 767); past that a nonzero digit
     * only matters as "something below", kept as one more digit. */
    char dig[802];
    int nd = 0, dexp = 0;
    bool seen = false, sticky = false, any = false;
    for (; (*p >= '0' && *p <= '9') || *p == '.'; p++) {
        if (*p == '.') {
            if (seen) break;
            seen = true;
            continue;
        }
        any = true;
        if (nd == 0 && *p == '0') {
            if (seen) dexp--;
            continue;
        }
        if (nd < 800) {
            dig[nd++] = *p;
            if (seen) dexp--;
        } else {
            if (*p != '0') sticky = true;
            if (!seen) dexp++;
        }
    }
    if (!any) {
        if (end) *end = (char *)str;
        return 0.0;
    }
    if (*p == 'e' || *p == 'E') {
        const char *q = p + 1;
        bool eneg = false;
        if (*q == '+' || *q == '-') eneg = *q++ == '-';
        if (*q >= '0' && *q <= '9') {
            long e = 0;
            while (*q >= '0' && *q <= '9') {
                if (e < 100000) e = e * 10 + (*q - '0');
                q++;
            }
            dexp += (int)(eneg ? -e : e);
            p = q;
        }
    }
    if (end) *end = (char *)p;
    if (sticky) dig[nd++] = '1', dexp--;
    double r;
    if (!nd) {
        r = 0.0;
    } else if (nd + dexp > 310) {
        r = __builtin_inf();
    } else if (nd + dexp < -330) {
        r = 0.0;
    } else {
        /* value = N * 10^dexp. Find q = floor(value * 2^s) with enough bits
         * past the rounding point, and whether anything was left over. */
        Big num, den;
        big_set(&num, 0);
        for (int i = 0; i < nd; i++) {
            if (!num.n) big_set(&num, (uint64_t)(dig[i] - '0'));
            else big_mul_small(&num, 10, (uint32_t)(dig[i] - '0'));
        }
        big_set(&den, 1);
        if (dexp >= 0) {
            for (int i = 0; i < dexp; i++) big_mul_small(&num, 10, 0);
        } else {
            for (int i = 0; i < -dexp; i++) big_mul_small(&den, 10, 0);
        }
        /* scale so num / den lies in [2^54, 2^55): s is the binary shift */
        int s = 54 - (big_bits(&num) - big_bits(&den));
        if (s > 0) big_shl(&num, s);
        else if (s < 0) big_shl(&den, -s);
        /* long division by shift-subtract: quotient has at most 56 bits */
        uint64_t q = 0;
        Big rem;
        big_set(&rem, 0);
        for (int i = big_bits(&num) - 1; i >= 0; i--) {
            big_shl(&rem, 1);
            if (big_bit(&num, i)) {
                if (!rem.n) big_set(&rem, 1);
                else rem.d[0] |= 1;
            }
            q <<= 1;
            if (big_cmp(&rem, &den) >= 0) {
                big_sub(&rem, &den);
                q |= 1;
            }
        }
        bool rest = rem.n != 0;
        /* value = q * 2^-s (plus `rest` below). Keep 53 bits, or fewer when
         * the result is subnormal. */
        int bits = 64 - __builtin_clzll(q);
        int lsb = (bits - 1 - s) - 52; /* exponent of the kept LSB */
        if (lsb < -1074) lsb = -1074;
        int drop = lsb + s; /* bits of q below the LSB */
        uint64_t keep;
        if (drop >= 64) { /* far below half the smallest subnormal */
            r = 0.0;
            return neg ? -r : r;
        }
        if (drop > 0) {
            keep = q >> drop;
            uint64_t below = q & ((1ull << drop) - 1);
            uint64_t halfway = 1ull << (drop - 1);
            if (below > halfway || (below == halfway && (rest || (keep & 1)))) keep++;
        } else {
            keep = q << -drop;
        }
        if (keep >> 53) { /* rounding carried into a 54th bit */
            keep >>= 1;
            lsb++;
        }
        r = make_double(keep, lsb);
    }
    return neg ? -r : r;
}

/* ----------------------------------------------------- compiler support */

/* A 128-bit product, which clang calls for i64 overflow checks on wasm32
 * (there is no compiler-rt in this build). Only the low 128 bits are kept,
 * as the builtin's contract asks. */
static void mul64(uint64_t a, uint64_t b, uint64_t *hi, uint64_t *lo) {
    uint64_t a0 = (uint32_t)a, a1 = a >> 32, b0 = (uint32_t)b, b1 = b >> 32;
    uint64_t p00 = a0 * b0, p01 = a0 * b1, p10 = a1 * b0, p11 = a1 * b1;
    uint64_t mid = (p00 >> 32) + (uint32_t)p01 + (uint32_t)p10;
    *lo = (mid << 32) | (uint32_t)p00;
    *hi = p11 + (p01 >> 32) + (p10 >> 32) + (mid >> 32);
}

__int128 __multi3(__int128 a, __int128 b) {
    uint64_t al = (uint64_t)a, ah = (uint64_t)((unsigned __int128)a >> 64);
    uint64_t bl = (uint64_t)b, bh = (uint64_t)((unsigned __int128)b >> 64);
    uint64_t hi, lo;
    mul64(al, bl, &hi, &lo);
    hi += al * bh + ah * bl;
    return (__int128)(((unsigned __int128)hi << 64) | lo);
}

/* The halves of a 128-bit integer: the shifts below may not use one. */
typedef union { __int128 all; struct { unsigned long long lo, hi; } half; } Halves;

/* 128-bit shifts, for 0 <= n < 128, also for the division below. */
__int128 __ashlti3(__int128 a, int n) {
    Halves x = { .all = a };
    if (n >= 64) {
        x.half.hi = x.half.lo << (n - 64);
        x.half.lo = 0;
    } else if (n > 0) {
        x.half.hi = x.half.hi << n | x.half.lo >> (64 - n);
        x.half.lo <<= n;
    }
    return x.all;
}

__int128 __lshrti3(__int128 a, int n) {
    Halves x = { .all = a };
    if (n >= 64) {
        x.half.lo = x.half.hi >> (n - 64);
        x.half.hi = 0;
    } else if (n > 0) {
        x.half.lo = x.half.lo >> n | x.half.hi << (64 - n);
        x.half.hi >>= n;
    }
    return x.all;
}

/* Division for exact decimals (runtime dec.c, fmt.c), one bit at a time. */
static unsigned __int128 udivmod(unsigned __int128 a, unsigned __int128 b, unsigned __int128 *rem) {
    unsigned __int128 q = 0, r = 0;
    for (int i = 127; i >= 0; i--) {
        int carry = (int)(r >> 127);
        r = (r << 1) | ((a >> i) & 1);
        if (carry || r >= b) {
            r -= b;
            q |= (unsigned __int128)1 << i;
        }
    }
    *rem = r;
    return q;
}

unsigned __int128 __udivti3(unsigned __int128 a, unsigned __int128 b) {
    unsigned __int128 r;
    return udivmod(a, b, &r);
}

unsigned __int128 __umodti3(unsigned __int128 a, unsigned __int128 b) {
    unsigned __int128 r;
    (void)udivmod(a, b, &r);
    return r;
}
