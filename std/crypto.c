/* std.crypto's primitives (ADR 0061, section 1): the operating system's
   random source, SHA-256 (FIPS 180-4), HMAC-SHA256 (RFC 2104), BLAKE2b
   (RFC 7693) and Argon2id (RFC 9106), written from their specifications
   and tested against their published vectors. */
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#if defined(__APPLE__)
#include <sys/random.h>
#endif

/* Erase addressable work buffers before their lifetime ends. The empty
   assembly statement consumes the address and may read memory, so GCC
   and Clang must keep the stores even when the buffer goes out of scope.
   This makes no guarantee about copies in registers or caller storage. */
static void fastc_crypto_wipe(void *p, size_t n) {
#if defined(__GNUC__) || defined(__clang__)
    memset(p, 0, n);
    __asm__ __volatile__("" : : "r"(p) : "memory");
#else
    volatile unsigned char *bytes = p;
    for (size_t i = 0; i < n; ++i) bytes[i] = 0;
#endif
}

/* Fills `buf` from the operating system's cryptographic source. */
static inline __attribute__((unused)) bool fastc_crypto_random(void *buf, size_t n) {
    unsigned char *p = buf;
    size_t total = n;
    while (n > 0) {
        size_t chunk = n < 256 ? n : 256;
        if (getentropy(p, chunk) != 0) {
            fastc_crypto_wipe(buf, total);
            return false;
        }
        p += chunk;
        n -= chunk;
    }
    return true;
}

/* Whether `a` and `b` hold the same bytes, taking the same time for any
   bytes of a given length. */
static inline __attribute__((unused)) bool fastc_crypto_same(const void *a, size_t an, const void *b, size_t bn) {
    if (an != bn) return false;
    const volatile unsigned char *x = a, *y = b;
    unsigned char diff = 0;
    for (size_t i = 0; i < an; i++) diff |= x[i] ^ y[i];
    return diff == 0;
}

/* ---- SHA-256 ---- */

typedef struct {
    uint32_t h[8];
    uint64_t length;
    unsigned char buf[64];
    size_t used;
} fastc_sha256_t;

static const uint32_t fastc_sha256_k[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
};

static inline uint32_t fastc_rotr32(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

static void fastc_sha256_block(fastc_sha256_t *s, const unsigned char *p) {
    uint32_t w[64];
    for (int i = 0; i < 16; i++) {
        w[i] = (uint32_t)p[4 * i] << 24 | (uint32_t)p[4 * i + 1] << 16 | (uint32_t)p[4 * i + 2] << 8 | p[4 * i + 3];
    }
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = fastc_rotr32(w[i - 15], 7) ^ fastc_rotr32(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = fastc_rotr32(w[i - 2], 17) ^ fastc_rotr32(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = s->h[0], b = s->h[1], c = s->h[2], d = s->h[3], e = s->h[4], f = s->h[5], g = s->h[6], h = s->h[7];
    for (int i = 0; i < 64; i++) {
        uint32_t t1 = h + (fastc_rotr32(e, 6) ^ fastc_rotr32(e, 11) ^ fastc_rotr32(e, 25)) + ((e & f) ^ (~e & g)) + fastc_sha256_k[i] + w[i];
        uint32_t t2 = (fastc_rotr32(a, 2) ^ fastc_rotr32(a, 13) ^ fastc_rotr32(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
        h = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2;
    }
    s->h[0] += a; s->h[1] += b; s->h[2] += c; s->h[3] += d;
    s->h[4] += e; s->h[5] += f; s->h[6] += g; s->h[7] += h;
    fastc_crypto_wipe(w, sizeof w);
}

static void fastc_sha256_init(fastc_sha256_t *s) {
    static const uint32_t iv[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    memcpy(s->h, iv, sizeof iv);
    s->length = 0;
    s->used = 0;
}

static void fastc_sha256_update(fastc_sha256_t *s, const void *data, size_t n) {
    const unsigned char *p = data;
    s->length += n;
    while (n > 0) {
        size_t take = 64 - s->used < n ? 64 - s->used : n;
        memcpy(s->buf + s->used, p, take);
        s->used += take;
        p += take;
        n -= take;
        if (s->used == 64) {
            fastc_sha256_block(s, s->buf);
            s->used = 0;
        }
    }
}

static void fastc_sha256_final(fastc_sha256_t *s, unsigned char out[32]) {
    uint64_t bits = s->length * 8;
    unsigned char pad = 0x80;
    fastc_sha256_update(s, &pad, 1);
    unsigned char zero = 0;
    while (s->used != 56) fastc_sha256_update(s, &zero, 1);
    unsigned char len[8];
    for (int i = 0; i < 8; i++) len[i] = (unsigned char)(bits >> (56 - 8 * i));
    fastc_sha256_update(s, len, 8);
    for (int i = 0; i < 8; i++) {
        out[4 * i] = (unsigned char)(s->h[i] >> 24);
        out[4 * i + 1] = (unsigned char)(s->h[i] >> 16);
        out[4 * i + 2] = (unsigned char)(s->h[i] >> 8);
        out[4 * i + 3] = (unsigned char)s->h[i];
    }
    fastc_crypto_wipe(s, sizeof *s);
}

static inline __attribute__((unused)) void fastc_crypto_sha256(const void *data, size_t n, void *out, size_t out_n) {
    if (out_n != 32) abort();
    fastc_sha256_t s;
    fastc_sha256_init(&s);
    fastc_sha256_update(&s, data, n);
    fastc_sha256_final(&s, out);
}

static inline __attribute__((unused)) void fastc_crypto_hmac_sha256(const void *key, size_t key_n, const void *data, size_t n, void *out, size_t out_n) {
    if (out_n != 32) abort();
    unsigned char k[64] = {0};
    if (key_n > 64) {
        fastc_crypto_sha256(key, key_n, k, 32);
    } else if (key_n > 0) {
        memcpy(k, key, key_n);
    }
    unsigned char pad[64], inner[32];
    fastc_sha256_t s;
    for (int i = 0; i < 64; i++) pad[i] = k[i] ^ 0x36;
    fastc_sha256_init(&s);
    fastc_sha256_update(&s, pad, 64);
    fastc_sha256_update(&s, data, n);
    fastc_sha256_final(&s, inner);
    for (int i = 0; i < 64; i++) pad[i] = k[i] ^ 0x5c;
    fastc_crypto_wipe(k, sizeof k);
    fastc_sha256_init(&s);
    fastc_sha256_update(&s, pad, 64);
    fastc_crypto_wipe(pad, sizeof pad);
    fastc_sha256_update(&s, inner, 32);
    fastc_crypto_wipe(inner, sizeof inner);
    fastc_sha256_final(&s, out);
}

/* ---- BLAKE2b, unkeyed, any output length up to 64 bytes ---- */

typedef struct {
    uint64_t h[8];
    uint64_t t[2];
    unsigned char buf[128];
    size_t used;
    size_t out_n;
} fastc_blake2b_t;

static const uint64_t fastc_blake2b_iv[8] = {
    0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL, 0xa54ff53a5f1d36f1ULL,
    0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL, 0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL,
};

static const unsigned char fastc_blake2b_sigma[12][16] = {
    {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15},
    {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
    {11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4},
    {7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8},
    {9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13},
    {2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9},
    {12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11},
    {13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10},
    {6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5},
    {10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0},
    {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15},
    {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
};

static inline uint64_t fastc_rotr64(uint64_t x, int n) { return (x >> n) | (x << (64 - n)); }

static inline uint64_t fastc_load64(const unsigned char *p) {
    uint64_t v = 0;
    for (int i = 7; i >= 0; i--) v = v << 8 | p[i];
    return v;
}

static inline void fastc_store64(unsigned char *p, uint64_t v) {
    for (int i = 0; i < 8; i++) p[i] = (unsigned char)(v >> (8 * i));
}

static inline void fastc_store32(unsigned char *p, uint32_t v) {
    for (int i = 0; i < 4; i++) p[i] = (unsigned char)(v >> (8 * i));
}

#define FASTC_B2_G(a, b, c, d, x, y) do { \
    a = a + b + (x); d = fastc_rotr64(d ^ a, 32); c = c + d; b = fastc_rotr64(b ^ c, 24); \
    a = a + b + (y); d = fastc_rotr64(d ^ a, 16); c = c + d; b = fastc_rotr64(b ^ c, 63); \
} while (0)

static void fastc_blake2b_compress(fastc_blake2b_t *s, bool last) {
    uint64_t m[16], v[16];
    for (int i = 0; i < 16; i++) m[i] = fastc_load64(s->buf + 8 * i);
    for (int i = 0; i < 8; i++) {
        v[i] = s->h[i];
        v[i + 8] = fastc_blake2b_iv[i];
    }
    v[12] ^= s->t[0];
    v[13] ^= s->t[1];
    if (last) v[14] = ~v[14];
    for (int r = 0; r < 12; r++) {
        const unsigned char *z = fastc_blake2b_sigma[r];
        FASTC_B2_G(v[0], v[4], v[8], v[12], m[z[0]], m[z[1]]);
        FASTC_B2_G(v[1], v[5], v[9], v[13], m[z[2]], m[z[3]]);
        FASTC_B2_G(v[2], v[6], v[10], v[14], m[z[4]], m[z[5]]);
        FASTC_B2_G(v[3], v[7], v[11], v[15], m[z[6]], m[z[7]]);
        FASTC_B2_G(v[0], v[5], v[10], v[15], m[z[8]], m[z[9]]);
        FASTC_B2_G(v[1], v[6], v[11], v[12], m[z[10]], m[z[11]]);
        FASTC_B2_G(v[2], v[7], v[8], v[13], m[z[12]], m[z[13]]);
        FASTC_B2_G(v[3], v[4], v[9], v[14], m[z[14]], m[z[15]]);
    }
    for (int i = 0; i < 8; i++) s->h[i] ^= v[i] ^ v[i + 8];
    fastc_crypto_wipe(m, sizeof m);
    fastc_crypto_wipe(v, sizeof v);
}

static void fastc_blake2b_init(fastc_blake2b_t *s, size_t out_n) {
    memcpy(s->h, fastc_blake2b_iv, sizeof s->h);
    s->h[0] ^= 0x01010000ULL ^ (uint64_t)out_n;
    s->t[0] = s->t[1] = 0;
    s->used = 0;
    s->out_n = out_n;
}

static void fastc_blake2b_update(fastc_blake2b_t *s, const void *data, size_t n) {
    const unsigned char *p = data;
    while (n > 0) {
        /* The last block is compressed by `final`, with its flag set. */
        if (s->used == 128) {
            s->t[0] += 128;
            if (s->t[0] < 128) s->t[1]++;
            fastc_blake2b_compress(s, false);
            s->used = 0;
        }
        size_t take = 128 - s->used < n ? 128 - s->used : n;
        memcpy(s->buf + s->used, p, take);
        s->used += take;
        p += take;
        n -= take;
    }
}

static void fastc_blake2b_final(fastc_blake2b_t *s, unsigned char *out) {
    s->t[0] += s->used;
    if (s->t[0] < s->used) s->t[1]++;
    memset(s->buf + s->used, 0, 128 - s->used);
    fastc_blake2b_compress(s, true);
    unsigned char full[64];
    for (int i = 0; i < 8; i++) fastc_store64(full + 8 * i, s->h[i]);
    memcpy(out, full, s->out_n);
    fastc_crypto_wipe(full, sizeof full);
    fastc_crypto_wipe(s, sizeof *s);
}

static inline __attribute__((unused)) void fastc_crypto_blake2b(const void *data, size_t n, void *out, size_t out_n) {
    if (out_n == 0 || out_n > 64) abort();
    fastc_blake2b_t s;
    fastc_blake2b_init(&s, out_n);
    fastc_blake2b_update(&s, data, n);
    fastc_blake2b_final(&s, out);
}

/* H' of RFC 9106 section 3.3: BLAKE2b stretched to `out_n` bytes. */
static void fastc_argon2_hash(unsigned char *out, uint32_t out_n, const unsigned char *in, size_t in_n) {
    unsigned char prefix[4];
    fastc_store32(prefix, out_n);
    fastc_blake2b_t s;
    if (out_n <= 64) {
        fastc_blake2b_init(&s, out_n);
        fastc_blake2b_update(&s, prefix, 4);
        fastc_blake2b_update(&s, in, in_n);
        fastc_blake2b_final(&s, out);
        return;
    }
    unsigned char v[64];
    fastc_blake2b_init(&s, 64);
    fastc_blake2b_update(&s, prefix, 4);
    fastc_blake2b_update(&s, in, in_n);
    fastc_blake2b_final(&s, v);
    memcpy(out, v, 32);
    out += 32;
    uint32_t left = out_n - 32;
    while (left > 64) {
        fastc_crypto_blake2b(v, 64, v, 64);
        memcpy(out, v, 32);
        out += 32;
        left -= 32;
    }
    unsigned char last[64];
    fastc_crypto_blake2b(v, 64, last, left);
    memcpy(out, last, left);
    fastc_crypto_wipe(v, sizeof v);
    fastc_crypto_wipe(last, sizeof last);
}

/* ---- Argon2id ---- */

typedef struct { uint64_t v[128]; } fastc_argon2_block;

static inline uint64_t fastc_argon2_mix(uint64_t x, uint64_t y) {
    const uint64_t low = 0xFFFFFFFFULL;
    return x + y + 2 * ((x & low) * (y & low));
}

#define FASTC_A2_G(a, b, c, d) do { \
    a = fastc_argon2_mix(a, b); d = fastc_rotr64(d ^ a, 32); c = fastc_argon2_mix(c, d); b = fastc_rotr64(b ^ c, 24); \
    a = fastc_argon2_mix(a, b); d = fastc_rotr64(d ^ a, 16); c = fastc_argon2_mix(c, d); b = fastc_rotr64(b ^ c, 63); \
} while (0)

#define FASTC_A2_P(v0, v1, v2, v3, v4, v5, v6, v7, v8, v9, v10, v11, v12, v13, v14, v15) do { \
    FASTC_A2_G(v0, v4, v8, v12); FASTC_A2_G(v1, v5, v9, v13); FASTC_A2_G(v2, v6, v10, v14); FASTC_A2_G(v3, v7, v11, v15); \
    FASTC_A2_G(v0, v5, v10, v15); FASTC_A2_G(v1, v6, v11, v12); FASTC_A2_G(v2, v7, v8, v13); FASTC_A2_G(v3, v4, v9, v14); \
} while (0)

/* The compression function G (RFC 9106 section 3.5): `next` becomes
   G(prev, ref), XORed into its old value from the second pass on. */
static void fastc_argon2_fill(const fastc_argon2_block *prev, const fastc_argon2_block *ref, fastc_argon2_block *next, bool xor_old) {
    fastc_argon2_block r, keep;
    for (int i = 0; i < 128; i++) r.v[i] = prev->v[i] ^ ref->v[i];
    keep = r;
    if (xor_old) {
        for (int i = 0; i < 128; i++) keep.v[i] ^= next->v[i];
    }
    uint64_t *z = r.v;
    for (int i = 0; i < 8; i++) {
        uint64_t *q = z + 16 * i;
        FASTC_A2_P(q[0], q[1], q[2], q[3], q[4], q[5], q[6], q[7], q[8], q[9], q[10], q[11], q[12], q[13], q[14], q[15]);
    }
    for (int i = 0; i < 8; i++) {
        FASTC_A2_P(z[2 * i], z[2 * i + 1], z[2 * i + 16], z[2 * i + 17], z[2 * i + 32], z[2 * i + 33], z[2 * i + 48], z[2 * i + 49],
            z[2 * i + 64], z[2 * i + 65], z[2 * i + 80], z[2 * i + 81], z[2 * i + 96], z[2 * i + 97], z[2 * i + 112], z[2 * i + 113]);
    }
    for (int i = 0; i < 128; i++) next->v[i] = keep.v[i] ^ r.v[i];
    fastc_crypto_wipe(&r, sizeof r);
    fastc_crypto_wipe(&keep, sizeof keep);
}

static void fastc_argon2_next_addresses(fastc_argon2_block *address, fastc_argon2_block *input) {
    static const fastc_argon2_block zero;
    input->v[6]++;
    fastc_argon2_fill(&zero, input, address, false);
    fastc_argon2_fill(&zero, address, address, false);
}

static void fastc_argon2_block_bytes(unsigned char *out, const fastc_argon2_block *b) {
    for (int i = 0; i < 128; i++) fastc_store64(out + 8 * i, b->v[i]);
}

static void fastc_argon2_block_load(fastc_argon2_block *b, const unsigned char *in) {
    for (int i = 0; i < 128; i++) b->v[i] = fastc_load64(in + 8 * i);
}

/* Argon2id version 0x13 of `pwd` and `salt`, with the optional secret
   `key` and associated data `ad`, using `m_kib` KiB, `passes` passes and
   `lanes` lanes, into `out`. False for parameters outside RFC 9106's
   limits or when the memory can't be had. */
static inline __attribute__((unused)) bool fastc_crypto_argon2id(const void *pwd, size_t pwd_n, const void *salt, size_t salt_n,
    const void *key, size_t key_n, const void *ad, size_t ad_n, int64_t m_kib, int64_t passes, int64_t lanes, void *out, size_t out_n) {
    if (lanes < 1 || lanes > 0xFFFFFF || passes < 1 || passes > 0xFFFFFFFFLL || m_kib < 8 * lanes || m_kib > 0xFFFFFFFFLL
        || out_n < 4 || out_n > 0xFFFFFFFFULL || salt_n < 8 || pwd_n > 0xFFFFFFFFULL || salt_n > 0xFFFFFFFFULL
        || key_n > 0xFFFFFFFFULL || ad_n > 0xFFFFFFFFULL) {
        return false;
    }
    uint32_t p = (uint32_t)lanes, t = (uint32_t)passes;
    uint32_t blocks = 4 * p * ((uint32_t)m_kib / (4 * p));
    uint32_t lane_length = blocks / p, segment = lane_length / 4;
    size_t work_bytes;
    if (__builtin_mul_overflow((size_t)blocks, sizeof(fastc_argon2_block), &work_bytes)) return false;
    fastc_argon2_block *memory = calloc(blocks, sizeof *memory);
    if (!memory) return false;

    unsigned char h0[72], word[4];
    fastc_blake2b_t s;
    fastc_blake2b_init(&s, 64);
    uint32_t head[6] = {p, (uint32_t)out_n, (uint32_t)m_kib, t, 0x13, 2};
    for (int i = 0; i < 6; i++) {
        fastc_store32(word, head[i]);
        fastc_blake2b_update(&s, word, 4);
    }
    const void *parts[4] = {pwd, salt, key, ad};
    size_t sizes[4] = {pwd_n, salt_n, key_n, ad_n};
    for (int i = 0; i < 4; i++) {
        fastc_store32(word, (uint32_t)sizes[i]);
        fastc_blake2b_update(&s, word, 4);
        if (sizes[i]) fastc_blake2b_update(&s, parts[i], sizes[i]);
    }
    fastc_blake2b_final(&s, h0);

    unsigned char bytes[1024];
    for (uint32_t l = 0; l < p; l++) {
        for (uint32_t j = 0; j < 2; j++) {
            fastc_store32(h0 + 64, j);
            fastc_store32(h0 + 68, l);
            fastc_argon2_hash(bytes, 1024, h0, 72);
            fastc_argon2_block_load(&memory[l * lane_length + j], bytes);
        }
    }
    fastc_crypto_wipe(h0, sizeof h0);
    fastc_crypto_wipe(bytes, sizeof bytes);

    for (uint32_t pass = 0; pass < t; pass++) {
        for (uint32_t slice = 0; slice < 4; slice++) {
            for (uint32_t lane = 0; lane < p; lane++) {
                bool independent = pass == 0 && slice < 2;
                fastc_argon2_block address = {{0}}, input = {{0}};
                if (independent) {
                    input.v[0] = pass;
                    input.v[1] = lane;
                    input.v[2] = slice;
                    input.v[3] = blocks;
                    input.v[4] = t;
                    input.v[5] = 2;
                }
                uint32_t start = 0;
                if (pass == 0 && slice == 0) {
                    start = 2;
                    if (independent) fastc_argon2_next_addresses(&address, &input);
                }
                uint32_t curr = lane * lane_length + slice * segment + start;
                uint32_t prev = curr % lane_length == 0 ? curr + lane_length - 1 : curr - 1;
                for (uint32_t i = start; i < segment; i++, curr++, prev++) {
                    if (curr % lane_length == 1) prev = curr - 1;
                    uint64_t random;
                    if (independent) {
                        if (i % 128 == 0) fastc_argon2_next_addresses(&address, &input);
                        random = address.v[i % 128];
                    } else {
                        random = memory[prev].v[0];
                    }
                    uint32_t ref_lane = (pass == 0 && slice == 0) ? lane : (uint32_t)((random >> 32) % p);
                    bool same_lane = ref_lane == lane;
                    uint64_t area;
                    if (pass == 0) {
                        if (slice == 0) area = i - 1;
                        else if (same_lane) area = (uint64_t)slice * segment + i - 1;
                        else area = (uint64_t)slice * segment - (i == 0 ? 1 : 0);
                    } else {
                        area = same_lane ? (uint64_t)lane_length - segment + i - 1 : (uint64_t)lane_length - segment - (i == 0 ? 1 : 0);
                    }
                    uint64_t x = random & 0xFFFFFFFFULL;
                    x = (x * x) >> 32;
                    uint64_t relative = area - 1 - ((area * x) >> 32);
                    uint64_t from = (pass != 0 && slice != 3) ? (uint64_t)(slice + 1) * segment : 0;
                    uint32_t ref_index = (uint32_t)((from + relative) % lane_length);
                    fastc_argon2_fill(&memory[prev], &memory[(uint64_t)ref_lane * lane_length + ref_index], &memory[curr], pass != 0);
                }
            }
        }
    }

    fastc_argon2_block last = memory[lane_length - 1];
    for (uint32_t l = 1; l < p; l++) {
        for (int i = 0; i < 128; i++) last.v[i] ^= memory[l * lane_length + lane_length - 1].v[i];
    }
    fastc_argon2_block_bytes(bytes, &last);
    fastc_crypto_wipe(&last, sizeof last);
    fastc_argon2_hash(out, (uint32_t)out_n, bytes, 1024);
    fastc_crypto_wipe(bytes, sizeof bytes);
    fastc_crypto_wipe(memory, work_bytes);
    free(memory);
    return true;
}
