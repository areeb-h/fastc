/* std.par's pool (ADR 0117 P0/P1) on its own, without generated code:
 * results whatever the split, the lowest failing piece kept whichever
 * finishes first, many short calls, and par.sum's order and exactness.
 * Run at several FASTC_THREADS values (runtime/Makefile `par-check`), and
 * under ThreadSanitizer (`par-tsan`). Built with fastc/par_hooks.h. */
#include "fastc/par.h"

#include <assert.h>
#include <pthread.h>
#include <stdlib.h>
#include <time.h>

static int failures;
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "%s:%d: CHECK(%s) failed\n", __FILE__, __LINE__, #c); failures++; } } while (0)

static void sleep_ms(int ms) {
    struct timespec ts = { 0, (long)ms * 1000000L };
    nanosleep(&ts, NULL);
}

/* out[i] = i * i + base */
typedef struct { i64 *out; i64 base; } Squares;

static void squares(void *env, const FcParPiece *p) {
    const Squares *e = env;
    for (i64 i = p->lo; i < p->hi; i++) {
        if (((i - p->lo) & (FC_PAR_CHECK_EVERY - 1)) == 0 && fc_par_stop(p, i)) return;
        e->out[i] = i * i + e->base;
    }
}

/* Panics at `panic_at` and fails with a typed error at `error_at`; the
 * piece holding `slow_at` waits first, so it finishes last. */
typedef struct { i64 panic_at, panic_at2, error_at, slow_at; i64 *out; } Failing;

static void failing(void *env, const FcParPiece *p) {
    const Failing *e = env;
    if (p->lo <= e->slow_at && e->slow_at < p->hi) sleep_ms(30);
    for (i64 i = p->lo; i < p->hi; i++) {
        if (((i - p->lo) & (FC_PAR_CHECK_EVERY - 1)) == 0 && fc_par_stop(p, i)) return;
        if (i == e->panic_at || i == e->panic_at2) fc_panic("pool.fc", (int)(i % 1000), "boom at %lld", (long long)i);
        if (i == e->error_at) {
            i64 err = i;
            fc_trace_start("pool.fc", 7);
            fc_par_fail(p, &err);
            return;
        }
        e->out[i] = i;
    }
}

static void run_failing(Failing f, i64 n, i64 cutoff, int want_kind, i64 want_at) {
    i64 err = -1;
    FcParJob job = { .fn = failing, .env = &f, .units = n, .scale = 1, .cutoff = cutoff, .err = &err, .err_size = sizeof err };
    fc_par_run(&job);
    CHECK(job.kind == want_kind);
    if (want_kind == FC_PAR_PANIC) {
        char want[64];
        snprintf(want, sizeof want, "boom at %lld", (long long)want_at);
        CHECK(strcmp(job.message, want) == 0);
        CHECK(job.line == (int)(want_at % 1000));
    } else if (want_kind == FC_PAR_ERROR) {
        CHECK(fc_par_result(&job) == FC_PAR_ERROR);
        CHECK(err == want_at);
        CHECK(fc_trace_len == 1 && fc_trace[0].line == 7);
    }
}

/* Which thread ran each element, and the smallest piece but the last. */
typedef struct { pthread_t *owner; i64 n; atomic_llong smallest; } Owners;

static void owners(void *env, const FcParPiece *p) {
    Owners *e = env;
    pthread_t self = pthread_self();
    for (i64 i = p->lo; i < p->hi; i++) e->owner[i] = self;
    i64 size = p->hi - p->lo, seen = atomic_load(&e->smallest);
    if (p->hi < e->n)
        while (size < seen && !atomic_compare_exchange_weak(&e->smallest, &seen, size)) {}
    sleep_ms(1);
}

/* How many threads ran a job of n units with `threads:` and `chunk:`. */
static int run_owners(i64 n, int threads, i64 min_grain, i64 *smallest) {
    pthread_t *owner = calloc((size_t)n, sizeof *owner);
    assert(owner);
    Owners e = { owner, n, INT64_MAX };
    FcParJob job = { .fn = owners, .env = &e, .units = n, .scale = 1, .cutoff = fc_par_map_cutoff(min_grain),
                     .min_grain = min_grain, .threads = threads };
    fc_par_run(&job);
    CHECK(job.kind == FC_PAR_OK);
    pthread_t seen[FC_PAR_MAX_THREADS];
    int count = 0;
    for (i64 i = 0; i < n; i++) {
        int k = 0;
        while (k < count && !pthread_equal(seen[k], owner[i])) k++;
        if (k == count && count < FC_PAR_MAX_THREADS) seen[count++] = owner[i];
    }
    free(owner);
    *smallest = atomic_load(&e.smallest);
    return count;
}

/* std.http's panic notifier (ADR 0121), set on the calling thread. */
static int notified;
static void count_notify(void) { notified++; }

/* A reference of par.sum's float order, written separately. */
static f64 reference_sum(const f64 *x, i64 n) {
    if (n <= 0) return 0.0;
    i64 blocks = (n + FC_PAR_BLOCK - 1) / FC_PAR_BLOCK;
    f64 *v = calloc(blocks > 0 ? (size_t)blocks : 1, sizeof *v);
    assert(v);
    for (i64 b = 0; b < blocks; b++) {
        f64 acc[8] = { 0 };
        for (i64 i = b * FC_PAR_BLOCK; i < n && i < (b + 1) * FC_PAR_BLOCK; i++) acc[i % 8] += x[i];
        v[b] = ((acc[0] + acc[1]) + (acc[2] + acc[3])) + ((acc[4] + acc[5]) + (acc[6] + acc[7]));
    }
    i64 len = blocks;
    while (len > 1) {
        i64 next = 0;
        for (i64 k = 0; k + 1 < len; k += 2) v[next++] = v[k] + v[k + 1];
        if (len % 2) v[next++] = v[len - 1];
        len = next;
    }
    f64 r = blocks ? v[0] : 0.0;
    free(v);
    return r;
}

int main(void) {
    fc_rt_init(false);
    fc_par_configure();
    printf("par_pool: %d thread(s)\n", fc_par_threads());

    /* Results, whatever the split; the cutoff off and on. */
    for (i64 n = 0; n < 70000; n = n * 3 + 1) {
        for (int cut = 0; cut < 2; cut++) {
            i64 *out = calloc((size_t)(n ? n : 1), sizeof *out);
            Squares s = { out, 5 };
            FcParJob job = { .fn = squares, .env = &s, .units = n, .scale = 1, .cutoff = cut ? FC_PAR_MAP_CUTOFF : 0 };
            fc_par_run(&job);
            CHECK(job.kind == FC_PAR_OK);
            for (i64 i = 0; i < n; i++) CHECK(out[i] == i * i + 5);
            free(out);
        }
    }

    /* The lowest failing piece wins whichever finishes first. */
    i64 *out = calloc(100000, sizeof *out);
    run_failing((Failing){ 70000, -1, -1, -1, out }, 100000, 0, FC_PAR_PANIC, 70000);
    run_failing((Failing){ 99999, -1, -1, -1, out }, 100000, 0, FC_PAR_PANIC, 99999);
    run_failing((Failing){ 0, -1, -1, -1, out }, 100000, 0, FC_PAR_PANIC, 0);
    run_failing((Failing){ 90000, 10000, -1, 10000, out }, 100000, 0, FC_PAR_PANIC, 10000);
    run_failing((Failing){ 10000, 90000, -1, 90000, out }, 100000, 0, FC_PAR_PANIC, 10000);
    run_failing((Failing){ 50000, -1, 2000, 2000, out }, 100000, 0, FC_PAR_ERROR, 2000);
    run_failing((Failing){ 2000, -1, 50000, 2000, out }, 100000, 0, FC_PAR_PANIC, 2000);
    run_failing((Failing){ 70, -1, 30, -1, out }, 100, FC_PAR_MAP_CUTOFF, FC_PAR_ERROR, 30);

    /* A panic in a piece neither calls nor clears the calling thread's
     * notifier, whether the call reports it or a lower error wins: only
     * the panic raised again on the calling thread may. */
    fc_panic_notify = count_notify;
    run_failing((Failing){ 50000, -1, 2000, 2000, out }, 100000, 0, FC_PAR_ERROR, 2000);
    run_failing((Failing){ 90000, 10000, -1, 10000, out }, 100000, 0, FC_PAR_PANIC, 10000);
    run_failing((Failing){ 70, -1, 30, -1, out }, 100, FC_PAR_MAP_CUTOFF, FC_PAR_ERROR, 30);
    CHECK(notified == 0 && fc_panic_notify == count_notify);
    fc_panic_notify = NULL;
    free(out);

    /* Many short calls: wake-up and join. */
    for (int k = 0; k < 20000; k++) {
        i64 small[64];
        Squares s = { small, k };
        FcParJob job = { .fn = squares, .env = &s, .units = 64, .scale = 1, .cutoff = 0 };
        fc_par_run(&job);
        CHECK(small[63] == 63 * 63 + k);
    }

    /* `threads:` caps the threads a call uses, the caller included, and
     * `chunk:` the fewest units per piece (but the last); with `chunk:`
     * the cutoff is two pieces, so 64 units of chunk 1 may be split. */
    i64 smallest;
    for (int t = 1; t <= 3; t++) CHECK(run_owners(4000, t, 0, &smallest) <= t);
    CHECK(run_owners(4000, 1, 0, &smallest) == 1 && smallest == INT64_MAX);
    CHECK(run_owners(20000, 0, 3000, &smallest) <= fc_par_threads());
    CHECK(smallest == INT64_MAX || smallest >= 3000);
    CHECK(run_owners(5999, 0, 3000, &smallest) == 1);
    /* A chunk above the count, the cutoff off (FASTC_PAR_CUTOFF=0): one
     * piece, every element run. */
    {
        i64 big[100];
        Squares s = { big, 1 };
        FcParJob job = { .fn = squares, .env = &s, .units = 100, .scale = 1, .cutoff = 0, .min_grain = INT64_MAX };
        fc_par_run(&job);
        for (i64 i = 0; i < 100; i++) CHECK(big[i] == i * i + 1);
    }
    if (fc_par_threads() > 1) {
        run_owners(64, 0, 1, &smallest);
        CHECK(smallest < 64);
    }
    CHECK(fc_par_map_cutoff(0) == FC_PAR_MAP_CUTOFF && fc_par_map_cutoff(3) == 6 && fc_par_map_cutoff(INT64_MAX) == INT64_MAX);
    CHECK(fc_par_limit(false, 0, "t", "f", 1) == 0 && fc_par_limit(true, 5000, "t", "f", 1) == FC_PAR_MAX_THREADS);
    CHECK(fc_par_grain(false, 0, "t", "f", 1) == 0 && fc_par_grain(true, 7, "t", "f", 1) == 7);
    {
        FcArr *few = fc_arr_new(&fc_t_int, 3 * FC_PAR_BLOCK);
        for (i64 i = 0; i < 3 * FC_PAR_BLOCK; i++) ((i64 *)few->data)[i] = 2;
        few->len = 3 * FC_PAR_BLOCK;
        CHECK(fc_par_sum_i64(few, 1) == 6 * FC_PAR_BLOCK && fc_par_sum_i64(few, 2) == 6 * FC_PAR_BLOCK);
        fc_arr_release(few);
    }

    /* par.sum: floats in the documented order, integers exactly. */
    for (i64 n = 0; n < 200000; n = n * 5 + 3) {
        FcArr *a = fc_arr_new(&fc_t_float, (usize)n);
        f64 *x = (f64 *)a->data;
        unsigned s = 12345;
        for (i64 i = 0; i < n; i++) { s = s * 1103515245u + 12345u; x[i] = ((f64)(s >> 8) / 16777216.0 - 0.5) * 1e6; }
        a->len = (usize)n;
        f64 got = fc_par_sum_float(a, 0), want = reference_sum(x, n);
        CHECK(memcmp(&got, &want, sizeof got) == 0);
        fc_arr_release(a);
    }
    FcArr *ints = fc_arr_new(&fc_t_int, 3 * FC_PAR_BLOCK);
    i64 *iv = (i64 *)ints->data;
    for (i64 i = 0; i < 3 * FC_PAR_BLOCK; i++) iv[i] = i < FC_PAR_BLOCK ? INT64_MAX : (i < 2 * FC_PAR_BLOCK ? -INT64_MAX : 1);
    ints->len = 3 * FC_PAR_BLOCK;
    CHECK(fc_par_sum_i64(ints, 0) == FC_PAR_BLOCK);
    fc_arr_release(ints);

    if (failures) {
        fprintf(stderr, "par_pool: %d check(s) failed\n", failures);
        return 1;
    }
    printf("par_pool: ok\n");
    return 0;
}
