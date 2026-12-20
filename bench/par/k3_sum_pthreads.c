// K3 with plain pthreads, in std.par's order (see k3_sum_omp.c).
//   cc -O3 -ffp-contract=off -pthread k3_sum_pthreads.c -o k3_sum_pthreads
#include "common.h"
#include "pt.h"

typedef struct { const double *xs; int64_t n, c; double *part; } env;

static void sums(void *p, int64_t lo, int64_t hi) {
    env *e = p;
    for (int64_t k = lo; k < hi; k++) {
        int64_t s = k * BLOCK, end = s + BLOCK < e->n ? s + BLOCK : e->n;
        e->part[k] = block_sum(e->xs + s, end - s);
    }
}

static void squares(void *p, int64_t lo, int64_t hi) {
    env *e = p;
    for (int64_t k = lo; k < hi; k++) {
        int64_t s = k * e->c, end = s + e->c < e->n ? s + e->c : e->n;
        e->part[k] = block_squares(e->xs + s, end - s);
    }
}

int main(int argc, char **argv) {
    int64_t n = size_arg(argc, argv), b = blocks_of(n), c = leaf_size(n), l = leaves_of(n);
    int threads = pt_threads();
    double *xs = inputs(n);
    double t0 = now_ms();
    double *part = malloc((size_t)(b > l ? b : l > 0 ? l : 1) * sizeof(double));
    if (!part) { perror("malloc"); return 1; }
    env e = { xs, n, c, part };
    pt_run(sums, &e, b, threads);
    double total = tree(part, b);
    double t1 = now_ms();
    pt_run(squares, &e, l, threads);
    double sq = tree(part, l);
    double t2 = now_ms();
    printf("%.17g\n%.17g\n", total, sq);
    fprintf(stderr, "time sum %.3f\ntime squares %.3f\n", t1 - t0, t2 - t1);
    free(part);
    free(xs);
    return 0;
}
