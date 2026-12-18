/* ADR 0061: std/crypto.c's Argon2id refuses inputs over RFC 9106's
 * limits (section 3.1: each length at most 2^32 - 1 bytes) before it
 * reads them, and still gives section 5.3's vector. Compiled by
 * crates/cli/tests/crypto_limits.rs. */
#include "../../../../std/crypto.c"
#include <stdio.h>

static int failures;
#define CHECK(c, ...) do { if (!(c)) { failures++; fprintf(stderr, __VA_ARGS__); fputc('\n', stderr); } } while (0)

int main(void) {
    unsigned char pwd[32], salt[16], key[8], ad[12], out[32];
    memset(pwd, 1, sizeof pwd);
    memset(salt, 2, sizeof salt);
    memset(key, 3, sizeof key);
    memset(ad, 4, sizeof ad);
    CHECK(fastc_crypto_argon2id(pwd, 32, salt, 16, key, 8, ad, 12, 32, 3, 4, out, 32), "the RFC 9106 parameters are refused");
    static const unsigned char want[32] = {
        0x0d, 0x64, 0x0d, 0xf5, 0x8d, 0x78, 0x76, 0x6c, 0x08, 0xc0, 0x37, 0xa3, 0x4a, 0x8b, 0x53, 0xc9,
        0xd0, 0x1e, 0xf0, 0x45, 0x2d, 0x75, 0xb6, 0x5e, 0xb5, 0x25, 0x20, 0xe9, 0x6b, 0x01, 0xe6, 0x59};
    CHECK(memcmp(out, want, 32) == 0, "RFC 9106 section 5.3's tag differs");
#if SIZE_MAX > 0xFFFFFFFFu
    /* Lengths of 2^32 and more: refused from the parameters alone, so the
       buffers behind them are never read. */
    const size_t over[] = {(size_t)0xFFFFFFFFu + 1, (size_t)0xFFFFFFFFu + 32, SIZE_MAX};
    for (size_t i = 0; i < sizeof over / sizeof over[0]; i++) {
        size_t n = over[i];
        CHECK(!fastc_crypto_argon2id(pwd, n, salt, 16, key, 8, ad, 12, 32, 3, 4, out, 32), "password of %zu bytes accepted", n);
        CHECK(!fastc_crypto_argon2id(pwd, 32, salt, n, key, 8, ad, 12, 32, 3, 4, out, 32), "salt of %zu bytes accepted", n);
        CHECK(!fastc_crypto_argon2id(pwd, 32, salt, 16, key, n, ad, 12, 32, 3, 4, out, 32), "secret of %zu bytes accepted", n);
        CHECK(!fastc_crypto_argon2id(pwd, 32, salt, 16, key, 8, ad, n, 32, 3, 4, out, 32), "data of %zu bytes accepted", n);
        CHECK(!fastc_crypto_argon2id(pwd, 32, salt, 16, key, 8, ad, 12, 32, 3, 4, out, n), "output of %zu bytes accepted", n);
    }
#endif
    if (failures) return 1;
    puts("ok");
    return 0;
}
