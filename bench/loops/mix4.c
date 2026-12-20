/* One write and four reads in one loop over five arrays (plain pointers,
 * no restrict: the compiler checks overlap at run time).
 * cc -O2 -ffp-contract=off mix4.c */
#include <stdio.h>
#include <stdlib.h>

__attribute__((noinline)) static void mix(double *out, const double *a, const double *b, const double *c, const double *d, long n) {
    for (long i = 0; i < n; i++)
        out[i] = a[i] * 1.5 + b[i] * 0.5 - c[i] * 0.25 + d[i] * 0.125;
}

int main(void) {
    long n = 4096, reps = 40000;
    double *out = calloc(n, sizeof *out), *a = malloc(n * sizeof *a), *b = malloc(n * sizeof *b);
    double *c = malloc(n * sizeof *c), *d = malloc(n * sizeof *d);
    for (long j = 0; j < n; j++) {
        a[j] = (double)(j % 7); b[j] = (double)(j % 11); c[j] = (double)(j % 13); d[j] = (double)(j % 17);
    }
    double total = 0.0;
    for (long r = 0; r < reps; r++) {
        a[r % n] += 1.0;
        mix(out, a, b, c, d, n);
        total += out[r % n];
    }
    printf("%.6f\n", total);
    return 0;
}
