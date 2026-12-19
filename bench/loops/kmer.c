// Count 8-mers over a byte DNA sequence, repeated. gcc -O2 kmer.c
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(void) {
    int64_t n = 1000000, reps = 40, k = 8, mask = 65535;
    const uint8_t bases[4] = {'A', 'C', 'G', 'T'};
    uint8_t *seq = malloc(n);
    int64_t *counts = calloc(mask + 1, sizeof *counts);
    if (!seq || !counts) return 1;
    int64_t state = 12345;
    for (int64_t j = 0; j < n; j++) {
        state = (state * 1103515245 + 12345) % 2147483648;
        seq[j] = bases[state / 65536 % 4];
    }
    for (int64_t r = 0; r < reps; r++) {
        int64_t code = 0;
        for (int64_t i = 0; i < n; i++) {
            uint8_t b = seq[i];
            int64_t v = b == 'C' ? 1 : b == 'G' ? 2 : b == 'T' ? 3 : 0;
            code = ((code << 2) | v) & mask;
            if (i >= k - 1) counts[code] += 1;
        }
    }
    int64_t best = 0;
    for (int64_t c = 0; c <= mask; c++) if (counts[c] > counts[best]) best = c;
    printf("%lld %lld %lld\n", (long long)best, (long long)counts[best], (long long)counts[0]);
    free(seq); free(counts);
    return 0;
}
