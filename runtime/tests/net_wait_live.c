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

int main(void) {
    struct sigaction action = {0};
    action.sa_handler = interrupt;
    assert(sigemptyset(&action.sa_mask) == 0);
    assert(sigaction(SIGALRM, &action, NULL) == 0);
    int p = fastc_net_poller();
    assert(p >= 0);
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
