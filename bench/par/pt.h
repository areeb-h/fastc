// A plain pthreads fork-join for bench/par: units [0, n) split into
// THREADS contiguous ranges, one pthread_create and pthread_join per
// thread per call (no pool). THREADS (1 to 1024, default 1) sets the count.
#ifndef BENCH_PAR_PT_H
#define BENCH_PAR_PT_H
#include <pthread.h>
#include <string.h>

typedef void (*pt_fn)(void *env, int64_t lo, int64_t hi);
typedef struct { pt_fn fn; void *env; int64_t lo, hi; } pt_range;

static void *pt_main(void *arg) {
    pt_range *r = arg;
    r->fn(r->env, r->lo, r->hi);
    return NULL;
}

static int pt_threads(void) {
    const char *t = getenv("THREADS");
    if (!t) return 1;
    char *end;
    long v = strtol(t, &end, 10);
    if (*end || v < 1 || v > 1024) { fprintf(stderr, "bad THREADS\n"); exit(2); }
    return (int)v;
}

static void pt_run(pt_fn fn, void *env, int64_t n, int threads) {
    pthread_t id[1024];
    pt_range r[1024];
    for (int t = 0; t < threads; t++) {
        r[t] = (pt_range){ fn, env, n * t / threads, n * (t + 1) / threads };
        if (t > 0) {
            int rc = pthread_create(&id[t], NULL, pt_main, &r[t]);
            if (rc != 0) { fprintf(stderr, "pthread_create: %s\n", strerror(rc)); exit(1); }
        }
    }
    fn(env, r[0].lo, r[0].hi);
    for (int t = 1; t < threads; t++) {
        int rc = pthread_join(id[t], NULL);
        if (rc != 0) { fprintf(stderr, "pthread_join: %s\n", strerror(rc)); exit(1); }
    }
}
#endif
