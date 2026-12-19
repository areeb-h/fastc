// Prefix sum into a second int64_t array, repeated. gcc -O2 prefix.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t n = 100000, reps = 4000;
    int64_t *xs = malloc(sizeof *xs * n), *ps = calloc(n, sizeof *ps);
    if (!xs || !ps) return 1;
    for (int64_t j = 0; j < n; j++) xs[j] = j % 7 - 3;
    int64_t total = 0;
    for (int64_t r = 0; r < reps; r++) {
        xs[r % n] += 1;
        int64_t run = 0;
        for (int64_t i = 0; i < n; i++) { run += xs[i]; ps[i] = run; }
        total += ps[n - 1];
    }
    printf("%lld\n", (long long)total);
    free(xs); free(ps);
    return 0;
}
