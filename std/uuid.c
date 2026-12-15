/* std.uuid's C (ADR 0100): the operating system's random bits, v7's
 * timestamp and counter, v1 and v6's Gregorian time, clock sequence and
 * node, MD5 and SHA-1 for v3 and v5, and canonical text written straight
 * into the formatter's buffer. Everything else is std/uuid.fc. */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#include <pthread.h>
#if defined(__APPLE__) || defined(__OpenBSD__) || defined(__FreeBSD__) || defined(__NetBSD__)
#include <stdlib.h>
#define FASTC_UUID_ARC4 1
#endif

/* The runtime, for FcBuf. */
#include "fastc/rt.h"

/* Per-thread state, started afresh in a process made by `fork`, so
 * parent and child never share random bits or v7's counter (section 4).
 * `fork` is seen by a handler counting forks in the child, not by asking
 * for the pid, which is a system call each time. */
static volatile unsigned long fastc_uuid_forks = 1;
static pthread_once_t fastc_uuid_once = PTHREAD_ONCE_INIT;
static __thread struct {
    unsigned long forks;
    unsigned used;
    uint64_t pool[32];
    int64_t last_ms;
    uint32_t counter;
    /* v1 and v6 (section 4): the last Gregorian 100 ns count handed out,
     * and the clock sequence and node, chosen at random when first used. */
    int64_t last_ticks;
    bool named;
    uint16_t clock_seq;
    uint64_t node;
} fastc_uuid_state = { 0, 32, { 0 }, -1, 0, -1, false, 0, 0 };

static void fastc_uuid_forked(void) { fastc_uuid_forks++; }
static void fastc_uuid_watch(void) { pthread_atfork(NULL, NULL, fastc_uuid_forked); }

static inline __attribute__((unused)) void fastc_uuid_entropy(void *buf, size_t n) {
#ifdef FASTC_UUID_ARC4
    arc4random_buf(buf, n);
#else
    unsigned char *p = buf;
    while (n > 0) {
        size_t chunk = n < 256 ? n : 256;
        if (getentropy(p, chunk) != 0) fc_panic(__FILE__, __LINE__, "std.uuid: the operating system's random source failed");
        p += chunk;
        n -= chunk;
    }
#endif
}

static inline __attribute__((unused)) void fastc_uuid_fresh(void) {
    if (__builtin_expect(fastc_uuid_state.forks != fastc_uuid_forks, 0)) {
        pthread_once(&fastc_uuid_once, fastc_uuid_watch);
        /* Wiped, so a child never hands out what its parent had drawn. */
        memset(fastc_uuid_state.pool, 0, sizeof fastc_uuid_state.pool);
        fastc_uuid_state.forks = fastc_uuid_forks;
        fastc_uuid_state.used = 32;
        fastc_uuid_state.last_ms = -1;
        fastc_uuid_state.counter = 0;
        fastc_uuid_state.last_ticks = -1;
        fastc_uuid_state.named = false;
    }
}

/* 64 bits from the operating system's cryptographic source, drawn 256
 * bytes at a time; each bit is handed out once. */
static inline __attribute__((unused)) uint64_t fastc_uuid_random(void) {
    fastc_uuid_fresh();
    if (fastc_uuid_state.used == 32) {
        fastc_uuid_entropy(fastc_uuid_state.pool, sizeof fastc_uuid_state.pool);
        fastc_uuid_state.used = 0;
    }
    uint64_t r = fastc_uuid_state.pool[fastc_uuid_state.used];
    fastc_uuid_state.pool[fastc_uuid_state.used++] = 0;
    return r;
}

/* v7's first 64 bits for Unix time `now_ms` (RFC 9562 section 6.2,
 * method 1): 48 bits of milliseconds, the version, then a 12-bit counter.
 * A new millisecond seeds the counter at random with its top bit clear;
 * the same millisecond adds one; a full counter moves the timestamp a
 * millisecond ahead; a clock that went back keeps the last timestamp. So
 * each result is greater than the one before, and the last 64 bits can be
 * random. */
static inline __attribute__((unused)) uint64_t fastc_uuid_v7_high_at(int64_t now_ms) {
    fastc_uuid_fresh();
    if (now_ms > fastc_uuid_state.last_ms) {
        fastc_uuid_state.last_ms = now_ms;
        fastc_uuid_state.counter = (uint32_t)(fastc_uuid_random() & 0x7ff);
    } else if (fastc_uuid_state.counter < 0xfff) {
        fastc_uuid_state.counter++;
    } else {
        fastc_uuid_state.last_ms++;
        fastc_uuid_state.counter = (uint32_t)(fastc_uuid_random() & 0x7ff);
    }
    uint64_t ms = (uint64_t)fastc_uuid_state.last_ms & 0xffffffffffffULL;
    return ms << 16 | 0x7000u | fastc_uuid_state.counter;
}

static inline __attribute__((unused)) uint64_t fastc_uuid_v7_high(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return fastc_uuid_v7_high_at((int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000);
}

/* 100 ns intervals from the Gregorian reform (1582-10-15, v1 and v6's
 * epoch) to the Unix epoch. */
#define FASTC_UUID_GREGORIAN 0x01B21DD213814000LL

/* v1 and v6's 60-bit timestamp for Unix time `unix_100ns`, in 100 ns
 * intervals since the Gregorian reform, by v7's rule: a later instant is
 * used as it is, and the same instant or a clock that went back takes the
 * last count plus one, so each count a process hands out is greater than
 * the one before, and the clock sequence can stay as it was chosen. */
static inline __attribute__((unused)) uint64_t fastc_uuid_ticks_at(int64_t unix_100ns) {
    fastc_uuid_fresh();
    int64_t ticks = unix_100ns + FASTC_UUID_GREGORIAN;
    if (ticks > fastc_uuid_state.last_ticks) fastc_uuid_state.last_ticks = ticks;
    else fastc_uuid_state.last_ticks++;
    return (uint64_t)fastc_uuid_state.last_ticks & 0x0fffffffffffffffULL;
}

static inline __attribute__((unused)) uint64_t fastc_uuid_ticks(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return fastc_uuid_ticks_at((int64_t)ts.tv_sec * 10000000 + ts.tv_nsec / 100);
}

/* The clock sequence and node, chosen once (and again after `fork`): 14
 * random bits, and 48 random bits with the multicast bit set (section
 * 6.10), so a node is never a hardware address and two processes don't
 * share one. */
static inline __attribute__((unused)) void fastc_uuid_name(void) {
    fastc_uuid_fresh();
    if (!fastc_uuid_state.named) {
        fastc_uuid_state.clock_seq = (uint16_t)(fastc_uuid_random() & 0x3fff);
        fastc_uuid_state.node = (fastc_uuid_random() & 0xffffffffffffULL) | 0x010000000000ULL;
        fastc_uuid_state.named = true;
    }
}

static inline __attribute__((unused)) uint64_t fastc_uuid_clock_seq(void) {
    fastc_uuid_name();
    return fastc_uuid_state.clock_seq;
}

static inline __attribute__((unused)) uint64_t fastc_uuid_node(void) {
    fastc_uuid_name();
    return fastc_uuid_state.node;
}

/* MD5 (RFC 1321) and SHA-1 (FIPS 180-4), only for v3 and v5's names
 * (RFC 9562 sections 5.3 and 5.5). Neither is offered as cryptography. */
static inline uint32_t fastc_uuid_rol(uint32_t x, int n) { return x << n | x >> (32 - n); }

static __attribute__((unused)) void fastc_uuid_md5_block(uint32_t h[4], const unsigned char *p) {
    static const uint32_t k[64] = {
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    };
    static const int r[64] = {
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    };
    uint32_t m[16];
    for (int i = 0; i < 16; i++)
        m[i] = (uint32_t)p[4 * i] | (uint32_t)p[4 * i + 1] << 8 | (uint32_t)p[4 * i + 2] << 16 | (uint32_t)p[4 * i + 3] << 24;
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3];
    for (int i = 0; i < 64; i++) {
        uint32_t f;
        int g;
        if (i < 16) { f = (b & c) | (~b & d); g = i; }
        else if (i < 32) { f = (d & b) | (~d & c); g = (5 * i + 1) % 16; }
        else if (i < 48) { f = b ^ c ^ d; g = (3 * i + 5) % 16; }
        else { f = c ^ (b | ~d); g = (7 * i) % 16; }
        uint32_t t = d;
        d = c;
        c = b;
        b = b + fastc_uuid_rol(a + f + k[i] + m[g], r[i]);
        a = t;
    }
    h[0] += a; h[1] += b; h[2] += c; h[3] += d;
}

static __attribute__((unused)) void fastc_uuid_sha1_block(uint32_t h[5], const unsigned char *p) {
    uint32_t w[80];
    for (int i = 0; i < 16; i++)
        w[i] = (uint32_t)p[4 * i] << 24 | (uint32_t)p[4 * i + 1] << 16 | (uint32_t)p[4 * i + 2] << 8 | (uint32_t)p[4 * i + 3];
    for (int i = 16; i < 80; i++) w[i] = fastc_uuid_rol(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
    for (int i = 0; i < 80; i++) {
        uint32_t f, k;
        if (i < 20) { f = (b & c) | (~b & d); k = 0x5a827999; }
        else if (i < 40) { f = b ^ c ^ d; k = 0x6ed9eba1; }
        else if (i < 60) { f = (b & c) | (b & d) | (c & d); k = 0x8f1bbcdc; }
        else { f = b ^ c ^ d; k = 0xca62c1d6; }
        uint32_t t = fastc_uuid_rol(a, 5) + f + e + k + w[i];
        e = d; d = c; c = fastc_uuid_rol(b, 30); b = a; a = t;
    }
    h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e;
}

/* Both pad the same way: a one bit, zeros, then the length in bits, in
 * 64-byte blocks; MD5 is little-endian and SHA-1 big-endian. */
static __attribute__((unused)) void fastc_uuid_digest(bool sha1, const unsigned char *data, size_t n, uint32_t *h) {
    size_t whole = n / 64 * 64;
    for (size_t i = 0; i < whole; i += 64) {
        if (sha1) fastc_uuid_sha1_block(h, data + i);
        else fastc_uuid_md5_block(h, data + i);
    }
    unsigned char tail[128] = { 0 };
    size_t rest = n - whole;
    memcpy(tail, data + whole, rest);
    tail[rest] = 0x80;
    size_t blocks = rest < 56 ? 1 : 2;
    uint64_t bits = (uint64_t)n * 8;
    for (int i = 0; i < 8; i++) {
        size_t at = blocks * 64 - 8 + (size_t)i;
        tail[at] = (unsigned char)(sha1 ? bits >> (56 - 8 * i) : bits >> (8 * i));
    }
    for (size_t i = 0; i < blocks; i++) {
        if (sha1) fastc_uuid_sha1_block(h, tail + 64 * i);
        else fastc_uuid_md5_block(h, tail + 64 * i);
    }
}

/* The first `out_n` bytes (at most 16 for MD5, 20 for SHA-1) of the
 * digest of `data`. */
static __attribute__((unused)) void fastc_uuid_md5(const void *data, size_t n, void *out, size_t out_n) {
    uint32_t h[4] = { 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476 };
    fastc_uuid_digest(false, data, n, h);
    unsigned char *o = out;
    for (size_t i = 0; i < out_n && i < 16; i++) o[i] = (unsigned char)(h[i / 4] >> (8 * (i % 4)));
}

static __attribute__((unused)) void fastc_uuid_sha1(const void *data, size_t n, void *out, size_t out_n) {
    uint32_t h[5] = { 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0 };
    fastc_uuid_digest(true, data, n, h);
    unsigned char *o = out;
    for (size_t i = 0; i < out_n && i < 20; i++) o[i] = (unsigned char)(h[i / 4] >> (24 - 8 * (i % 4)));
}

/* `8-4-4-4-12` lowercase hexadecimal of the two halves, into `out`. */
static inline __attribute__((unused)) void fastc_uuid_text(char out[36], uint64_t hi, uint64_t lo) {
    static const char digits[] = "0123456789abcdef";
    int k = 0;
    for (int i = 0; i < 32; i++) {
        if (i == 8 || i == 12 || i == 16 || i == 20) out[k++] = '-';
        uint64_t half = i < 16 ? hi : lo;
        out[k++] = digits[(half >> (60 - 4 * (i % 16))) & 0xf];
    }
}

/* How the formatter shows a `Uuid` (print, interpolation, std.log):
 * its canonical text, written into the buffer it is given. */
static __attribute__((unused)) void fastc_uuid_show(void *buf, const void *value) {
    const uint64_t *halves = value;
    char text[36];
    fastc_uuid_text(text, halves[0], halves[1]);
    fc_buf_add((FcBuf *)buf, text, 36);
}
