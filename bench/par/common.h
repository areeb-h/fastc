// Shared by the C comparators of bench/par (ADR 0117 K3 and K4): the same
// seeded data as the Fastc programs, std.par's float order (ADR 0117
// sections 3.2 and 3.3) and a monotonic clock. Compiled at -O3
// -ffp-contract=off, as Fastc's own C is.
#ifndef BENCH_PAR_COMMON_H
#define BENCH_PAR_COMMON_H
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

#define BLOCK 4096

static double *inputs(int64_t n) {
    double *xs = malloc((size_t)(n > 0 ? n : 1) * sizeof(double));
    if (!xs) { perror("malloc"); exit(1); }
    int64_t s = 1;
    for (int64_t i = 0; i < n; i++) {
        s = (s * 1103515245 + 12345) % 2147483648;
        xs[i] = (double)s / 2147483648.0 - 0.5;
    }
    return xs;
}

static int64_t size_arg(int argc, char **argv) {
    if (argc < 2) return 10000000;
    char *end;
    long long v = strtoll(argv[1], &end, 10);
    if (*end || v < 0 || v > ((int64_t)1 << 40)) { fprintf(stderr, "bad size\n"); exit(2); }
    return v;
}

static double now_ms(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) != 0) { perror("clock_gettime"); exit(1); }
    return (double)t.tv_sec * 1000.0 + (double)t.tv_nsec / 1e6;
}

// Eight interleaved accumulators, combined ((a0+a1)+(a2+a3))+((a4+a5)+(a6+a7)).
static inline double block_sum(const double *x, int64_t n) {
    double a[8] = {0};
    int64_t i = 0;
    for (; i + 8 <= n; i += 8)
        for (int k = 0; k < 8; k++) a[k] += x[i + k];
    for (int k = 0; i < n; i++, k++) a[k] += x[i];
    return ((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7]));
}

// map_reduce's leaves (ADR 0117 section 3.2): c = max(1, ceil(n / 4096))
// elements each, so at most 4096 leaves; each a left fold from 0.0.
static inline int64_t leaf_size(int64_t n) { int64_t c = n / 4096 + (n % 4096 != 0); return c > 0 ? c : 1; }
static inline int64_t leaves_of(int64_t n) { int64_t c = leaf_size(n); return n / c + (n % c != 0); }

static inline double block_squares(const double *x, int64_t n) {
    double a = 0.0;
    for (int64_t i = 0; i < n; i++) a = a + x[i] * x[i];
    return a;
}

// The pairwise tree: v[2i] + v[2i+1], an odd last value moving up.
static inline double tree(double *v, int64_t len) {
    if (len == 0) return 0.0;
    while (len > 1) {
        int64_t half = len / 2;
        for (int64_t k = 0; k < half; k++) v[k] = v[2 * k] + v[2 * k + 1];
        if (len & 1) v[half] = v[len - 1];
        len = half + (len & 1);
    }
    return v[0];
}

static inline double poly(double x) {
    double p = 0.0;
    for (int k = 0; k < 32; k++) {
        double c = 1.0 / (double)(k + 2);
        p = p * x + (k % 2 == 0 ? c : -c);
    }
    return p;
}

static inline double checksum(const double *y, int64_t n) {
    double s = 0.0;
    for (int64_t i = 0; i < n; i++) s += y[i];
    return s;
}

static inline int64_t blocks_of(int64_t n) { return n / BLOCK + (n % BLOCK != 0); }
#endif
