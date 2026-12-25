/* Unit tests for the runtime. End-to-end behaviour is covered by the golden
 * tests (tests/golden/); these cover what fastc programs can't reach:
 * allocator misuse, formatting corner cases and copy-on-write internals. */
#include "fastc/rt.h"

#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>

static int checks, failures;

#define CHECK(cond) do {                                                       \
    checks++;                                                                  \
    if (!(cond)) { failures++; fprintf(stderr, "  FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } \
} while (0)

/* Runs the code in a child process and requires the panic exit status. */
#define EXPECT_PANIC(...) do {                                                 \
    fflush(stdout); fflush(stderr);                                            \
    pid_t pid_ = fork();                                                       \
    if (pid_ == 0) {                                                           \
        if (!freopen("/dev/null", "w", stderr)) _exit(2);                      \
        { __VA_ARGS__; }                                                       \
        _exit(0);                                                              \
    }                                                                          \
    int st_ = 0;                                                               \
    waitpid(pid_, &st_, 0);                                                    \
    CHECK(WIFEXITED(st_) && WEXITSTATUS(st_) == 101);                          \
} while (0)

/* Under AddressSanitizer, double frees and overruns are reported by ASan
 * itself before the tracker's checks run. */
#if defined(__SANITIZE_ADDRESS__)
#define HAVE_ASAN 1
#elif defined(__has_feature)
#if __has_feature(address_sanitizer)
#define HAVE_ASAN 1
#endif
#endif

#define RUN(fn) do { printf("  %s\n", #fn); fn(); } while (0)

/* Formats one value and compares the text. */
static bool fmt_is(const FcType *t, const void *val, const FcSpec *spec, const char *want) {
    FcBuf b = { 0 };
    fc_fmt(&b, t, val, spec);
    bool ok = b.len == strlen(want) && memcmp(b.ptr, want, b.len) == 0;
    if (!ok) fprintf(stderr, "  got \"%.*s\", want \"%s\"\n", (int)b.len, b.ptr ? b.ptr : "", want);
    fc_buf_drop(&b);
    return ok;
}

static bool float_is(f64 x, const char *want) {
    return fmt_is(&fc_t_float, &x, NULL, want);
}

static void test_panic(void) {
    EXPECT_PANIC(fc_panic(FC_LOC, "boom %d", 1));
    EXPECT_PANIC((void)fc_mul_size(SIZE_MAX, 2));
    EXPECT_PANIC((void)fc_add(INT64_MAX, 1, FC_LOC));
    EXPECT_PANIC((void)fc_idiv(1, 0, FC_LOC));
    EXPECT_PANIC((void)fc_flt(NAN, 1.0, FC_LOC));
    CHECK(fc_idiv(-7, 2, FC_LOC) == -4 && fc_mod(-7, 2, FC_LOC) == 1);
    CHECK(fc_idiv(7, -2, FC_LOC) == -3 && fc_mod(7, -2, FC_LOC) == 1);
}

static void test_room(void) {
    CHECK(fc_room(INT64_MAX - 7, 1, 1, 7, true) && !fc_room(INT64_MAX - 7, 1, 0, 8, true));
    CHECK(fc_room(INT64_MAX - 6, 2, 0, 3, false) && !fc_room(INT64_MAX - 5, 2, 0, 3, false));
    CHECK(fc_room(INT64_MAX, 5, 3, 3, false) && fc_room(INT64_MAX, 5, 4, 3, true));
    CHECK(fc_room(INT64_MIN, 1, INT64_MIN, -1, false) && !fc_room(INT64_MIN, 1, INT64_MIN, INT64_MAX, true));
    CHECK(!fc_room(0, INT64_MAX, 0, 3, false));
}

static void test_fixed(void) {
    EXPECT_PANIC((void)fc_add_byte(250, 6, FC_LOC));
    EXPECT_PANIC((void)fc_sub_u64(0, 1, FC_LOC));
    EXPECT_PANIC((void)fc_mul_i32(INT32_MAX, 2, FC_LOC));
    EXPECT_PANIC((void)fc_neg_i8(INT8_MIN, FC_LOC));
    EXPECT_PANIC((void)fc_idiv_i16(INT16_MIN, -1, FC_LOC));
    EXPECT_PANIC((void)fc_mod_u32(1, 0, FC_LOC));
    CHECK(fc_add_byte(250, 5, FC_LOC) == 255);
    CHECK(fc_add_u64(UINT64_MAX - 1, 1, FC_LOC) == UINT64_MAX);
    CHECK(fc_idiv_i8(-7, 2, FC_LOC) == -4 && fc_mod_i8(-7, 2, FC_LOC) == 1);
    CHECK(fc_idiv_i8(-7, -2, FC_LOC) == 4 && fc_mod_i8(-7, -2, FC_LOC) == 1);
    CHECK(fc_mod_i8(INT8_MIN, -1, FC_LOC) == 0);

    EXPECT_PANIC((void)fc_to_byte_s(256, FC_LOC));
    EXPECT_PANIC((void)fc_to_byte_s(-1, FC_LOC));
    EXPECT_PANIC((void)fc_to_u64_s(-1, FC_LOC));
    EXPECT_PANIC((void)fc_to_int_u((u64)INT64_MAX + 1, FC_LOC));
    EXPECT_PANIC((void)fc_to_i32_u((u64)INT32_MAX + 1, FC_LOC));
    CHECK(fc_to_i8_s(-128, FC_LOC) == -128 && fc_to_byte_u(255, FC_LOC) == 255);
    CHECK(fc_to_int_u((u64)INT64_MAX, FC_LOC) == INT64_MAX);

    uint8_t b = 7;
    int8_t n = -5;
    uint64_t big = UINT64_MAX;
    CHECK(fmt_is(&fc_t_byte, &b, NULL, "7"));
    CHECK(fmt_is(&fc_t_i8, &n, NULL, "-5"));
    CHECK(fmt_is(&fc_t_u64, &big, NULL, "18446744073709551615"));
    CHECK(fmt_is(&fc_t_byte, &b, &(FcSpec){ 0, 3, -1 }, "  7"));
}

/* Deterministic failure without relying on host memory pressure. */
typedef struct {
    usize calls;
    usize fail_at;
} FaultAlloc;

static void *fault_alloc(void *ctx, void *old, usize old_size, usize new_size) {
    FaultAlloc *f = ctx;
    if (new_size && ++f->calls == f->fail_at) return NULL;
    return fc_heap.fn(fc_heap.ctx, old, old_size, new_size);
}

#include "resource_accounting.h"

static void test_alloc_failure(void) {
    FaultAlloc f = { .fail_at = 1 };
    FcAlloc a = { fault_alloc, &f };
    CHECK(fc_alloc(a, 0) == NULL && f.calls == 0);
    EXPECT_PANIC((void)fc_alloc(a, 8));
    EXPECT_PANIC((void)fc_grow(a, NULL, 0, 8));
    f.fail_at = 2;
    unsigned char *p = fc_alloc(a, 8);
    p[0] = 42;
    EXPECT_PANIC((void)fc_realloc(a, p, 8, 16));
    EXPECT_PANIC((void)fc_grow(a, p, 8, 16));
    /* Exercise the allocator contract directly, outside the fatal wrapper. */
    CHECK(a.fn(a.ctx, p, 8, 16) == NULL);
    CHECK(p[0] == 42);
    CHECK(fc_realloc(a, p, 8, 0) == NULL && f.calls == 2);
#if defined(__linux__)
    CHECK(fc_heap.fn(fc_heap.ctx, NULL, 0, SIZE_MAX) == NULL);
    unsigned char *original = fc_alloc(fc_heap, 8);
    original[0] = 17;
    CHECK(fc_heap.fn(fc_heap.ctx, original, 8, SIZE_MAX) == NULL);
    CHECK(original[0] == 17);
    fc_free(fc_heap, original, 8);
    EXPECT_PANIC((void)fc_grow(fc_heap, NULL, 0, SIZE_MAX));
    EXPECT_PANIC((void)fc_grow(fc_heap, NULL, 0, SIZE_MAX - (((usize)2 << 20) - 1)));
#endif
}

/* Failed tracked resize must preserve ownership and accounting. */
static void test_tracked_alloc_failure(void) {
    FaultAlloc f = { .fail_at = 2 };
    FcTracker t = { .parent = { fault_alloc, &f } };
    FcAlloc a = fc_tracker_alloc(&t);
    unsigned char *p = fc_alloc(a, 8);
    p[0] = 42;
    CHECK(t.live_count == 1 && t.live_bytes == 8);
    EXPECT_PANIC((void)fc_realloc(a, p, 8, 16));
    CHECK(a.fn(a.ctx, p, 8, 16) == NULL);
    CHECK(p[0] == 42 && t.live_count == 1 && t.live_bytes == 8);
    CHECK(t.total_allocs == 1 && t.peak_bytes == 8);
    p = fc_realloc(a, p, 8, 16);
    CHECK(p[0] == 42 && p[15] == 0);
    CHECK(t.live_count == 1 && t.live_bytes == 16);
    fc_free(a, p, 16);
    CHECK(t.live_count == 0 && t.live_bytes == 0);
}

static void test_tracker(void) {
    FcTracker t = { .parent = fc_heap };
    FcAlloc al = fc_tracker_alloc(&t);

    i64 *x = fc_alloc(al, sizeof *x);
    CHECK(*x == 0);
    f64 *xs = fc_alloc(al, 100 * sizeof *xs);
    CHECK(t.live_count == 2);
    xs = fc_realloc(al, xs, 100 * sizeof *xs, 200 * sizeof *xs);
    CHECK(xs[199] == 0.0);
    fc_free(al, xs, 200 * sizeof *xs);
    fc_free(al, x, sizeof *x);
    CHECK(t.live_count == 0 && t.live_bytes == 0);
    CHECK(fc_tracker_report(&t));

#ifndef HAVE_ASAN
    EXPECT_PANIC({ char *p = fc_alloc(al, 8); fc_free(al, p, 8); fc_free(al, p, 8); }); /* double free */
    EXPECT_PANIC({ char *p = fc_alloc(al, 8); p[8] = 'x'; fc_free(al, p, 8); });         /* overrun */
#endif
    EXPECT_PANIC({ char *p = fc_alloc(al, 8); fc_free(al, p, 16); });                    /* wrong size */

    char *leak = fc_alloc(al, 4);
    fprintf(stderr, "  (expected leak report follows)\n");
    CHECK(!fc_tracker_report(&t));
    fc_free(al, leak, 4);
}

/* Blocks of 2 MiB and more take their own mappings: growing, shrinking and
 * crossing that size in either direction keeps the contents. */
static void test_heap_big(void) {
    usize small = 1000, big = (usize)3 << 20, bigger = (usize)40 << 20;
    unsigned char *p = fc_grow(fc_heap, NULL, 0, small);
    for (usize i = 0; i < small; i++) p[i] = (unsigned char)i;
    p = fc_grow(fc_heap, p, small, big); /* malloc -> mapping */
    for (usize i = small; i < big; i++) p[i] = (unsigned char)i;
    p = fc_grow(fc_heap, p, big, bigger); /* mapping grows */
    bool same = true;
    for (usize i = 0; i < big; i++) same &= p[i] == (unsigned char)i;
    CHECK(same);
    p[bigger - 1] = 7;
    p = fc_grow(fc_heap, p, bigger, big + 1); /* mapping shrinks */
    p = fc_grow(fc_heap, p, big + 1, small);  /* mapping -> malloc */
    same = true;
    for (usize i = 0; i < small; i++) same &= p[i] == (unsigned char)i;
    CHECK(same);
    fc_free(fc_heap, p, small);
    unsigned char *z = fc_alloc(fc_heap, big);
    CHECK(z[0] == 0 && z[big - 1] == 0);
    fc_free(fc_heap, z, big);
}

/* The float formatting fast path against the original loop, which tries
 * 1 to 17 digits with snprintf and keeps the first that strtod reads back
 * as x: the same text for every value tried. */
static void ref_float(char *out, f64 x) {
    char tmp[64];
    int p;
    for (p = 1; p <= 17; p++) {
        snprintf(tmp, sizeof tmp, "%.*e", p - 1, x);
        if (strtod(tmp, NULL) == x) break;
    }
    const char *q = tmp;
    char *o = out;
    if (*q == '-') { *o++ = '-'; q++; }
    char digits[32];
    int nd = 0;
    for (; *q && *q != 'e'; q++)
        if (*q != '.') digits[nd++] = *q;
    int exp = atoi(q + 1);
    while (nd > 1 && digits[nd - 1] == '0') nd--;
    if (exp >= -4 && exp < 16) {
        if (exp >= 0) {
            for (int i = 0; i <= exp; i++) *o++ = i < nd ? digits[i] : '0';
            *o++ = '.';
            if (nd > exp + 1) for (int i = exp + 1; i < nd; i++) *o++ = digits[i];
            else *o++ = '0';
        } else {
            *o++ = '0'; *o++ = '.';
            for (int i = 0; i < -exp - 1; i++) *o++ = '0';
            for (int i = 0; i < nd; i++) *o++ = digits[i];
        }
        *o = 0;
    } else {
        *o++ = digits[0];
        if (nd > 1) { *o++ = '.'; for (int i = 1; i < nd; i++) *o++ = digits[i]; }
        sprintf(o, "e%c%02d", exp < 0 ? '-' : '+', exp < 0 ? -exp : exp);
    }
}

static u64 rng_state = 0x9e3779b97f4a7c15u;
static u64 rng(void) { /* splitmix64 */
    u64 z = (rng_state += 0x9e3779b97f4a7c15u);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9u;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebu;
    return z ^ (z >> 31);
}

static int float_mismatches;
static void float_same(f64 x) {
    if (!isfinite(x)) return; /* nan and inf are written before either path */
    char want[64];
    ref_float(want, x);
    if (!float_is(x, want) && ++float_mismatches < 10) fprintf(stderr, "  for %a\n", x);
}

static void test_float_shortest(void) {
    static const f64 p10[] = { 1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11,
                               1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22 };
    float_mismatches = 0;
    /* Edges: zero, powers of ten and two and their neighbours, the range
     * the fast path covers and just past it. */
    f64 edges[] = { 0.0, -0.0, 1e-7, 1e-8, 9.999999999999999e-8, 1e15, 999999999999999.9, 1e15 - 1,
                    5e-324, 2.2250738585072014e-308, 1.7976931348623157e308, 0.1, 0.2, 0.3, 1.0 / 3.0 };
    for (usize i = 0; i < sizeof edges / sizeof edges[0]; i++) {
        float_same(edges[i]);
        float_same(nextafter(edges[i], 0));
        float_same(nextafter(edges[i], INFINITY));
    }
    for (int k = -9; k <= 17; k++) {
        f64 v = k >= 0 ? p10[k] : 1.0 / p10[-k];
        for (int j = -3; j <= 3; j++) {
            f64 w = v;
            for (int m = 0; m < (j < 0 ? -j : j); m++) w = nextafter(w, j < 0 ? 0 : INFINITY);
            float_same(w);
            float_same(-w);
        }
    }
    for (int k = -30; k <= 60; k++) {
        f64 v = ldexp(1.0, k);
        float_same(v);
        float_same(nextafter(v, 0));
        float_same(nextafter(v, INFINITY));
    }
    for (int i = 0; i < 300000; i++) {
        u64 r = rng();
        f64 x;
        memcpy(&x, &r, sizeof x); /* any bits */
        if (isfinite(x)) float_same(x);
        /* decimals of 1 to 17 digits, as JSON carries them */
        int digits = 1 + (int)(rng() % 17), places = (int)(rng() % 12);
        u64 n = rng() % (u64)(digits >= 16 ? 9007199254740992.0 : p10[digits]);
        float_same((f64)n / p10[places]);
        float_same((f64)n * p10[places % 8]);
        /* doubles in the fast path's range, any mantissa */
        f64 y = ldexp((f64)(rng() >> 11), (int)(rng() % 74) - 76);
        float_same(y);
        float_same(-y);
    }
    CHECK(float_mismatches == 0);
}

/* fc_str_json_plain_end, 16 bytes at a time, against a byte loop: every
 * start offset of strings of every length up to 80, with the bytes it
 * stops at and bytes above 0x7f at random places. */
static void test_json_plain_end(void) {
    static const unsigned char pick[] = { 'a', 'Z', ' ', '~', 0x7f, 0x80, 0xc3, 0xa9, 0xff, 0x20, 0x1f, 0x00, '"', '\\', '\n', 0x21, 0x5b, 0x5d };
    bool same = true;
    char buf[96];
    for (int round = 0; round < 4000 && same; round++) {
        usize n = (usize)(rng() % 81);
        for (usize i = 0; i < n; i++) {
            /* mostly plain text, so runs of 16 and more occur */
            buf[i] = (char)(rng() % 8 ? 'a' + (int)(rng() % 26) : pick[rng() % sizeof pick]);
        }
        FcStr *s = fc_str_new(buf, n);
        for (usize at = 0; at <= n; at++) {
            usize want = at;
            while (want < n) {
                unsigned char c = (unsigned char)buf[want];
                if (c == '"' || c == '\\' || c < 0x20) break;
                want++;
            }
            if (fc_str_json_plain_end(s, (i64)at, FC_LOC) != (i64)want) {
                fprintf(stderr, "  length %zu from %zu: got %lld, want %zu\n", n, at, (long long)fc_str_json_plain_end(s, (i64)at, FC_LOC), want);
                same = false;
                break;
            }
        }
        fc_str_release(s);
    }
    CHECK(same);
    FcStr *e = fc_str_new("", 0);
    CHECK(fc_str_json_plain_end(e, 0, FC_LOC) == 0);
    EXPECT_PANIC((void)fc_str_json_plain_end(e, 1, FC_LOC));
    EXPECT_PANIC((void)fc_str_json_plain_end(e, -1, FC_LOC));
    fc_str_release(e);
}

static void test_format(void) {
    CHECK(float_is(1.0, "1.0"));
    CHECK(float_is(100.0, "100.0"));
    CHECK(float_is(0.1, "0.1"));
    CHECK(float_is(-2.5, "-2.5"));
    CHECK(float_is(1e16, "1e+16"));
    CHECK(float_is(1e21, "1e+21"));
    CHECK(float_is(1e-7, "1e-07"));
    CHECK(float_is(0.0001, "0.0001"));
    CHECK(float_is(1.0 / 3.0, "0.3333333333333333"));
    CHECK(float_is(NAN, "nan") && float_is(-INFINITY, "-inf"));

    f64 pi = 3.14159;
    i64 n = 42;
    CHECK(fmt_is(&fc_t_float, &pi, &(FcSpec){ 0, -1, 2 }, "3.14"));
    /* A fixed-notation result of any length is written in full. */
    f64 huge = 1e300;
    char want[400];
    snprintf(want, sizeof want, "%.2f", huge);
    CHECK(strlen(want) == 304 && fmt_is(&fc_t_float, &huge, &(FcSpec){ 0, -1, 2 }, want));
    snprintf(want, sizeof want, "%310.0f", -huge);
    CHECK(strlen(want) == 310 && fmt_is(&fc_t_float, &(f64){ -huge }, &(FcSpec){ '>', 310, 0 }, want));
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ 0, 5, -1 }, "   42"));
    /* A field of a packed record may be misaligned: read by its bytes. */
    _Alignas(8) char packed[24] = { 0 };
    memcpy(packed + 1, &n, sizeof n);
    memcpy(packed + 9, &pi, sizeof pi);
    CHECK(fmt_is(&fc_t_int, packed + 1, NULL, "42") && fmt_is(&fc_t_float, packed + 9, NULL, "3.14159"));
    CHECK(fc_val_eq(&fc_t_int, packed + 1, &n) && fc_val_eq(&fc_t_float, packed + 9, &pi));
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ '<', 5, -1 }, "42   "));
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ '^', 6, -1 }, "  42  "));
    /* `0`: zeros after the sign; nothing to pad when the value is wider;
     * nan and inf, with no digits, take spaces. */
    i64 neg = -42;
    f64 nf = -2.5, inf = INFINITY, nan_ = NAN;
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ '0', 6, -1 }, "000042"));
    CHECK(fmt_is(&fc_t_int, &neg, &(FcSpec){ '0', 6, -1 }, "-00042"));
    CHECK(fmt_is(&fc_t_int, &neg, &(FcSpec){ '0', 2, -1 }, "-42"));
    CHECK(fmt_is(&fc_t_float, &pi, &(FcSpec){ '0', 7, 2 }, "0003.14"));
    CHECK(fmt_is(&fc_t_float, &nf, &(FcSpec){ '0', 6, -1 }, "-002.5"));
    CHECK(fmt_is(&fc_t_float, &inf, &(FcSpec){ '0', 5, -1 }, "  inf"));
    CHECK(fmt_is(&fc_t_float, &nan_, &(FcSpec){ '0', 5, -1 }, "  nan"));

    FcStr *s = fc_str_new("héllo", strlen("héllo"));
    CHECK(fc_str_count(s) == 5);
    CHECK(fmt_is(&fc_t_str, &s, &(FcSpec){ '>', 7, -1 }, "  héllo")); /* width in characters */
    fc_str_release(s);
}

static void test_arrays(void) {
    FcType str_arr = { .kind = FC_T_ARR, .elem = &fc_t_str, .drop = true };
    FcArr *a = fc_arr_new(&fc_t_str, 0);
    for (int i = 0; i < 3; i++) {
        FcStr *s = fc_str_new("ab\"c", 4);
        fc_arr_push(&a, &s);
    }
    CHECK(fmt_is(&str_arr, &a, NULL, "[\"ab\\\"c\", \"ab\\\"c\", \"ab\\\"c\"]"));

    /* Copy-on-write: a shared array is copied before it changes. */
    FcArr *b = fc_arr_retain(a);
    FcStr *z = fc_str_new("z", 1);
    usize last = fc_idx(b, -1, true, FC_LOC); /* b[-1] = z, as generated code does it */
    fc_arr_unique(&b);
    fc_str_release(((FcStr **)b->data)[last]);
    ((FcStr **)b->data)[last] = z;
    CHECK(a != b && a->h.rc == 1 && b->h.rc == 1);
    CHECK(((FcStr **)a->data)[2]->len == 4 && ((FcStr **)b->data)[2]->len == 1);
    CHECK(!fc_arr_eq(a, b));

    FcStr *out;
    fc_arr_pop(&b, &out, FC_LOC);
    CHECK(b->len == 2 && out == z);
    fc_str_release(out);

    EXPECT_PANIC((void)fc_idx(a, 3, false, FC_LOC));
    EXPECT_PANIC((void)fc_idx(a, -4, true, FC_LOC));
    CHECK(fc_idx(a, -1, true, FC_LOC) == 2);

    FcArr *e = fc_arr_new(&fc_t_int, 0);
    EXPECT_PANIC(fc_arr_pop(&e, &(i64){ 0 }, FC_LOC));
    FC_ARR_PUSH(&e, i64, INT64_MAX);
    FC_ARR_PUSH(&e, i64, 1);
    EXPECT_PANIC((void)fc_arr_sum_int(e, FC_LOC));

    fc_arr_release(a);
    fc_arr_release(b);
    fc_arr_release(e);
}

/* A record as the compiler lays it out: type Pet(name: str, age: int). */
typedef struct { FcStr *name; i64 age; } Pet;
static const FcField pet_fields[] = {
    { "name", offsetof(Pet, name), &fc_t_str },
    { "age", offsetof(Pet, age), &fc_t_int },
};
static const FcType pet_t = { .kind = FC_T_REC, .name = "Pet", .size = sizeof(Pet),
                              .nfields = 2, .fields = pet_fields, .drop = true };

static void test_records(void) {
    Pet a = { fc_str_new("Rex", 3), 3 };
    CHECK(fmt_is(&pet_t, &a, NULL, "Pet(name: \"Rex\", age: 3)"));

    Pet b = a;                      /* a copy owns its own reference */
    fc_val_retain(&pet_t, &b);
    CHECK(a.name->h.rc == 2);
    CHECK(fc_val_eq(&pet_t, &a, &b));
    b.age = 4;
    CHECK(!fc_val_eq(&pet_t, &a, &b));

    /* An array of records releases every element's fields. */
    FcType pets_t = { .kind = FC_T_ARR, .elem = &pet_t, .drop = true };
    FcArr *pets = fc_arr_new(&pet_t, 0);
    fc_arr_push(&pets, &b);         /* moves b's reference into the array */
    FcArr *shared = fc_arr_retain(pets);
    fc_arr_unique(&shared);         /* copy-on-write retains the copied fields */
    CHECK(a.name->h.rc == 3);
    CHECK(fmt_is(&pets_t, &pets, NULL, "[Pet(name: \"Rex\", age: 4)]"));
    fc_arr_release(shared);
    fc_arr_release(pets);
    CHECK(a.name->h.rc == 1);
    fc_val_release(&pet_t, &a);
}

/* A sum type as the compiler lays it out:
 * type Note = Plain(text: str) | Count(n: int) | Empty */
typedef struct { uint32_t tag; union { struct { FcStr *text; } plain; struct { i64 n; } count; } u; } Note;
static const FcField plain_fields[] = { { "text", offsetof(Note, u.plain.text), &fc_t_str } };
static const FcField count_fields[] = { { "n", offsetof(Note, u.count.n), &fc_t_int } };
static const FcVariant note_variants[] = {
    { "Plain", 1, plain_fields },
    { "Count", 1, count_fields },
    { "Empty", 0, NULL },
};
static const FcType note_t = { .kind = FC_T_SUM, .name = "Note", .size = sizeof(Note),
                               .nvariants = 3, .variants = note_variants, .drop = true };

static void test_sums(void) {
    Note p = { 0 };
    p.u.plain.text = fc_str_new("hi", 2);
    Note c = { .tag = 1 };
    c.u.count.n = 7;
    Note e = { .tag = 2 };
    CHECK(fmt_is(&note_t, &p, NULL, "Plain(text: \"hi\")"));
    CHECK(fmt_is(&note_t, &c, NULL, "Count(n: 7)"));
    CHECK(fmt_is(&note_t, &e, NULL, "Empty"));

    Note q = p;                     /* retain touches only the live variant */
    fc_val_retain(&note_t, &q);
    CHECK(p.u.plain.text->h.rc == 2);
    CHECK(fc_val_eq(&note_t, &p, &q));
    CHECK(!fc_val_eq(&note_t, &p, &c));  /* different variants */
    Note c2 = { .tag = 1 };
    c2.u.count.n = 8;
    CHECK(!fc_val_eq(&note_t, &c, &c2)); /* same variant, different field */
    CHECK(fc_val_eq(&note_t, &e, &e));

    fc_val_release(&note_t, &q);
    fc_val_release(&note_t, &c);    /* no-ops: nothing counted */
    fc_val_release(&note_t, &e);
    CHECK(p.u.plain.text->h.rc == 1);
    fc_val_release(&note_t, &p);
}

/* An optional as the compiler lays it out: str? is a sum of `none` and
 * an unnamed variant holding the value. */
typedef struct { uint32_t tag; FcStr *v; } OptStr;
static const FcField some_str_fields[] = { { NULL, offsetof(OptStr, v), &fc_t_str } };
static const FcVariant opt_str_variants[] = { { "none", 0, NULL }, { NULL, 1, some_str_fields } };
static const FcType opt_str_t = { .kind = FC_T_SUM, .name = "str?", .size = sizeof(OptStr),
                                  .nvariants = 2, .variants = opt_str_variants, .drop = true };

static void test_optionals(void) {
    OptStr none = { 0 };
    OptStr some = { 1, fc_str_new("a\"b", 3) };
    CHECK(fmt_is(&opt_str_t, &none, NULL, "none"));
    CHECK(fmt_is(&opt_str_t, &some, NULL, "a\"b"));
    FcType arr_t = { .kind = FC_T_ARR, .elem = &opt_str_t, .drop = true };
    FcArr *a = fc_arr_new(&opt_str_t, 0);
    fc_arr_push(&a, &some);          /* moves `some` into the array */
    fc_arr_push(&a, &none);
    CHECK(fmt_is(&arr_t, &a, NULL, "[\"a\\\"b\", none]"));
    fc_arr_release(a);

    i64 v = 0;
    CHECK(fc_str_to_int(&FC_STR_FIXED(3, "-42", NULL).s, &v) && v == -42);
    CHECK(fc_str_to_int(&FC_STR_FIXED(19, "9223372036854775807", NULL).s, &v) && v == INT64_MAX);
    CHECK(fc_str_to_int(&FC_STR_FIXED(20, "-9223372036854775808", NULL).s, &v) && v == INT64_MIN);
    CHECK(!fc_str_to_int(&FC_STR_FIXED(19, "9223372036854775808", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(0, "", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(1, "-", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(3, "1x2", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(3, " 12", NULL).s, &v));
    /* 18 digits take the unchecked path; 19 the checked one. */
    CHECK(fc_str_to_int(&FC_STR_FIXED(18, "999999999999999999", NULL).s, &v) && v == INT64_C(999999999999999999));
    CHECK(fc_str_to_int(&FC_STR_FIXED(19, "-999999999999999999", NULL).s, &v) && v == -INT64_C(999999999999999999));
    CHECK(fc_str_to_int(&FC_STR_FIXED(19, "1000000000000000000", NULL).s, &v) && v == INT64_C(1000000000000000000));
    CHECK(fc_str_to_int(&FC_STR_FIXED(19, "0000000000000000007", NULL).s, &v) && v == 7);
    CHECK(fc_str_to_int(&FC_STR_FIXED(2, "+0", NULL).s, &v) && v == 0);
    CHECK(!fc_str_to_int(&FC_STR_FIXED(2, "1/", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(2, "1:", NULL).s, &v));
    CHECK(!fc_str_to_int(&FC_STR_FIXED(21, "99999999999999999999x", NULL).s, &v));
}

#define VALID(lit) (fc_utf8_invalid_at((const unsigned char *)(lit), sizeof(lit) - 1) == -1)
#define BAD_AT(lit) fc_utf8_invalid_at((const unsigned char *)(lit), sizeof(lit) - 1)

static bool str_is(const FcStr *s, const char *want) {
    return s->len == strlen(want) && memcmp(s->ptr, want, s->len) == 0 && s->ptr[s->len] == '\0';
}

static void test_strings(void) {
    static FcStrX lit_x = FC_STR_FIXED(2, "ab", NULL);
    FcStr *lit = &lit_x.s;
    FcStr *s = lit;
    fc_str_push(&s, lit); /* a literal is copied before it grows */
    CHECK(s != lit && str_is(s, "abab") && str_is(lit, "ab"));
    fc_str_push(&s, s);    /* onto itself */
    CHECK(str_is(s, "abababab"));
    FcStr *shared = fc_str_retain(s);
    fc_str_push(&s, lit); /* shared: the other holder keeps its value */
    CHECK(str_is(s, "ababababab") && str_is(shared, "abababab"));
    fc_str_release(shared);
    const FcStr *before = s;
    usize room = fc_str_cap(s);
    while (s->len + 2 <= room) fc_str_push(&s, lit);
    CHECK(s == before);    /* unshared with room: in place */
    usize want = s->len + 2000;
    for (int i = 0; i < 1000; i++) fc_str_push(&s, lit);
    CHECK(s->len == want && fc_str_cap(s) >= want);
    fc_str_release(s);

    FcStrX word_x = FC_STR_FIXED(6, "h\xc3\xa9llo", NULL);
    FcStr *word = &word_x.s; /* "héllo": é is bytes 1 to 2 */
    FcStr *t = fc_str_slice(word, 0, 3, FC_LOC);
    CHECK(str_is(t, "h\xc3\xa9"));
    fc_str_release(t);
    t = fc_str_slice_from(word, 6, FC_LOC);
    CHECK(str_is(t, ""));
    fc_str_release(t);
    EXPECT_PANIC((void)fc_str_slice(word, 0, 2, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice(word, 3, 1, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice(word, -1, 1, FC_LOC));
    EXPECT_PANIC((void)fc_str_slice_from(word, 7, FC_LOC));
    EXPECT_PANIC((void)fc_str_byte_at(word, 6, FC_LOC));
    CHECK(fc_str_byte_at(word, 1, FC_LOC) == 0xc3);
    FcArr *b = fc_str_bytes(word);
    CHECK(b->len == 6 && ((uint8_t *)b->data)[2] == 0xa9);
    fc_arr_release(b);

    CHECK(VALID("") && VALID("abc") && VALID("h\xc3\xa9") && VALID("\xe2\x82\xac") && VALID("\xf0\x9f\x98\x80"));
    CHECK(VALID("\xed\x9f\xbf") && VALID("\xf4\x8f\xbf\xbf"));
    CHECK(BAD_AT("ab\x80") == 2);             /* a lone continuation byte */
    CHECK(BAD_AT("a\xc0\x80") == 1);         /* overlong NUL */
    CHECK(BAD_AT("\xe0\x9f\xbf") == 0);     /* overlong 3-byte form */
    CHECK(BAD_AT("x\xed\xa0\x80") == 1);    /* a surrogate */
    CHECK(BAD_AT("\xf4\x90\x80\x80") == 0); /* past U+10FFFF */
    CHECK(BAD_AT("ok\xe2\x82") == 2);        /* cut short */
    CHECK(BAD_AT("\xff") == 0);
}

/* A match's key tables (crates/emit_c/src/keyed.rs builds them): every
 * key is found from its hash's slot, anything else is not, and an interval
 * start search lands on the last start at or below the value. */
static u64 key_hash(const char *p, usize n) {
    u64 h = 0xcbf29ce484222325ull ^ (u64)n;
    for (usize i = 0; i < n; i++) { h ^= (unsigned char)p[i]; h *= 0x100000001b3ull; }
    return h;
}

static void test_match_keys(void) {
    static const char *const words[] = { "", "a", "b", "ab", "ba", "a\0b", "a\0c", "h\xc3\xa9llo", "key", "key0", "key1" };
    static const usize lens[] = { 0, 1, 1, 2, 2, 3, 3, 6, 3, 4, 4 };
    enum { N = sizeof lens / sizeof lens[0], SIZE = 32 };
    FcStrKey slots[SIZE];
    for (usize i = 0; i < SIZE; i++) slots[i] = (FcStrKey){ NULL, 0, -1 };
    usize longest = 0, probes = 0;
    for (usize k = 0; k < N; k++) {
        usize at = (usize)key_hash(words[k], lens[k]) & (SIZE - 1), probe = 1;
        while (slots[at].region >= 0) { at = (at + 1) & (SIZE - 1); probe++; }
        slots[at] = (FcStrKey){ words[k], lens[k], (i64)k * 10 };
        if (probe > probes) probes = probe;
        if (lens[k] > longest) longest = lens[k];
    }
    for (usize k = 0; k < N; k++)
        CHECK(fc_str_key_find(&FC_STR_FIXED(lens[k], words[k], NULL).s, slots, SIZE - 1, probes, longest) == (i64)k * 10);
    static const char *const others[] = { "c", "a\0", "a\0d", "abc", "key2", "hello!", "keyword" };
    static const usize other_lens[] = { 1, 2, 3, 3, 4, 6, 7 };
    for (usize k = 0; k < sizeof other_lens / sizeof other_lens[0]; k++)
        CHECK(fc_str_key_find(&FC_STR_FIXED(other_lens[k], others[k], NULL).s, slots, SIZE - 1, probes, longest) == -1);

    static const i64 starts[] = { INT64_MIN, -5, 0, 1, 10, INT64_MAX };
    CHECK(fc_key_bounds_i64(INT64_MIN, starts, 6) == 0);
    CHECK(fc_key_bounds_i64(-6, starts, 6) == 0);
    CHECK(fc_key_bounds_i64(-5, starts, 6) == 1);
    CHECK(fc_key_bounds_i64(0, starts, 6) == 2);
    CHECK(fc_key_bounds_i64(9, starts, 6) == 3);
    CHECK(fc_key_bounds_i64(10, starts, 6) == 4);
    CHECK(fc_key_bounds_i64(INT64_MAX - 1, starts, 6) == 4);
    CHECK(fc_key_bounds_i64(INT64_MAX, starts, 6) == 5);
    static const u64 ustarts[] = { 0, 7, (u64)1 << 63 };
    CHECK(fc_key_bounds_u64(6, ustarts, 3) == 0);
    CHECK(fc_key_bounds_u64(7, ustarts, 3) == 1);
    CHECK(fc_key_bounds_u64(((u64)1 << 63) - 1, ustarts, 3) == 1);
    CHECK(fc_key_bounds_u64(UINT64_MAX, ustarts, 3) == 2);
    CHECK(fc_key_bounds_i64(42, starts, 1) == 0);
}

/* find_last against a naive search, on random text over "ab" where
 * repeats (the hard case for KMP's table) are common. */
static void test_find_last(void) {
    u64 seed = 88172645463325252u;
    char t[24], p[6];
    int bad = 0;
    for (int round = 0; round < 20000; round++) {
        usize n = (usize)(seed % 24), m = 1 + (usize)((seed >> 8) % 5);
        for (usize i = 0; i < n + m; i++) {
            seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
            (i < n ? t : p)[i < n ? i : i - n] = (char)('a' + (seed & 1));
        }
        i64 want = -1, got = -1;
        for (usize i = 0; m <= n && i <= n - m; i++)
            if (memcmp(t + i, p, m) == 0) want = (i64)i;
        bool found = fc_str_find_last(&FC_STR_FIXED(n, t, NULL).s, &FC_STR_FIXED(m, p, NULL).s, &got);
        bad += found != (want >= 0) || (found && got != want);
    }
    CHECK(bad == 0);
}

/* Fuzz: split then join gives back the string, and no piece holds the
 * separator, on random UTF-8 built from pieces that overlap separators. */
static void test_split_join(void) {
    static const char *const alpha[] = { "a", "b", ",", "\xc3\xa9", "\xf0\x9f\x98\x80", ", ", "ab" };
    static const char *const seps[] = { ",", ", ", "\xc3\xa9", "ab", "aa" };
    u64 seed = 2463534242u;
    int bad = 0;
    for (int round = 0; round < 20000; round++) {
        char buf[64];
        usize n = 0;
        seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
        for (int k = (int)(seed % 12); k > 0; k--) {
            seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
            const char *piece = alpha[seed % 7];
            memcpy(buf + n, piece, strlen(piece));
            n += strlen(piece);
        }
        const char *sp = seps[(seed >> 20) % 5];
        FcStr *str = fc_str_new(buf, n), *sep = fc_str_new(sp, strlen(sp));
        FcArr *parts = fc_str_split(str, sep, FC_LOC);
        FcStr *back = fc_str_join(parts, sep);
        bad += !fc_str_eq(back, str);
        for (usize i = 0; i < parts->len; i++) bad += fc_str_contains(((FcStr **)parts->data)[i], sep);
        fc_str_release(back);
        fc_arr_release(parts);
        fc_str_release(sep);
        fc_str_release(str);
    }
    CHECK(bad == 0);
    FcStrX word_x = FC_STR_FIXED(3, "a,b", NULL), empty_x = FC_STR_FIXED(0, "", NULL);
    FcStr *a = NULL, *b = NULL;
    EXPECT_PANIC((void)fc_str_split_once(&word_x.s, &empty_x.s, &a, &b, FC_LOC));
}

/* Random inserts, replaces and removes against a plain reference: the
 * same entries, in the same insertion order, through compactions. */
static void test_map_model(void) {
    enum { K = 300 };
    i64 val[K];
    bool has[K] = { 0 };
    i64 order[20000];
    usize norder = 0;
    FcMap *m = fc_map_new(&fc_t_int, &fc_t_int);
    u64 seed = 88172645463325252u;
    int bad = 0;
    for (int step = 0; step < 20000; step++) {
        seed ^= seed << 13, seed ^= seed >> 7, seed ^= seed << 17;
        i64 k = (i64)(seed % K), v = (i64)(seed >> 40);
        if ((seed >> 20) % 3 == 0) {
            i64 out = -1;
            bool got = fc_map_remove(&m, &k, &out);
            bad += got != has[k] || (got && out != val[k]);
            if (has[k]) {
                usize j = 0;
                while (order[j] != k) j++;
                memmove(order + j, order + j + 1, (norder - j - 1) * sizeof(i64));
                norder--;
            }
            has[k] = false;
        } else {
            fc_map_set(&m, &k, &v, FC_LOC);
            if (!has[k]) order[norder++] = k;
            has[k] = true;
            val[k] = v;
        }
        if (step % 97 == 0) {
            bad += m->len != norder;
            usize i = 0, j = 0;
            for (const char *e; (e = fc_map_next(m, &i)); j++)
                bad += j >= norder || *(const i64 *)(e + 8) != order[j] || *(const i64 *)(e + m->voff) != val[order[j]];
            for (i64 q = 0; q < K; q++) {
                const i64 *f = fc_map_find(m, &q);
                bad += (f != NULL) != has[q] || (f && *f != val[q]);
            }
        }
    }
    CHECK(bad == 0);
    CHECK(m->used < 2 * m->len + 16); /* removals compacted the entries */
    fc_map_release(m);
}

static void test_maps(void) {
    FcStrX a = FC_STR_FIXED(1, "a", NULL), b = FC_STR_FIXED(1, "b", NULL);
    FcStr *ka = &a.s, *kb = &b.s;
    FcMap *m = fc_map_new(&fc_t_str, &fc_t_int);
    i64 one = 1, two = 2, three = 3;
    fc_map_set(&m, &ka, &one, FC_LOC);
    fc_map_set(&m, &kb, &two, FC_LOC);
    fc_map_set(&m, &ka, &three, FC_LOC); /* replaces, keeping a first */
    FcBuf buf = { 0 };
    const FcType mt = { .kind = FC_T_MAP, .key = &fc_t_str, .elem = &fc_t_int, .drop = true };
    fc_fmt(&buf, &mt, &m, NULL);
    CHECK(buf.len == 16 && memcmp(buf.ptr, "{\"a\": 3, \"b\": 2}", 16) == 0);
    fc_buf_drop(&buf);

    /* A heap key is retained by the map, so the caller may drop its own. */
    FcStr *heap = fc_str_new("long key", 8);
    fc_map_set(&m, &heap, &one, FC_LOC);
    fc_str_release(heap);
    FcStrX probe = FC_STR_FIXED(8, "long key", NULL);
    FcStr *pk = &probe.s;
    CHECK(fc_map_contains(m, &pk));

    /* Copy-on-write: a shared map is copied before it changes. */
    FcMap *shared = fc_map_retain(m);
    fc_map_set(&m, &kb, &one, FC_LOC);
    CHECK(m != shared && *(const i64 *)fc_map_find(shared, &kb) == 2 && *(const i64 *)fc_map_find(m, &kb) == 1);
    CHECK(!fc_map_eq(m, shared));
    fc_map_set(&m, &kb, &two, FC_LOC);
    CHECK(fc_map_eq(m, shared));

    /* == ignores order. */
    FcMap *r = fc_map_new(&fc_t_str, &fc_t_int);
    fc_map_set(&r, &kb, &two, FC_LOC);
    fc_map_set(&r, &pk, &one, FC_LOC);
    fc_map_set(&r, &ka, &three, FC_LOC);
    CHECK(fc_map_eq(m, r));

    FcArr *keys = fc_map_keys(m);
    CHECK(keys->len == 3 && fc_str_eq(((FcStr **)keys->data)[2], &probe.s));
    fc_arr_release(keys);

    FcStrX c = FC_STR_FIXED(1, "c", NULL);
    FcStr *kc = &c.s;
    EXPECT_PANIC((void)fc_map_get_or_panic(m, &kc, FC_LOC));
    i64 out;
    CHECK(!fc_map_remove(&m, &kc, &out));
    CHECK(fc_map_remove(&m, &pk, &out) && out == 1 && m->len == 2);
    fc_map_release(r);
    fc_map_release(shared);
    fc_map_release(m);

    /* Tuple keys hash field by field: ("ab", "c") and ("a", "bc") differ. */
    typedef struct { FcStr *f0, *f1; } Pair;
    const FcField pf[] = { { "0", offsetof(Pair, f0), &fc_t_str }, { "1", offsetof(Pair, f1), &fc_t_str } };
    const FcType pt = { .kind = FC_T_REC, .size = sizeof(Pair), .nfields = 2, .fields = pf, .drop = true };
    FcStrX ab = FC_STR_FIXED(2, "ab", NULL), bc = FC_STR_FIXED(2, "bc", NULL);
    Pair p1 = { &ab.s, &c.s }, p2 = { &a.s, &bc.s };
    FcMap *t = fc_map_new(&pt, &fc_t_int);
    fc_map_set(&t, &p1, &one, FC_LOC);
    fc_map_set(&t, &p2, &two, FC_LOC);
    CHECK(t->len == 2 && *(const i64 *)fc_map_find(t, &p2) == 2);
    fc_map_release(t);
}

/* Exercise successful execution and every conservative fallback without
 * depending on the HIR matcher or the generated C. */
static void test_pair_distance(void) {
    FcArr *a = fc_arr_new(&fc_t_int, 100);
    i64 expected = -123;
    for (i64 i = 0; i < 100; i++) {
        i64 x = i % 17 - 8;
        FC_ARR_PUSH(&a, i64, x);
        for (i64 j = 0; j < i; j++) {
            i64 d = x - (j % 17 - 8);
            expected += d < 0 ? -d : d;
        }
    }
    i64 total = -123;
    CHECK(fc_pair_distance(a, 100, -8, 8, &total) && total == expected);
    total = -123;
    CHECK(!fc_pair_distance(a, 101, -8, 8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, -7, 8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, 8, -8, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 100, INT64_MIN, INT64_MAX, &total) && total == -123);
    CHECK(!fc_pair_distance(a, 2, -8, 8, &total) && total == -123);
    CHECK(fc_pair_distance(a, 0, -8, 8, &total) && total == -123);
    CHECK(fc_pair_distance(a, 1, -8, 8, &total) && total == -123);
    total = INT64_MAX;
    CHECK(!fc_pair_distance(a, 100, -8, 8, &total) && total == INT64_MAX);
    fc_arr_release(a);

    FcArr *b = fc_arr_new(&fc_t_u16, 100);
    expected = 0;
    for (i64 i = 0; i < 100; i++) {
        uint16_t x = (uint16_t)(1000 + i % 17);
        FC_ARR_PUSH(&b, uint16_t, x);
        for (i64 j = 0; j < i; j++) {
            i64 d = (i64)x - (1000 + j % 17);
            expected += d < 0 ? -d : d;
        }
    }
    total = 0;
    CHECK(fc_pair_distance(b, 100, 1000, 1016, &total) && total == expected);
    fc_arr_release(b);

    FcArr *unsupported = fc_arr_new(&fc_t_bool, 100);
    for (int i = 0; i < 100; i++) FC_ARR_PUSH(&unsupported, bool, false);
    total = 0;
    CHECK(!fc_pair_distance(unsupported, 100, 0, 1, &total) && total == 0);
    fc_arr_release(unsupported);
}

/* Check periodic arithmetic independently of generated code, including
 * guards that must leave the original accumulator untouched. */
static void test_periodic_dot(void) {
    const i64 ns[] = {-3, 0, 1, 14, 15, 16, 99, 100, 101, 1000};
    const i64 ps[] = {1, 2, 3, 6, 9, 17};
    for (usize a = 0; a < sizeof(ns)/sizeof(ns[0]); a++) {
        for (usize b = 0; b < sizeof(ps)/sizeof(ps[0]); b++) {
            for (usize c = 0; c < sizeof(ps)/sizeof(ps[0]); c++) {
                i64 n = ns[a], p = ps[b], q = ps[c], want = -123;
                for (i64 i = 0; i < n; i++) want += (i % p) * (i % q);
                i64 total = -123;
                CHECK(fc_periodic_dot(n, p, q, &total) && total == want);
            }
        }
    }
    i64 total = INT64_MAX;
    CHECK(!fc_periodic_dot(100, 3, 5, &total) && total == INT64_MAX);
    CHECK(fc_periodic_dot(INT64_MAX, 1, 2, &total) && total == INT64_MAX);
    total = -123;
    CHECK(!fc_periodic_dot(INT64_MAX, 3, 5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 257, 263, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 0, 5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 3, -5, &total) && total == -123);
    CHECK(!fc_periodic_dot(100, 65537, 1, &total) && total == -123);
    total = INT64_MIN;
    CHECK(fc_periodic_dot(2, 2, 2, &total) && total == INT64_MIN + 1);
    total = INT64_MAX - 1;
    CHECK(fc_periodic_dot(1, 2, 2, &total) && total == INT64_MAX - 1);
    CHECK(fc_periodic_dot(2, 2, 2, &total) && total == INT64_MAX);
    CHECK(!fc_periodic_dot(2, 2, 2, &total) && total == INT64_MAX);
    /* A loose per-term bound would reject this large, safe reduction. */
    total = 0;
    CHECK(fc_periodic_dot(INT64_MAX, 2, 2, &total) && total == INT64_MAX / 2);
    total = -123;
    CHECK(!fc_periodic_dot(INT64_MAX, 65536, 65536, &total) && total == -123);
}

#ifdef FC_OWNERSHIP_METRICS
static void test_ownership_metrics(void) {
    FcArr *a = fc_arr_new(&fc_t_int, 1);
    FC_ARR_PUSH(&a, i64, 42);
    fc_ownership_metrics = (FcOwnershipMetrics){0};
    FcArr *b = fc_arr_retain(a);
    fc_arr_unique(&b);
    CHECK(a != b && ((i64 *)b->data)[0] == 42);
    CHECK(fc_ownership_metrics.retain_calls == 1);
    CHECK(fc_ownership_metrics.array_clones == 1);
    fc_arr_release(a);
    fc_arr_release(b);
    /* The clone gave up b's share of a with fc_arr_release, then two more. */
    CHECK(fc_ownership_metrics.release_calls == 3);
    /* A release of NULL releases no reference: it counts apart. */
    fc_arr_release(NULL);
    fc_str_release(NULL);
    CHECK(fc_ownership_metrics.release_calls == 3 && fc_ownership_metrics.null_release_calls == 2);
    FcMap *m = fc_map_new(&fc_t_int, &fc_t_int);
    FcMap *n = fc_map_retain(m);
    fc_map_unique(&n);
    CHECK(m != n && fc_ownership_metrics.map_clones == 1);
    fc_map_release(m);
    fc_map_release(n);
    fc_ownership_metrics.retain_calls = UINT64_MAX;
    FcStrX literal = FC_STR_FIXED(1, "x", NULL);
    fc_str_retain(&literal.s);
    CHECK(fc_ownership_metrics.retain_calls == UINT64_MAX && literal.s.h.rc == -1);
}
#endif

#ifdef FC_RESOURCE_METRICS
/* fc_heap's counters: sizes as requested, live bytes falling on a shrink
 * and a free, the peak kept. */
static void test_resource_metrics(void) {
    fc_alloc_metrics = (FcAllocMetrics){0};
    void *p = fc_alloc(fc_heap, 100);
    p = fc_realloc(fc_heap, p, 100, 300);
    p = fc_realloc(fc_heap, p, 300, 50);
    void *q = fc_alloc(fc_heap, 200);
    CHECK(fc_alloc_metrics.live_bytes == 250 && fc_alloc_metrics.peak_live_bytes == 300);
    fc_free(fc_heap, p, 50);
    fc_free(fc_heap, q, 200);
    CHECK(fc_alloc_metrics.allocations == 2 && fc_alloc_metrics.resizes == 2);
    CHECK(fc_alloc_metrics.frees == 2 && fc_alloc_metrics.bytes_allocated == 500);
    CHECK(fc_alloc_metrics.live_bytes == 0 && fc_alloc_metrics.peak_live_bytes == 300);
    fc_alloc_metrics.allocations = UINT64_MAX;
    fc_free(fc_heap, fc_alloc(fc_heap, 8), 8);
    CHECK(fc_alloc_metrics.allocations == UINT64_MAX && fc_alloc_metrics.frees == 3);
}
#endif

#include "string_views.h"
#include "regions.h"
#include "array_kinds.h"
#include "map_layout.h"
#include "ownership_guards.h"
#include "stack_guard.h"

/* Integers formatted for output, against snprintf at every digit count's
 * edges and at the ends of the range. */
static void test_int_digits(void) {
    char want[32], got[32];
    u64 v = 1;
    for (int k = 0; k < 20; k++) {
        u64 edges[] = { v - 1, v, v + 1, v * 2 - 1 };
        for (unsigned j = 0; j < 4; j++) {
            usize n = fc_fmt_u64(got, edges[j]);
            int m = snprintf(want, sizeof want, "%llu", (unsigned long long)edges[j]);
            CHECK(n == (usize)m && memcmp(got, want, n) == 0);
        }
        if (k < 19) v *= 10;
    }
    i64 signed_cases[] = { 0, -1, 9, -10, 99, -100, INT64_MAX, INT64_MIN, INT64_MIN + 1 };
    for (unsigned j = 0; j < sizeof signed_cases / sizeof signed_cases[0]; j++) {
        usize n = fc_fmt_i64(got, signed_cases[j]);
        int m = snprintf(want, sizeof want, "%lld", (long long)signed_cases[j]);
        CHECK(n == (usize)m && memcmp(got, want, n) == 0);
    }
    usize n = fc_fmt_u64(got, UINT64_MAX);
    CHECK(n == 20 && memcmp(got, "18446744073709551615", 20) == 0);
}

/* Spy allocator: verifies every freed block of interest was completely wiped
 * to zero BEFORE release (while still live, so ASan-clean). */
typedef struct {
    FcAlloc parent;
    usize frees_checked;
    usize dirty_frees;
    const void *watch_ptr;
    usize watch_len;
    bool watch_wiped;
} SecretSpy;

static bool is_all_zero(const void *p, usize n) {
    const unsigned char *b = p;
    for (usize i = 0; i < n; i++)
        if (b[i] != 0) return false;
    return true;
}

static void *secret_spy_fn(void *ctx, void *old, usize old_size, usize new_size) {
    SecretSpy *s = ctx;
    if (old && new_size == 0) {
        if (s->watch_ptr) {
            uintptr_t lo = (uintptr_t)old, wp = (uintptr_t)s->watch_ptr;
            if (wp >= lo && wp - lo + s->watch_len <= old_size) {
                s->watch_wiped = is_all_zero(s->watch_ptr, s->watch_len);
            } else if (old_size >= 300 * 1024) {
                s->frees_checked++;
                if (!is_all_zero(old, old_size)) s->dirty_frees++;
            }
        } else {
            s->frees_checked++;
            if (!is_all_zero(old, old_size)) s->dirty_frees++;
        }
    }
    return s->parent.fn(s->parent.ctx, old, old_size, new_size);
}

static void test_secret_zeroization(void) {
    CHECK(fc_secret_live() == 0);
    /* Direct fc_wipe on a stack buffer. */
    unsigned char stack_buf[64];
    memset(stack_buf, 0xA5, sizeof stack_buf);
    fc_wipe(stack_buf, sizeof stack_buf);
    CHECK(is_all_zero(stack_buf, sizeof stack_buf));

    /* Spy allocator: track -> grow -> shrink -> free must wipe every old block. */
    SecretSpy spy = { .parent = fc_heap };
    FcAlloc al = { secret_spy_fn, &spy };
    unsigned char *p = fc_alloc(al, 32);
    memset(p, 0x5A, 32);
    fc_secret_track(p);
    CHECK(fc_secret_live() == 1);
    p = fc_grow(al, p, 32, 128);
    CHECK(spy.frees_checked == 1 && spy.dirty_frees == 0);
    CHECK(p[0] == 0x5A && p[31] == 0x5A);
    memset(p + 32, 0x7E, 96);
    p = fc_realloc(al, p, 128, 16);
    CHECK(spy.frees_checked == 2 && spy.dirty_frees == 0);
    CHECK(p[0] == 0x5A && p[15] == 0x5A);
    fc_free(al, p, 16);
    CHECK(spy.frees_checked == 3 && spy.dirty_frees == 0);
    CHECK(fc_secret_live() == 0);

    /* Strings: push, COW clone, <64 slice, and bytes conversion wipe cleanly. */
    FcAlloc saved = fc_rt_al;
    FcStr *suffix = fc_str_new("-ext", 4);
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcStr *s1 = fc_str_new("top-secret-token-1234", 21);
    fc_secret_mark(&s1, &fc_t_str);
    FcStr *s2 = fc_str_retain(s1);
    fc_str_push(&s2, suffix); /* COW clone + push */
    FcStr *sub = fc_str_slice(s1, 0, 10, FC_LOC); /* <64 byte copy */
    FcArr *bs = fc_str_bytes(s1);
    fc_str_release(s1);
    fc_str_release(s2);
    fc_str_release(sub);
    fc_arr_release(bs);
    CHECK(spy.dirty_frees == 0);
    fc_rt_al = saved;
    fc_str_release(suffix);
    CHECK(fc_secret_live() == 0);

    /* Arrays: inline -> external transition, resize, COW clone, pop, truncate. */
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcArr *a = fc_arr_new(&fc_t_byte, 16);
    memset(a->data, 0x3C, 16);
    a->len = 16;
    fc_secret_track_arr(a);
    FcArr *a2 = fc_arr_retain(a);
    /* Push past inline max (1024) triggers COW + inline->ext resize + ext grow. */
    uint8_t *dst = fc_arr_push_bytes(&a2, 2000);
    memset(dst, 0xC3, 2000);
    uint8_t popped = 0;
    fc_arr_pop(&a2, &popped, FC_LOC);
    CHECK(popped == 0xC3);
    CHECK(((unsigned char *)a2->data)[a2->len] == 0);
    fc_arr_truncate(&a2, 8, FC_LOC);
    CHECK(is_all_zero((unsigned char *)a2->data + 8, 100));
    fc_arr_release(a);
    fc_arr_release(a2);
    CHECK(spy.frees_checked >= 3 && spy.dirty_frees == 0);
    fc_rt_al = saved;
    CHECK(fc_secret_live() == 0);

    /* Map holding secret values: remove, compact, resize, free. */
    typedef struct { i64 v_; } TestSecretInt;
    static const FcField ts_fields[] = { { "value", 0, &fc_t_int } };
    static const FcType ts_ty = {
        .kind = FC_T_REC, .nfields = 1, .fields = ts_fields,
        .name = "TestSecret", .size = sizeof(TestSecretInt), .drop = true, .secret = true,
    };
    spy = (SecretSpy){ .parent = fc_heap };
    fc_rt_al = (FcAlloc){ secret_spy_fn, &spy };
    FcMap *m = fc_map_new(&fc_t_int, &ts_ty);
    for (i64 i = 0; i < 32; i++) {
        TestSecretInt sv = { .v_ = 0x1111111111111111ll + i };
        fc_map_set(&m, &i, &sv, FC_LOC);
    }
    for (i64 i = 0; i < 20; i++) {
        TestSecretInt out = { 0 };
        CHECK(fc_map_remove(&m, &i, &out));
        CHECK(out.v_ == 0x1111111111111111ll + i);
        fc_wipe(&out, sizeof out);
    }
    fc_map_release(m);
    CHECK(spy.frees_checked >= 3 && spy.dirty_frees == 0);
    fc_rt_al = saved;
    CHECK(fc_secret_live() == 0);

    /* Region exit: both chunk-allocated and taken-block secrets are wiped. */
    spy = (SecretSpy){ .parent = fc_heap };
    FcRegion reg;
    FcAlloc ral = fc_region_alloc(&reg, (FcAlloc){ secret_spy_fn, &spy });
    unsigned char *small = fc_alloc(ral, 64);
    memset(small, 0xEE, 64);
    fc_secret_track(small);
    spy.watch_ptr = small;
    spy.watch_len = 64;
    unsigned char *large = fc_alloc(ral, 300 * 1024);
    memset(large, 0xDD, 300 * 1024);
    fc_secret_track(large);
    CHECK(fc_secret_live() == 2);
    fc_region_free(&reg);
    CHECK(fc_secret_live() == 0);
    CHECK(spy.watch_wiped && spy.frees_checked == 1 && spy.dirty_frees == 0);

    /* Overflow past the 256-slot inline secret table and shrink back cleanly. */
    enum { MANY = 300 };
    void *ptrs[MANY];
    spy = (SecretSpy){ .parent = fc_heap };
    al = (FcAlloc){ secret_spy_fn, &spy };
    for (int i = 0; i < MANY; i++) {
        ptrs[i] = fc_alloc(al, 24);
        memset(ptrs[i], (unsigned char)(i + 1), 24);
        fc_secret_track(ptrs[i]);
    }
    CHECK(fc_secret_live() == MANY);
    for (int i = 0; i < MANY; i++) fc_free(al, ptrs[i], 24);
    CHECK(fc_secret_live() == 0);
    CHECK(spy.frees_checked == MANY && spy.dirty_frees == 0);
}

int main(void) {
    fc_rt_init(true);
    RUN(test_periodic_dot);
    RUN(test_pair_distance);
    RUN(test_map_model);
    RUN(test_maps);
    RUN(test_map_layout);
    RUN(test_split_join);
    RUN(test_match_keys);
    RUN(test_find_last);
    RUN(test_strings);
    RUN(test_string_kinds);
    RUN(test_string_slice_views);
    RUN(test_panic);
    RUN(test_stack_guard);
    RUN(test_room);
    RUN(test_tracker);
    RUN(test_alloc_failure);
    RUN(test_tracked_alloc_failure);
    RUN(test_resource_accounting);
    RUN(test_array_growth_accounting);
#ifdef FC_OWNERSHIP_METRICS
    RUN(test_ownership_metrics);
#endif
#ifdef FC_RESOURCE_METRICS
    RUN(test_resource_metrics);
#endif
    RUN(test_heap_big);
    RUN(test_fixed);
    RUN(test_format);
    RUN(test_int_digits);
    RUN(test_float_shortest);
    RUN(test_json_plain_end);
    RUN(test_arrays);
    RUN(test_array_kinds);
    RUN(test_scratch_stack);
    RUN(test_scratch_contract);
    RUN(test_scratch_cancel);
    RUN(test_array_slices);
    RUN(test_string_views);
    RUN(test_records);
    RUN(test_sums);
    RUN(test_optionals);
    RUN(test_reference_counts);
    RUN(test_variant_tags);
    RUN(test_blocks);
    RUN(test_regions);
    RUN(test_secret_zeroization);
    printf("%d checks, %d failures\n", checks, failures);
    if (checks == 0) printf("no checks ran\n");
    return fc_rt_finish(failures || checks == 0 ? 1 : 0);
}
