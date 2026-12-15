/* std.time's C (ADR 0104): the two clocks, read as nanoseconds, and a
 * sleep. Everything else, calendar arithmetic and RFC 3339 included, is
 * std/time.fc. */
#include <errno.h>
#include <stdint.h>
#include <time.h>

/* The runtime, for panics. */
#include "fastc/rt.h"

/* A clock's reading in nanoseconds. A `Time` holds 64 bits of them, so a
 * reading outside 1677-09-21 to 2262-04-11 can't be held: that is a
 * panic, never a wrapped or clamped value. */
static inline __attribute__((unused)) int64_t fastc_time_read(clockid_t clock, const char *which) {
    struct timespec ts;
    if (clock_gettime(clock, &ts) != 0) fc_panic(__FILE__, __LINE__, "std.time: the %s clock can't be read", which);
    int64_t ns;
    if (__builtin_mul_overflow((int64_t)ts.tv_sec, (int64_t)1000000000, &ns)
        || __builtin_add_overflow(ns, (int64_t)ts.tv_nsec, &ns))
        fc_panic(__FILE__, __LINE__, "std.time: the %s clock reads a time outside 1677 to 2262, which a 64-bit count of nanoseconds can't hold", which);
    return ns;
}

/* Nanoseconds since 1970-01-01T00:00:00Z, leap seconds not counted. */
static inline __attribute__((unused)) int64_t fastc_time_wall(void) {
    return fastc_time_read(CLOCK_REALTIME, "system");
}

/* Nanoseconds from a clock that never goes back and isn't changed by
 * setting the system clock; its zero is unspecified. */
static inline __attribute__((unused)) int64_t fastc_time_monotonic(void) {
    return fastc_time_read(CLOCK_MONOTONIC, "monotonic");
}

/* Waits `ns` nanoseconds, or not at all when it isn't positive. A signal
 * that interrupts the wait doesn't shorten it. */
static inline __attribute__((unused)) void fastc_time_sleep(int64_t ns) {
    if (ns <= 0) return;
    struct timespec want = { .tv_sec = (time_t)(ns / 1000000000), .tv_nsec = (long)(ns % 1000000000) };
    struct timespec left;
    while (nanosleep(&want, &left) != 0 && errno == EINTR) want = left;
}
