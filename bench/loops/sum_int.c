// Sum of an int64_t array by index, repeated. gcc -O2 sum_int.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t n = 100000, reps = 4000;
    int64_t *xs = malloc(sizeof *xs * n);
    if (!xs) return 1;
    for (int64_t j = 0; j < n; j++) xs[j] = j % 1000 - 500;
    int64_t total = 0;
    for (int64_t r = 0; r < reps; r++) {
        xs[r % n] += 1;
        int64_t s = 0;
        for (int64_t i = 0; i < n; i++) s += xs[i];
        total += s;
    }
    printf("%lld\n", (long long)total);
    free(xs);
    return 0;
}
