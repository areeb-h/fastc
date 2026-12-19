// Dot product of two double arrays by index, repeated. gcc -O2 dot.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t n = 100000, reps = 4000;
    double *a = malloc(sizeof *a * n), *b = malloc(sizeof *b * n);
    if (!a || !b) return 1;
    for (int64_t j = 0; j < n; j++) { a[j] = (double)(j % 97) * 0.01; b[j] = (double)(j % 89) * 0.02; }
    double total = 0.0;
    for (int64_t r = 0; r < reps; r++) {
        a[r % n] += 0.5;
        double s = 0.0;
        for (int64_t i = 0; i < n; i++) s += a[i] * b[i];
        total += s;
    }
    printf("%.6f\n", total);
    free(a); free(b);
    return 0;
}
