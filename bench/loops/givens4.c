/* Givens rotations over rows of a row-major matrix, four per pass, with
 * restrict row pointers (hand-written C reference).
 * cc -O2 -ffp-contract=off givens4.c -lm */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static void pass(double *restrict r0, double *restrict r1, double *restrict r2, double *restrict r3, double *restrict r4,
                 long n, const double *c, const double *s) {
    for (long k = 0; k < n; k++) {
        double f0 = r0[k], g0 = r1[k];
        r0[k] = s[0] * g0 + c[0] * f0;
        double f1 = c[0] * g0 - s[0] * f0, g1 = r2[k];
        r1[k] = s[1] * g1 + c[1] * f1;
        double f2 = c[1] * g1 - s[1] * f1, g2 = r3[k];
        r2[k] = s[2] * g2 + c[2] * f2;
        double f3 = c[2] * g2 - s[2] * f2, g3 = r4[k];
        r3[k] = s[3] * g3 + c[3] * f3;
        r4[k] = c[3] * g3 - s[3] * f3;
    }
}

static void sweep(double *z, long n, long t) {
    for (long i = n - 2; i >= 3; i -= 4) {
        double a = (double)(i + t) * 0.001, c[4], s[4];
        const double off[4] = {0.0, 0.1, 0.2, 0.3};
        for (int j = 0; j < 4; j++) { double x = a + off[j]; c[j] = 1.0 / sqrt(1.0 + x * x); s[j] = x * c[j]; }
        pass(z + (i + 1) * n, z + i * n, z + (i - 1) * n, z + (i - 2) * n, z + (i - 3) * n, n, c, s);
    }
}

int main(void) {
    long n = 1024;
    double *z = calloc(n * n, sizeof *z);
    for (long r = 0; r < n; r++) z[r * n + r] = 1.0;
    for (long t = 0; t < 400; t++) sweep(z, n, t);
    double trace = 0.0, norm = 0.0;
    for (long r = 0; r < n; r++) {
        trace += z[r * n + r];
        for (long c = 0; c < n; c++) norm += z[r * n + c] * z[r * n + c];
    }
    printf("trace %.6f norm %.6f\n", trace, norm);
    return 0;
}
