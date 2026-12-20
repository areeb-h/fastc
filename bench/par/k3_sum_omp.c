// K3 with OpenMP, in std.par's order: par.sum's blocks of 4096 and
// map_reduce's leaves (common.h) reduced on threads (schedule(static)),
// then the pairwise tree on the calling thread. Not
// OpenMP's own `reduction` clause, whose grouping depends on the thread
// count. OMP_NUM_THREADS sets the threads.
//   cc -O3 -ffp-contract=off -fopenmp k3_sum_omp.c -o k3_sum_omp
#include "common.h"

int main(int argc, char **argv) {
    int64_t n = size_arg(argc, argv), b = blocks_of(n), c = leaf_size(n), l = leaves_of(n);
    double *xs = inputs(n);
    double t0 = now_ms();
    double *part = malloc((size_t)(b > l ? b : l > 0 ? l : 1) * sizeof(double));
    if (!part) { perror("malloc"); return 1; }
#pragma omp parallel for schedule(static)
    for (int64_t k = 0; k < b; k++) {
        int64_t s = k * BLOCK, e = s + BLOCK < n ? s + BLOCK : n;
        part[k] = block_sum(xs + s, e - s);
    }
    double total = tree(part, b);
    double t1 = now_ms();
#pragma omp parallel for schedule(static)
    for (int64_t k = 0; k < l; k++) {
        int64_t s = k * c, e = s + c < n ? s + c : n;
        part[k] = block_squares(xs + s, e - s);
    }
    double squares = tree(part, l);
    double t2 = now_ms();
    printf("%.17g\n%.17g\n", total, squares);
    fprintf(stderr, "time sum %.3f\ntime squares %.3f\n", t1 - t0, t2 - t1);
    free(part);
    free(xs);
    return 0;
}
