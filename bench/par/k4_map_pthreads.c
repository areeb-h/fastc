// K4 with plain pthreads (see k4_map_omp.c).
//   cc -O3 -ffp-contract=off -pthread k4_map_pthreads.c -o k4_map_pthreads
#include "common.h"
#include "pt.h"

typedef struct { const double *xs; double *ys; } env;

static void polys(void *p, int64_t lo, int64_t hi) {
    env *e = p;
    for (int64_t i = lo; i < hi; i++) e->ys[i] = poly(e->xs[i]);
}

static void squares(void *p, int64_t lo, int64_t hi) {
    env *e = p;
    for (int64_t i = lo; i < hi; i++) e->ys[i] = e->xs[i] * e->xs[i] + 1.0;
}

int main(int argc, char **argv) {
    int64_t n = size_arg(argc, argv);
    int threads = pt_threads();
    double *xs = inputs(n);
    double t0 = now_ms();
    double *ps = malloc((size_t)(n > 0 ? n : 1) * sizeof(double));
    if (!ps) { perror("malloc"); return 1; }
    env a = { xs, ps };
    pt_run(polys, &a, n, threads);
    double t1 = now_ms();
    double *qs = malloc((size_t)(n > 0 ? n : 1) * sizeof(double));
    if (!qs) { perror("malloc"); return 1; }
    env b = { xs, qs };
    pt_run(squares, &b, n, threads);
    double t2 = now_ms();
    printf("%.17g\n%.17g\n", checksum(ps, n), checksum(qs, n));
    fprintf(stderr, "time poly %.3f\ntime square %.3f\n", t1 - t0, t2 - t1);
    free(ps);
    free(qs);
    free(xs);
    return 0;
}
