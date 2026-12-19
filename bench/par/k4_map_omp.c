// K4 with OpenMP: each element's result is independent of the split.
// OMP_NUM_THREADS sets the threads.
//   cc -O3 -ffp-contract=off -fopenmp k4_map_omp.c -o k4_map_omp
#include "common.h"

int main(int argc, char **argv) {
    int64_t n = size_arg(argc, argv);
    double *xs = inputs(n);
    double t0 = now_ms();
    double *ps = malloc((size_t)(n > 0 ? n : 1) * sizeof(double));
    if (!ps) { perror("malloc"); return 1; }
#pragma omp parallel for schedule(static)
    for (int64_t i = 0; i < n; i++) ps[i] = poly(xs[i]);
    double t1 = now_ms();
    double *qs = malloc((size_t)(n > 0 ? n : 1) * sizeof(double));
    if (!qs) { perror("malloc"); return 1; }
#pragma omp parallel for schedule(static)
    for (int64_t i = 0; i < n; i++) qs[i] = xs[i] * xs[i] + 1.0;
    double t2 = now_ms();
    printf("%.17g\n%.17g\n", checksum(ps, n), checksum(qs, n));
    fprintf(stderr, "time poly %.3f\ntime square %.3f\n", t1 - t0, t2 - t1);
    free(ps);
    free(qs);
    free(xs);
    return 0;
}
