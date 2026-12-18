/* Production std.net shim with scripted Linux wait results. The actual
 * clock and poller are exercised separately in net_wait_live.c. */
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/epoll.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

struct attempt {
    int64_t timeout; /* milliseconds for epoll_wait, ns for epoll_pwait2 */
    int error;
    int64_t advance_ns;
    int fine;
};
static const struct attempt *steps;
static size_t count, consumed;
static int64_t now;
static int reads, fail_read, expected_batch;

static void begin(const struct attempt *script, size_t length) {
    steps = script;
    count = length;
    consumed = 0;
    now = 999500000; /* cross a second boundary on most retries */
    reads = fail_read = 0;
    expected_batch = 1024;
}

#define BEGIN(...) do { \
    static const struct attempt script[] = {__VA_ARGS__}; \
    begin(script, sizeof script / sizeof *script); \
} while (0)

static int fake_clock(clockid_t clock, struct timespec *ts) {
    assert(clock == CLOCK_MONOTONIC);
    if (++reads == fail_read) {
        errno = EIO;
        return -1;
    }
    ts->tv_sec = (time_t)(now / 1000000000);
    ts->tv_nsec = (long)(now % 1000000000);
    return 0;
}

static int attempt(int fd, struct epoll_event *events, int limit, int64_t timeout, int fine) {
    assert(fd == 9 && limit == expected_batch && consumed < count);
    const struct attempt *s = &steps[consumed++];
    assert(s->timeout == timeout && s->fine == fine);
    now += s->advance_ns;
    if (s->error) {
        errno = s->error;
        return -1;
    }
    events[0].data.u64 = 73;
    events[0].events = EPOLLIN | EPOLLOUT;
    return 1;
}

#ifdef SYS_epoll_pwait2
static int fine_attempt(long nr, int fd, struct epoll_event *events, int limit,
                        const struct timespec *ts, const void *mask, int size) {
    assert(nr == SYS_epoll_pwait2 && mask == NULL && size == 0);
    return attempt(fd, events, limit, (int64_t)ts->tv_sec * 1000000000 + ts->tv_nsec, 1);
}
#define syscall fine_attempt
#endif
#define epoll_wait(fd, events, limit, ms) attempt(fd, events, limit, ms, 0)
#define clock_gettime fake_clock
/* How the kernel refuses epoll_pwait2: missing (ENOSYS), or refused by a
   seccomp or LSM policy (net_wait_eperm.c, net_wait_eacces.c). */
#ifndef WAIT_REFUSAL
#define WAIT_REFUSAL ENOSYS
#endif

#include "../../std/net.c"
#undef clock_gettime
#undef epoll_wait
#undef syscall

static void ready(int ms) {
    assert(fastc_net_wait(9, ms) == 1);
    assert(consumed == count);
    assert(fastc_net_event_token(0) == 73 && fastc_net_event_flags(0) == 3);
}

int main(void) {
    /* Rounding is only for the syscall. Never accumulate the rounding. */
    BEGIN({10, EINTR, 2250000, 0}, {8, EINTR, 2850000, 0}, {5, 0, 0, 0});
    expected_batch = 64;
    fastc_net_bound_next_batch(expected_batch);
    ready(10);
    BEGIN({5, EINTR, 1000000, 0}, {4, EINTR, 4000000, 0});
    assert(fastc_net_wait(9, 5) == 0 && consumed == count);
    BEGIN({INT32_MAX, EINTR, INT64_C(3000000000000000), 0});
    assert(fastc_net_wait(9, INT32_MAX) == 0 && consumed == count);
    BEGIN({-1, EINTR, 12000000, 0}, {-1, 0, 0, 0});
    ready(-1);
    assert(reads == 0);
    BEGIN({0, 0, 0, 0});
    fastc_net_bound_next_wait(1400);
    ready(0);
    assert(reads == 0);
    BEGIN({7, EINVAL, 0, 0});
    assert(fastc_net_wait(9, 7) == -1 && fastc_net_error() == EINVAL);
    BEGIN({2, EINTR, 10000, 0});
    fail_read = 2;
    assert(fastc_net_wait(9, 2) == -1 && fastc_net_error() == EIO);
    BEGIN({2, 0, 0, 0});
    fail_read = 1;
    assert(fastc_net_wait(9, 2) == -1 && fastc_net_error() == EIO && !consumed);

#ifdef SYS_epoll_pwait2
    BEGIN({1400000, EINTR, 567890, 1}, {832110, 0, 0, 1});
    fastc_net_bound_next_wait(1400);
    ready(-1);
    BEGIN({12, 0, 0, 0});
    ready(12); /* the timer hint was consumed exactly once */
    BEGIN({550000, EINTR, 560000, 1});
    fastc_net_bound_next_wait(550);
    assert(fastc_net_wait(9, 2) == 0 && consumed == count);
    BEGIN({2500000, WAIT_REFUSAL, 550000, 1}, {2, EINTR, 1100000, 0}, {1, 0, 0, 0});
    fastc_net_bound_next_wait(2500);
    expected_batch = 17;
    fastc_net_bound_next_batch(expected_batch);
    ready(500);
#endif
    BEGIN({3, EINTR, 1700000, 0}, {1, 0, 0, 0});
    fastc_net_bound_next_wait(2500);
    ready(-1);
    BEGIN({INT32_MAX, 0, 0, 0});
    fastc_net_bound_next_wait(INT64_MAX);
    ready(-1);
    puts("std.net wait budgets, retries, errors and event delivery passed");
}
