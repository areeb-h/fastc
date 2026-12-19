/* Symmetric eigensolver, tql2-style (ADR 0118): hand-written C port of
 * tql2.rs, restrict-qualified array parameters, the same arithmetic in the
 * same order. cc -O2 -ffp-contract=off tql2.c -lm */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static double pythag(double a, double b) {
    double aa = fabs(a), ab = fabs(b);
    if (aa > ab) { double r = ab / aa; return aa * sqrt(1.0 + r * r); }
    if (ab == 0.0) return 0.0;
    double r = aa / ab;
    return ab * sqrt(1.0 + r * r);
}

static void tred2(double *restrict a, long n, double *restrict d, double *restrict e) {
    for (long i = n - 1; i > 0; i--) {
        long l = i - 1;
        double h = 0.0;
        if (l > 0) {
            double scale = 0.0;
            for (long k = 0; k < i; k++) scale += fabs(a[i * n + k]);
            if (scale == 0.0) {
                e[i] = a[i * n + l];
            } else {
                for (long k = 0; k < i; k++) {
                    a[i * n + k] /= scale;
                    h += a[i * n + k] * a[i * n + k];
                }
                double f = a[i * n + l];
                double g = f >= 0.0 ? -sqrt(h) : sqrt(h);
                e[i] = scale * g;
                h -= f * g;
                a[i * n + l] = f - g;
                f = 0.0;
                for (long j = 0; j < i; j++) {
                    a[j * n + i] = a[i * n + j] / h;
                    g = 0.0;
                    for (long k = 0; k < j + 1; k++) g += a[j * n + k] * a[i * n + k];
                    for (long k = j + 1; k < i; k++) g += a[k * n + j] * a[i * n + k];
                    e[j] = g / h;
                    f += e[j] * a[i * n + j];
                }
                double hh = f / (h + h);
                for (long j = 0; j < i; j++) {
                    f = a[i * n + j];
                    g = e[j] - hh * f;
                    e[j] = g;
                    for (long k = 0; k < j + 1; k++) a[j * n + k] -= f * e[k] + g * a[i * n + k];
                }
            }
        } else {
            e[i] = a[i * n + l];
        }
        d[i] = h;
    }
    d[0] = 0.0;
    e[0] = 0.0;
    for (long i = 0; i < n; i++) {
        if (d[i] != 0.0) {
            for (long j = 0; j < i; j++) {
                double g = 0.0;
                for (long k = 0; k < i; k++) g += a[i * n + k] * a[k * n + j];
                for (long k = 0; k < i; k++) a[k * n + j] -= g * a[k * n + i];
            }
        }
        d[i] = a[i * n + i];
        a[i * n + i] = 1.0;
        for (long j = 0; j < i; j++) { a[j * n + i] = 0.0; a[i * n + j] = 0.0; }
    }
}

static void tqli(double *restrict d, double *restrict e, long n, double *restrict z) {
    for (long i = 1; i < n; i++) e[i - 1] = e[i];
    e[n - 1] = 0.0;
    for (long l = 0; l < n; l++) {
        int iter = 0;
        for (;;) {
            long m = l;
            while (m < n - 1) {
                double dd = fabs(d[m]) + fabs(d[m + 1]);
                if (fabs(e[m]) <= 2.220446049250313e-16 * dd) break;
                m++;
            }
            if (m == l) break;
            if (++iter > 60) { fprintf(stderr, "too many iterations\n"); exit(101); }
            double g = (d[l + 1] - d[l]) / (2.0 * e[l]);
            double r = pythag(g, 1.0);
            double sign = g >= 0.0 ? fabs(r) : -fabs(r);
            g = d[m] - d[l] + e[l] / (g + sign);
            double s = 1.0, c = 1.0, p = 0.0;
            long i = m;
            int early = 0;
            while (i > l) {
                i--;
                double f = s * e[i], b = c * e[i];
                r = pythag(f, g);
                e[i + 1] = r;
                if (r == 0.0) { d[i + 1] -= p; e[m] = 0.0; early = 1; break; }
                s = f / r;
                c = g / r;
                g = d[i + 1] - p;
                r = (d[i] - g) * s + 2.0 * c * b;
                p = s * r;
                d[i + 1] = g + p;
                g = c * r - b;
                for (long k = 0; k < n; k++) {
                    double fk = z[k * n + i + 1];
                    z[k * n + i + 1] = s * z[k * n + i] + c * fk;
                    z[k * n + i] = c * z[k * n + i] - s * fk;
                }
            }
            if (early) continue;
            d[l] -= p;
            e[l] = g;
            e[m] = 0.0;
        }
    }
}

int main(void) {
    long n = 512;
    double *a = malloc(n * n * sizeof *a), *orig = malloc(n * n * sizeof *orig);
    double *d = calloc(n, sizeof *d), *e = calloc(n, sizeof *e);
    for (long i = 0; i < n; i++)
        for (long j = 0; j < n; j++) {
            double v = (double)((i + 1) * (j + 1) % 97) / 97.0;
            a[i * n + j] = i == j ? v + (double)(i % 13) : v;
        }
    memcpy(orig, a, n * n * sizeof *a);
    tred2(a, n, d, e);
    tqli(d, e, n, a);
    double trace = 0.0, sum = 0.0, lo = d[0], hi = d[0];
    for (long i = 0; i < n; i++) {
        trace += orig[i * n + i];
        sum += d[i];
        if (d[i] < lo) lo = d[i];
        if (d[i] > hi) hi = d[i];
    }
    double residual = 0.0, ortho = 0.0;
    long picks = 8;
    for (long p = 0; p < picks; p++) {
        long j = p * (n / picks);
        for (long i = 0; i < n; i++) {
            double av = 0.0;
            for (long k = 0; k < n; k++) av += orig[i * n + k] * a[k * n + j];
            double diff = fabs(av - d[j] * a[i * n + j]);
            if (diff > residual) residual = diff;
        }
        for (long q = 0; q < picks; q++) {
            long jj = q * (n / picks);
            double dot = 0.0;
            for (long k = 0; k < n; k++) dot += a[k * n + j] * a[k * n + jj];
            double err = fabs(dot - (jj == j ? 1.0 : 0.0));
            if (err > ortho) ortho = err;
        }
    }
    printf("trace %.6f sum %.6f\n", trace, sum);
    printf("lowest %.6f highest %.6f\n", lo, hi);
    printf("residual ok %s\n", residual < 1e-9 ? "true" : "false");
    printf("orthonormal ok %s\n", ortho < 1e-9 ? "true" : "false");
    return 0;
}
