/* UUID benchmark (bench/uuid/README.md): the same work as uuid.fc with
 * util-linux's libuuid, which has v1 (uuid_generate_time), v4, v5,
 * formatting and parsing, but no v6 or v7. `libuuid MODE N` prints a
 * checksum. Build: cc -O2 libuuid.c -luuid */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <uuid/uuid.h>

static long made(const char *mode, long n) {
    uuid_t u, prev = {0};
    long later = 0;
    int v4 = !strcmp(mode, "v4");
    for (long i = 0; i < n; i++) {
        if (v4) uuid_generate_random(u); else uuid_generate_time(u);
        if (memcmp(u, prev, 16) > 0) later++;
        memcpy(prev, u, 16);
    }
    return later;
}

static long named(long n) {
    static char names[1024][32];
    static size_t lens[1024];
    for (int i = 0; i < 1024; i++) lens[i] = (size_t)snprintf(names[i], 32, "name-%d.example.com", i);
    const uuid_t *dns = uuid_get_template("dns");
    uuid_t u, prev = {0};
    long later = 0;
    for (long i = 0; i < n; i++) {
        uuid_generate_sha1(u, *dns, names[i & 1023], lens[i & 1023]);
        if (memcmp(u, prev, 16) > 0) later++;
        memcpy(prev, u, 16);
    }
    return later;
}

static long formatted(long n) {
    static uuid_t ids[1024];
    for (int i = 0; i < 1024; i++) uuid_generate_random(ids[i]);
    char buf[37];
    long sum = 0;
    for (long i = 0; i < n; i++) {
        uuid_unparse_lower(ids[i & 1023], buf);
        sum += (unsigned char)buf[i % 36];
    }
    return sum;
}

static long parsed(long n) {
    static char texts[1024][37];
    for (int i = 0; i < 1024; i++) { uuid_t t; uuid_generate_random(t); uuid_unparse_lower(t, texts[i]); }
    uuid_t u, prev = {0};
    long later = 0;
    for (long i = 0; i < n; i++) {
        if (uuid_parse(texts[i & 1023], u)) abort();
        if (memcmp(u, prev, 16) > 0) later++;
        memcpy(prev, u, 16);
    }
    return later;
}

int main(int argc, char **argv) {
    if (argc < 3) return 2;
    long n = atol(argv[2]), r;
    if (!strcmp(argv[1], "v5")) r = named(n);
    else if (!strcmp(argv[1], "format")) r = formatted(n);
    else if (!strcmp(argv[1], "parse")) r = parsed(n);
    else r = made(argv[1], n);
    printf("%ld\n", r);
    return 0;
}
