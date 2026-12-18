/* Exercise the actual Linux poller, first with an uninterrupted stream of
 * signals, then with readiness from the signal handler. No timing upper
 * bound on shared CI. The enclosing script has a watchdog. */
#define _GNU_SOURCE
#include <assert.h>
#include <signal.h>
#include <stdio.h>
#include <sys/time.h>
#include "../../std/net.c"

/* Only this single-threaded test and its SIGALRM handler touch these. */
static volatile sig_atomic_t signals, notify_fd = -1;

static void interrupt(int signo) {
    (void)signo;
    int saved = errno;
    signals = 1;
    if (notify_fd >= 0 && write(notify_fd, "x", 1) != 1) _exit(2);
    errno = saved;
}

static void timer(int first_us, int interval_us) {
    struct itimerval it = {
        .it_interval = {0, interval_us},
        .it_value = {0, first_us}
    };
    assert(setitimer(ITIMER_REAL, &it, NULL) == 0);
}

/* 129 simultaneously readable sockets. Leave data in
 * place for an unrestricted poll, then drain with the HTTP turn limit.
 * No userspace truncation or reliance on a particular token order. */
static void batches(int p) {
    enum { N = 129, LIMIT = 64 };
    int pairs[N][2];
    bool seen[N] = {false};
    fastc_net_bound_next_batch(1);
    assert(fastc_net_wait(p, 0) == 0);
    for (int i = 0; i < N; i++) {
        assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pairs[i]) == 0);
        assert(fastc_net_watch(p, pairs[i][0], i, false, true) == 0);
        assert(write(pairs[i][1], "q", 1) == 1);
    }
    /* Empty polls and errors consume their limits, too. */
    assert(fastc_net_wait(p, 0) == N);
    fastc_net_bound_next_batch(1);
    assert(fastc_net_wait(-1, 0) == -1 && fastc_net_error() == EBADF);
    assert(fastc_net_wait(p, 0) == N);
    fastc_net_bound_next_batch(INT64_MAX);
    assert(fastc_net_wait(p, 0) == N);
    fastc_net_bound_next_batch(0);
    assert(fastc_net_wait(p, 0) == N);
    for (int turn = 0; turn < 3; turn++) {
        fastc_net_bound_next_batch(LIMIT);
        if (turn == 1) fastc_net_bound_next_wait(500);
        int n = fastc_net_wait(p, turn == 0 ? 0 : 10);
        assert(n == (turn < 2 ? LIMIT : 1));
        for (int j = 0; j < n; j++) {
            int64_t id = fastc_net_event_token(j);
            assert(id >= 0 && id < N && !seen[id]);
            seen[id] = true;
            assert(fastc_net_event_flags(j) == 1);
            char b;
            assert(read(pairs[id][0], &b, 1) == 1 && b == 'q');
        }
    }
    assert(fastc_net_wait(p, 0) == 0);
    for (int i = 0; i < N; i++) {
        assert(seen[i]);
        assert(close(pairs[i][0]) == 0 && close(pairs[i][1]) == 0);
    }
    puts("std.net 129 ready sockets delivered once in batches of 64, 64, 1");
}

/* A queued request should stay in the kernel until the worker can
 * handle it. Preserve EOF interest even with unread data in the socket. */
static void deferred_input(int p) {
    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    int fd = pair[0];
    assert(fastc_net_watch(p, fd, 41, false, true) == 0);
    assert(write(pair[1], "ab", 2) == 2);
    assert(fastc_net_wait(p, 0) == 1);
    assert(fastc_net_defer_next_read(41));
    assert(fastc_net_watch(p, fd, 41, false, false) == 0);
    assert(write(pair[1], "cd", 2) == 2);
    assert(fastc_net_wait(p, 0) == 0);
    assert(fastc_net_watch(p, fd, 41, false, true) == 0);
    assert(fastc_net_wait(p, 0) == 1);
    assert(fastc_net_event_token(0) == 41 && fastc_net_event_flags(0) == 1);
    char buf[4];
    assert(read(fd, buf, sizeof buf) == 4 && memcmp(buf, "abcd", 4) == 0);

    assert(fastc_net_defer_next_read(41));
    assert(fastc_net_watch(p, fd, 41, false, false) == 0);
    assert(write(pair[1], "e", 1) == 1);
    assert(shutdown(pair[1], SHUT_WR) == 0);
    assert(fastc_net_wait(p, 100) == 1);
    assert(fastc_net_event_token(0) == 41 && fastc_net_event_flags(0) == 4);

    /* The hint is consumed even if a registration fails or a different
     * token is watched. Public read:false still masks a half-close. */
    assert(fastc_net_watch(p, fd, 41, false, false) == 0);
    assert(fastc_net_wait(p, 0) == 0);
    assert(fastc_net_defer_next_read(41));
    assert(fastc_net_watch(-1, fd, 41, false, false) < 0);
    assert(fastc_net_watch(p, fd, 41, false, false) == 0);
    assert(fastc_net_wait(p, 0) == 0);
    assert(fastc_net_defer_next_read(42));
    assert(fastc_net_watch(p, fd, 41, false, false) == 0);
    assert(fastc_net_wait(p, 0) == 0);
    assert(fastc_net_watch(p, fd, 42, false, false) == 0);
    assert(fastc_net_wait(p, 0) == 0);
    assert(close(fd) == 0 && close(pair[1]) == 0);
    puts("std.http deferred input, rearm and half-close passed");
}

int main(void) {
    struct sigaction action = {0};
    action.sa_handler = interrupt;
    assert(sigemptyset(&action.sa_mask) == 0);
    assert(sigaction(SIGALRM, &action, NULL) == 0);
    int p = fastc_net_poller();
    assert(p >= 0);
    batches(p);
    deferred_input(p);
    int pair[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM, 0, pair) == 0);
    assert(fastc_net_watch(p, pair[0], 97, false, true) == 0);

    for (int fine = 0; fine < 2; fine++) {
        signals = 0;
        timer(2000, 2000);
        if (fine) fastc_net_bound_next_wait(25500);
        assert(fastc_net_wait(p, fine ? 500 : 25) == 0);
        timer(0, 0);
        assert(signals);
    }
    notify_fd = pair[1];
    timer(5000, 0);
    assert(fastc_net_wait(p, 1000) == 1);
    assert(fastc_net_event_token(0) == 97 && fastc_net_event_flags(0) == 1);
    char byte;
    assert(read(pair[0], &byte, 1) == 1 && byte == 'x');
    assert(fastc_net_wait(p, 0) == 0);
    assert(close(pair[0]) == 0 && close(pair[1]) == 0 && close(p) == 0);
    puts("std.net interrupted epoll waits and live socket readiness passed");
}
