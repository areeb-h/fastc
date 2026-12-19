// Five-point stencil over a flat 2-D double grid, repeated. gcc -O2 stencil.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t w = 512, h = 512, reps = 400;
    double *g = malloc(sizeof *g * w * h), *o = calloc(w * h, sizeof *o);
    if (!g || !o) return 1;
    for (int64_t j = 0; j < w * h; j++) g[j] = (double)(j % 13) * 0.1;
    double total = 0.0;
    for (int64_t r = 0; r < reps; r++) {
        g[r % (w * h)] += 1.0;
        for (int64_t y = 1; y < h - 1; y++)
            for (int64_t x = 1; x < w - 1; x++) {
                int64_t i = y * w + x;
                o[i] = g[i - 1] + g[i + 1] + g[i - w] + g[i + w] - 4.0 * g[i];
            }
        total += o[w + 1] + o[(h - 2) * w + (w - 2)];
    }
    printf("%.6f\n", total);
    free(g); free(o);
    return 0;
}
