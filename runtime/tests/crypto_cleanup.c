/* Exercise std.crypto's private C state while it is still live. The
 * substitutions are local to this test. All data is synthetic. */
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static int failures;
#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "crypto cleanup check failed at line %d\n", __LINE__); failures++; \
} } while (0)

static bool filled(const void *buf, size_t n, unsigned char value) {
    const unsigned char *p = buf;
    for (size_t i = 0; i < n; ++i) if (p[i] != value) return false;
    return true;
}

static unsigned draws, fail_at;
static int draw(void *buf, size_t n) {
    CHECK(n > 0 && n <= 256);
    memset(buf, 0x42, n);
    return ++draws == fail_at ? -1 : 0;
}

static size_t pending;
static unsigned cleared;
static void *work_alloc(size_t n, size_t size) {
    CHECK(!pending);
    if (__builtin_mul_overflow(n, size, &pending)) abort();
    return calloc(n, size);
}

static void work_free(void *p) {
    CHECK(p && pending && filled(p, pending, 0));
    ++cleared;
    pending = 0;
    free(p);
}

#define getentropy draw
#define calloc work_alloc
#define free work_free
#include "../../std/crypto.c"
#undef free
#undef calloc
#undef getentropy

static void random_buffer(void) {
    unsigned char buf[515];
    for (fail_at = 0; fail_at <= 3; ++fail_at) {
        draws = 0;
        memset(buf, 0x7e, sizeof buf);
        CHECK(fastc_crypto_random(buf + 1, 513) == (fail_at == 0));
        CHECK(draws == (fail_at ? fail_at : 3));
        CHECK(filled(buf + 1, 513, fail_at ? 0 : 0x42));
        CHECK(buf[0] == 0x7e && buf[514] == 0x7e);
    }
    draws = 0;
    CHECK(fastc_crypto_random(NULL, 0) && !draws);
}

static void contexts(void) {
    unsigned char src[257], out[65];
    memset(src, 0x5c, sizeof src);
    memset(out, 0xab, sizeof out);
    fastc_sha256_t sha;
    fastc_sha256_init(&sha);
    fastc_sha256_update(&sha, src, sizeof src);
    fastc_sha256_final(&sha, out);
    CHECK(filled(&sha, sizeof sha, 0));
    CHECK(!filled(out, 32, 0) && out[32] == 0xab);

    fastc_blake2b_t blake;
    fastc_blake2b_init(&blake, 64);
    fastc_blake2b_update(&blake, src, sizeof src);
    fastc_blake2b_final(&blake, out);
    CHECK(filled(&blake, sizeof blake, 0));
    CHECK(!filled(out, 64, 0) && out[64] == 0xab);
    CHECK(filled(src, sizeof src, 0x5c));
}

static void password_work(void) {
    /* RFC 9106 section 5.3, also tested through tests/golden/crypto.fc. */
    const unsigned char expected[32] = {
        0x0d,0x64,0x0d,0xf5,0x8d,0x78,0x76,0x6c,0x08,0xc0,0x37,0xa3,0x4a,0x8b,0x53,0xc9,
        0xd0,0x1e,0xf0,0x45,0x2d,0x75,0xb6,0x5e,0xb5,0x25,0x20,0xe9,0x6b,0x01,0xe6,0x59
    };
    unsigned char pw[32], salt[16], key[8], ad[12], out[32];
    memset(pw, 1, sizeof pw);
    memset(salt, 2, sizeof salt);
    memset(key, 3, sizeof key);
    memset(ad, 4, sizeof ad);
    CHECK(fastc_crypto_argon2id(pw, sizeof pw, salt, sizeof salt, key, sizeof key,
                                ad, sizeof ad, 32, 3, 4, out, sizeof out));
    CHECK(cleared == 1 && !pending);
    CHECK(filled(pw, sizeof pw, 1) && filled(key, sizeof key, 3));
    CHECK(filled(salt, sizeof salt, 2) && filled(ad, sizeof ad, 4));
    CHECK(!memcmp(out, expected, sizeof expected));
}

int main(void) {
    random_buffer();
    contexts();
    password_work();
    printf("crypto cleanup: %d failures\n", failures);
    return failures != 0;
}
