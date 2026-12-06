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
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 3, "-42" }, &v) && v == -42);
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 19, "9223372036854775807" }, &v) && v == INT64_MAX);
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 20, "-9223372036854775808" }, &v) && v == INT64_MIN);
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 19, "9223372036854775808" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 0, "" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 1, "-" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 3, "1x2" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 3, " 12" }, &v));
    /* 18 digits take the unchecked path; 19 the checked one. */
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 18, "999999999999999999" }, &v) && v == INT64_C(999999999999999999));
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 19, "-999999999999999999" }, &v) && v == -INT64_C(999999999999999999));
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 19, "1000000000000000000" }, &v) && v == INT64_C(1000000000000000000));
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 19, "0000000000000000007" }, &v) && v == 7);
    CHECK(fc_str_to_int(&(FcStr){ { -1 }, 2, "+0" }, &v) && v == 0);
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 2, "1/" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 2, "1:" }, &v));
    CHECK(!fc_str_to_int(&(FcStr){ { -1 }, 21, "99999999999999999999x" }, &v));
}

int main(void) {
    fc_rt_init(true);
    RUN(test_panic);
    RUN(test_room);
    RUN(test_tracker);
    RUN(test_heap_big);
    RUN(test_fixed);
    RUN(test_format);
    RUN(test_arrays);
    RUN(test_records);
    RUN(test_sums);
    RUN(test_optionals);
    printf("%d checks, %d failures\n", checks, failures);
    if (checks == 0) printf("no checks ran\n");
    return fc_rt_finish(failures || checks == 0 ? 1 : 0);
}
