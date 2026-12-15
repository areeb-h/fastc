/* std.uuid's C (ADR 0100): the operating system's random bits, v7's
 * timestamp and counter, and canonical text written straight into the
 * formatter's buffer. Everything else is std/uuid.fc. */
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
} fastc_uuid_state = { 0, 32, { 0 }, -1, 0 };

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
