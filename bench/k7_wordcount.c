// K7 — word frequency over a generated corpus, C. A hand-rolled
// open-addressing table with string keys (FNV-1a 64, linear probing, grow at
// 0.7 load). Words come from the k5 xorshift64 stream, one draw per word.
// Anchor = the count of the most frequent word.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define DEFAULT_N 5000000L
#define MODULUS 10000L

typedef struct {
    char **keys;
    long *counts;
    size_t cap; // always a power of two
    size_t len;
} Table;

static size_t hash_str(const char *s) {
    size_t h = 1469598103934665603UL; // FNV-1a 64 offset basis
    while (*s) {
        h ^= (unsigned char)*s++;
        h *= 1099511628211UL;
    }
    return h;
}

static void table_init(Table *t, size_t cap) {
    t->cap = cap;
    t->len = 0;
    t->keys = calloc(cap, sizeof(char *));
    t->counts = calloc(cap, sizeof(long));
}

static void table_grow(Table *t) {
    size_t ncap = t->cap * 2, mask = ncap - 1;
    char **nk = calloc(ncap, sizeof(char *));
    long *nc = calloc(ncap, sizeof(long));
    for (size_t j = 0; j < t->cap; j++) {
        if (!t->keys[j]) continue;
        size_t i = hash_str(t->keys[j]) & mask;
        while (nk[i]) i = (i + 1) & mask;
        nk[i] = t->keys[j]; // move the pointer; no re-strdup
        nc[i] = t->counts[j];
    }
    free(t->keys);
    free(t->counts);
    t->keys = nk;
    t->counts = nc;
    t->cap = ncap;
}

static void table_bump(Table *t, const char *key) {
    size_t mask = t->cap - 1;
    size_t i = hash_str(key) & mask;
    while (t->keys[i]) {
        if (strcmp(t->keys[i], key) == 0) {
            t->counts[i]++;
            return;
        }
        i = (i + 1) & mask;
    }
    t->keys[i] = strdup(key);
    t->counts[i] = 1;
    t->len++;
    if (t->len * 10 >= t->cap * 7) table_grow(t);
}

int main(int argc, char **argv) {
    long n = (argc > 1) ? strtol(argv[1], NULL, 10) : DEFAULT_N;

    Table t;
    table_init(&t, 1024);

    uint64_t s = 88172645463325252ULL;
    char buf[32];
    for (long i = 0; i < n; i++) {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        long id = (long)((s >> 11) & 9007199254740991UL) % MODULUS;
        snprintf(buf, sizeof buf, "w%ld", id);
        table_bump(&t, buf);
    }

    // N=0 leaves the table empty and prints 0 — the same empty-input answer every
    // other language here gives.
    long max = 0;
    for (size_t j = 0; j < t.cap; j++) {
        if (t.keys[j] && t.counts[j] > max) max = t.counts[j];
    }
    printf("%ld\n", max);
    return 0;
}
