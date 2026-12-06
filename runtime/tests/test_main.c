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
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ 0, 5, -1 }, "   42"));
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ '<', 5, -1 }, "42   "));
    CHECK(fmt_is(&fc_t_int, &n, &(FcSpec){ '^', 6, -1 }, "  42  "));

    FcStr *s = fc_str_new("héllo", strlen("héllo"));
    CHECK(fc_str_count(s) == 5);
    CHECK(fmt_is(&fc_t_str, &s, &(FcSpec){ '>', 7, -1 }, "  héllo")); /* width in characters */
    fc_str_release(s);
}

static void test_arrays(void) {
    FcType str_arr = { FC_T_ARR, &fc_t_str };
    FcArr *a = fc_arr_new(&fc_t_str, 0);
    for (int i = 0; i < 3; i++) {
        FcStr *s = fc_str_new("ab\"c", 4);
        fc_arr_push(&a, &s);
    }
    CHECK(fmt_is(&str_arr, &a, NULL, "[\"ab\\\"c\", \"ab\\\"c\", \"ab\\\"c\"]"));

    /* Copy-on-write: a shared array is copied before it changes. */
    FcArr *b = fc_arr_retain(a);
    FcStr *z = fc_str_new("z", 1);
    fc_arr_set(&b, -1, true, &z, FC_LOC);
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

int main(void) {
    fc_rt_init(true);
    RUN(test_panic);
    RUN(test_tracker);
    RUN(test_format);
    RUN(test_arrays);
    printf("%d checks, %d failures\n", checks, failures);
    return fc_rt_finish(failures ? 1 : 0);
}
