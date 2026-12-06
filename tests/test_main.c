#include "fastc.h"

#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

/* ---------------------------------------------------------------- harness */

static int checks, failures;

#define CHECK(cond) do {                                                       \
    checks++;                                                                  \
    if (!(cond)) { failures++; fprintf(stderr, "  FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond); } \
} while (0)

/* Run the code in a child process and require that it panics (aborts). */
#define EXPECT_PANIC(...) do {                                                 \
    fflush(stdout); fflush(stderr);                                            \
    pid_t fc__pid = fork();                                                    \
    if (fc__pid == 0) {                                                        \
        if (!freopen("/dev/null", "w", stderr)) _exit(2);                      \
        { __VA_ARGS__; }                                                       \
        _exit(0);                                                              \
    }                                                                          \
    int fc__st = 0;                                                            \
    waitpid(fc__pid, &fc__st, 0);                                              \
    CHECK(WIFSIGNALED(fc__st) && WTERMSIG(fc__st) == SIGABRT);                 \
} while (0)

#define RUN(fn) do { printf("  %s\n", #fn); fn(); } while (0)

typedef Vec(int) IntVec;
typedef Vec(Str) StrVec;
typedef Slice(int) IntSlice;
typedef Map(int) IntMap;
typedef Result(int) IntResult;
typedef Option(int) IntOption;

/* ---------------------------------------------------------------- core */

static void test_core(void) {
    let a = 3;
    var b = 4;
    b += a;
    CHECK(b == 7);
    CHECK(min(3, 9) == 3 && max(3, 9) == 9);
    CHECK(min(min(5, 2), 4) == 2);

    int raw[] = { 1, 2, 3, 4, 5 };
    IntSlice s = slice_of(IntSlice, raw);
    CHECK(s.len == 5 && countof(raw) == 5);
    CHECK(at(s, 4) == 5);
    at(s, 0) = 10;
    CHECK(raw[0] == 10);

    IntSlice mid = slice(s, 1, 4);
    CHECK(mid.len == 3 && at(mid, 0) == 2 && at(mid, 2) == 4);
    CHECK(slice_from(s, 5).len == 0);

    int sum = 0;
    for_each(x, mid) sum += *x;
    CHECK(sum == 9);

    usize n = 0;
    for_range(i, 0, 10) n += i;
    CHECK(n == 45);

    EXPECT_PANIC((void)at(s, 5));
    EXPECT_PANIC((void)at(s, -1));
    EXPECT_PANIC((void)slice(s, 3, 2));
    EXPECT_PANIC((void)slice(s, 0, 6));
    EXPECT_PANIC(ensure(1 + 1 == 3, "math is broken: %d", 2));
    EXPECT_PANIC((void)fc_mul_size(SIZE_MAX, 2));
}

/* ---------------------------------------------------------------- alloc */

static void test_tracker(void) {
    Tracker t = tracker_new(heap);
    Allocator al = tracker_allocator(&t);

    int *x = alloc_one(al, int);
    CHECK(*x == 0); /* zeroed */
    double *xs = alloc_many(al, double, 100);
    CHECK(t.live_count == 2);
    xs = mem_realloc(al, xs, 100 * sizeof *xs, 200 * sizeof *xs, _Alignof(double));
    CHECK(xs[199] == 0.0);
    free_many(al, xs, 200);
    free_one(al, x);
    CHECK(t.live_count == 0 && t.live_bytes == 0);

    /* over-aligned allocation */
    void *big = mem_alloc(al, 100, 256);
    CHECK(((uintptr_t)big & 255) == 0);
    mem_free(al, big, 100);
    CHECK(tracker_report(&t));

    /* misuse is caught */
    EXPECT_PANIC({ int *p = alloc_one(al, int); free_one(al, p); free_one(al, p); });  /* double free */
    EXPECT_PANIC({ char *p = mem_alloc(al, 8, 1); p[8] = 'x'; mem_free(al, p, 8); });  /* overflow */
    EXPECT_PANIC({ char *p = mem_alloc(al, 8, 1); mem_free(al, p, 16); });             /* wrong size */
    EXPECT_PANIC({ int local; mem_free(al, &local, sizeof local); });                  /* foreign ptr */

    int *leak = alloc_one(al, int);
    fprintf(stderr, "  (expected leak report follows)\n");
    CHECK(!tracker_report(&t));
    free_one(al, leak);
}

/* ---------------------------------------------------------------- arena */

typedef struct Node { struct Node *next; int value; } Node;

static void test_arena(void) {
    Tracker t = tracker_new(heap);
    {
        owned(arena) Arena a = arena_new(tracker_allocator(&t));
        a.chunk_size = 1024;

        Node *list = NULL;
        for (int i = 0; i < 1000; i++) {
            Node *n = new(&a, Node);
            CHECK(n->next == NULL && n->value == 0);
            n->value = i;
            n->next = list;
            list = n;
        }
        int count = 0;
        for (Node *n = list; n; n = n->next) count++;
        CHECK(count == 1000);
        CHECK(t.live_count > 1); /* spilled into several chunks */

        u64 *aligned = arena_alloc(&a, 64, 64);
        CHECK(((uintptr_t)aligned & 63) == 0);

        char *huge = new_array(&a, char, 10000); /* bigger than a chunk */
        huge[9999] = 1;

        ArenaMark m = arena_mark(&a);
        usize before = arena_used(&a);
        for (int i = 0; i < 100; i++) new_array(&a, int, 50);
        CHECK(arena_used(&a) > before);
        arena_rewind(&a, m);
        CHECK(arena_used(&a) == before);

        /* arena as an allocator for containers */
        IntVec v = vec_new(arena_allocator(&a));
        for (int i = 0; i < 500; i++) vec_push(&v, i);
        CHECK(v.len == 500 && at(v, 499) == 499);

        arena_reset(&a);
        CHECK(arena_used(&a) == 0);
        CHECK(t.live_count == 1);
    }
    CHECK(tracker_report(&t));
}

/* ---------------------------------------------------------------- result */

static IntResult parse_small(Str s) {
    i64 n = try(IntResult, str_parse_i64(s));
    if (n < 0 || n > 100) return Err(IntResult, ERR_INVALID, "must be between 0 and 100");
    return Ok(IntResult, (int)n);
}

static Status validate(Str s) {
    check(Status, parse_small(s));
    return SUCCESS;
}

static IntOption first_even(IntSlice xs) {
    for_each(x, xs) if (*x % 2 == 0) return Some(IntOption, *x);
    return None(IntOption);
}

static void test_result(void) {
    IntResult r = parse_small(S("42"));
    CHECK(is_ok(r) && r.value == 42);
    CHECK(unwrap(r) == 42);

    r = parse_small(S("abc"));
    CHECK(is_err(r) && r.err.code == ERR_PARSE);

    r = parse_small(S("500"));
    CHECK(r.err.code == ERR_INVALID && strcmp(r.err.msg, "must be between 0 and 100") == 0);
    CHECK(unwrap_or(parse_small(S("500")), -1) == -1);

    CHECK(is_ok(validate(S("7"))));
    CHECK(validate(S("x")).err.code == ERR_PARSE);

    int odds[] = { 1, 3, 5 }, mixed[] = { 1, 4, 6 };
    CHECK(is_none(first_even(slice_of(IntSlice, odds))));
    CHECK(unwrap_some(first_even(slice_of(IntSlice, mixed))) == 4);
    CHECK(some_or(first_even(slice_of(IntSlice, odds)), 0) == 0);

    EXPECT_PANIC((void)unwrap(parse_small(S("nope"))));
    EXPECT_PANIC((void)unwrap_some(first_even(slice_of(IntSlice, odds))));
}

/* ---------------------------------------------------------------- str */

static void test_str(void) {
    Str s = S("  hello, world  ");
    Str t = str_trim(s);
    CHECK(str_eq(t, S("hello, world")));
    CHECK(str_starts_with(t, S("hello")) && str_ends_with(t, S("world")));
    CHECK(!str_starts_with(S("he"), S("hello")));
    CHECK(str_find(t, S("world")).value == 7);
    CHECK(is_none(str_find(t, S("xyz"))));
    CHECK(str_find(S("aaab"), S("ab")).value == 2);
    CHECK(str_cmp(S("abc"), S("abd")) < 0 && str_cmp(S("ab"), S("abc")) < 0 && str_cmp(S("x"), S("x")) == 0);
    CHECK(at(t, 0) == 'h');
    CHECK(str_eq(slice(t, 7, 12), S("world")));
    CHECK(str_eq(str_from_cstr("abc"), S("abc")));

    /* split keeps empty pieces */
    Str rest = S("a,,b,"), piece;
    const char *want[] = { "a", "", "b", "" };
    usize n = 0;
    while (str_split_next(&rest, S(","), &piece)) {
        CHECK(n < countof(want) && str_eq(piece, str_from_cstr(want[n])));
        n++;
    }
    CHECK(n == 4);

    rest = S("  the quick\tbrown\n fox ");
    Str word;
    n = 0;
    while (str_next_word(&rest, &word)) n++;
    CHECK(n == 4);

    CHECK(unwrap(str_parse_i64(S("-9223372036854775808"))) == INT64_MIN);
    CHECK(unwrap(str_parse_i64(S("9223372036854775807"))) == INT64_MAX);
    CHECK(unwrap(str_parse_i64(S("+12"))) == 12);
    CHECK(str_parse_i64(S("9223372036854775808")).err.code == ERR_OVERFLOW);
    CHECK(str_parse_i64(S("12a")).err.code == ERR_PARSE);
    CHECK(str_parse_i64(S("-")).err.code == ERR_PARSE);
    CHECK(str_parse_i64(S("")).err.code == ERR_PARSE);

    Tracker tr = tracker_new(heap);
    Allocator al = tracker_allocator(&tr);
    {
        owned(strbuf) StrBuf b = strbuf_new(al);
        CHECK(strcmp(strbuf_cstr(&b), "") == 0);
        strbuf_append(&b, S("hello"));
        strbuf_append_char(&b, ' ');
        strbuf_appendf(&b, "%s #%d", "world", 42);
        CHECK(strcmp(strbuf_cstr(&b), "hello world #42") == 0);
        for (int i = 0; i < 1000; i++) strbuf_append(&b, S("xy"));
        CHECK(b.len == 15 + 2000 && b.ptr[b.len] == '\0');
        strbuf_clear(&b);
        CHECK(b.len == 0 && strbuf_str(&b).len == 0);

        Str low = str_lower(al, S("MiXeD"));
        CHECK(str_eq(low, S("mixed")) && low.ptr[5] == '\0');
        str_free(al, low);
    }
    CHECK(tracker_report(&tr));

    EXPECT_PANIC((void)at(S("abc"), 3));
}

/* ---------------------------------------------------------------- vec */

static int cmp_int(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return (x > y) - (x < y);
}

typedef struct { int x, y; } Point;
typedef Vec(Point) PointVec;

static void test_vec(void) {
    Tracker t = tracker_new(heap);
    Allocator al = tracker_allocator(&t);
    {
        owned(vec) IntVec v = vec_new(al);
        for (int i = 0; i < 100; i++) vec_push(&v, i);
        CHECK(v.len == 100 && at(v, 0) == 0 && at(v, 99) == 99);

        CHECK(vec_pop(&v) == 99 && v.len == 99);
        vec_last(&v) = -1;
        CHECK(at(v, 98) == -1);

        vec_insert(&v, 0, 1000);
        CHECK(at(v, 0) == 1000 && at(v, 1) == 0 && v.len == 100);
        vec_insert(&v, v.len, 2000);
        CHECK(vec_last(&v) == 2000);

        CHECK(vec_remove(&v, 0) == 1000 && at(v, 0) == 0);
        CHECK(vec_swap_remove(&v, 0) == 0); /* the last element moves into slot 0 */
        CHECK(at(v, 0) == 2000);

        vec_sort(&v, cmp_int);
        bool sorted = true;
        for_range(i, 1, v.len) sorted &= at(v, i - 1) <= at(v, i);
        CHECK(sorted);

        long sum = 0;
        for_each(x, v) sum += *x;
        CHECK(sum > 0);

        vec_clear(&v);
        CHECK(v.len == 0);
        int empty_iter = 0;
        for_each(x, v) empty_iter++;
        CHECK(empty_iter == 0);

        owned(vec) PointVec pts = vec_new(al);
        vec_push(&pts, (Point){ 1, 2 });
        vec_push(&pts, (Point){ .x = 3, .y = 4 });
        CHECK(at(pts, 1).y == 4);
        at(pts, 0).x = 9;
        CHECK(pts.ptr[0].x == 9);

        owned(vec) StrVec words = vec_new(al);
        vec_reserve(&words, 64);
        CHECK(words.cap >= 64);

        EXPECT_PANIC((void)at(v, 0));
        EXPECT_PANIC((void)vec_pop(&v));
        EXPECT_PANIC((void)vec_remove(&pts, 2));
        EXPECT_PANIC(vec_insert(&pts, 5, (Point){ 0 }));
        EXPECT_PANIC({ IntVec bad = { 0 }; vec_push(&bad, 1); }); /* no allocator */
    }
    CHECK(tracker_report(&t));
}

/* ---------------------------------------------------------------- map */

static void test_map(void) {
    Tracker t = tracker_new(heap);
    Allocator al = tracker_allocator(&t);
    {
        owned(map) IntMap m = map_new(al);
        CHECK(map_get(&m, S("missing")) == NULL);

        map_put(&m, S("one"), 1);
        map_put(&m, S("two"), 2);
        map_put(&m, S("one"), 11);
        CHECK(m.len == 2 && *map_get(&m, S("one")) == 11);
        CHECK(map_has(&m, S("two")) && !map_has(&m, S("three")));

        /* keys are copied: temporaries are fine */
        char buf[32];
        for (int i = 0; i < 2000; i++) {
            snprintf(buf, sizeof buf, "key-%d", i);
            map_put(&m, str_from_cstr(buf), i);
        }
        CHECK(m.len == 2002);
        bool all = true;
        for (int i = 0; i < 2000; i++) {
            snprintf(buf, sizeof buf, "key-%d", i);
            int *v = map_get(&m, str_from_cstr(buf));
            all &= v && *v == i;
        }
        CHECK(all);

        for (int i = 0; i < 2000; i += 2) {
            snprintf(buf, sizeof buf, "key-%d", i);
            CHECK(map_remove(&m, str_from_cstr(buf)));
        }
        CHECK(!map_remove(&m, S("key-0")));
        CHECK(m.len == 1002 && !map_has(&m, S("key-0")) && map_has(&m, S("key-1")));

        /* churn: tombstones must not fill the table */
        for (int round = 0; round < 50; round++) {
            for (int i = 0; i < 100; i++) {
                snprintf(buf, sizeof buf, "tmp-%d", i);
                map_put(&m, str_from_cstr(buf), i);
            }
            for (int i = 0; i < 100; i++) {
                snprintf(buf, sizeof buf, "tmp-%d", i);
                map_remove(&m, str_from_cstr(buf));
            }
        }
        CHECK(m.len == 1002);

        usize seen = 0;
        for_map(i, m) seen++;
        CHECK(seen == m.len);

        /* counting with map_entry */
        owned(map) IntMap counts = map_new(al);
        Str rest = S("a b a c b a"), w;
        while (str_next_word(&rest, &w)) (*map_entry(&counts, w))++;
        CHECK(*map_get(&counts, S("a")) == 3 && *map_get(&counts, S("b")) == 2 && *map_get(&counts, S("c")) == 1);
    }
    CHECK(tracker_report(&t));
}

/* ---------------------------------------------------------------- cleanup */

static int early_return(Tracker *t, bool bail) {
    owned(vec) IntVec v = vec_new(tracker_allocator(t));
    vec_push(&v, 1);
    if (bail) return -1; /* v is still freed */
    vec_push(&v, 2);
    return (int)v.len;
}

static void test_owned(void) {
    Tracker t = tracker_new(heap);
    CHECK(early_return(&t, true) == -1);
    CHECK(early_return(&t, false) == 2);
    CHECK(t.live_count == 0);
    {
        owned(malloc) char *s = strdup("freed at scope end");
        CHECK(s != NULL);
    }
}

int main(void) {
    printf("fastc %s tests\n", FASTC_VERSION);
    RUN(test_core);
    RUN(test_tracker);
    RUN(test_arena);
    RUN(test_result);
    RUN(test_str);
    RUN(test_vec);
    RUN(test_map);
    RUN(test_owned);
    printf("%d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
