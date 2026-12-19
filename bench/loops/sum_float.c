// Sum of a double array by index, repeated. gcc -O2 sum_float.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t n = 100000, reps = 4000;
    double *xs = malloc(sizeof *xs * n);
    if (!xs) return 1;
    for (int64_t j = 0; j < n; j++) xs[j] = (double)(j % 1000) * 0.001;
    double total = 0.0;
    for (int64_t r = 0; r < reps; r++) {
        xs[r % n] += 1.0;
        double s = 0.0;
        for (int64_t i = 0; i < n; i++) s += xs[i];
        total += s;
    }
    printf("%.6f\n", total);
    free(xs);
    return 0;
}
