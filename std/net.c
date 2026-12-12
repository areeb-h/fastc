/* The std.net shim (ADR 0044; ADR 0042, section 8): numeric addresses,
 * non-blocking sockets and one readiness API over epoll (Linux) and
 * kqueue (macOS). Failing calls return -1 and leave the reason for
 * fastc_net_error: an errno value, or -1 for an address that isn't
 * numeric. EINTR is retried here and never reaches fastc. */
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#ifdef __APPLE__
#include <sys/event.h>
#else
#include <sys/epoll.h>
#endif

#define FASTC_NET_MAX_EVENTS 1024

static _Thread_local int fastc_net_err;
static _Thread_local struct { int64_t token; int flags; } fastc_net_events[FASTC_NET_MAX_EVENTS];

static inline __attribute__((unused)) int fastc_net_error(void) {
    return fastc_net_err;
}

static inline __attribute__((unused)) int fastc_net_fail(void) {
    fastc_net_err = errno;
    return -1;
}

/* Parses a numeric IPv4 or IPv6 address; 0 when it isn't one. */
static inline __attribute__((unused)) socklen_t fastc_net_address(const char *text, int port, struct sockaddr_storage *sa) {
    memset(sa, 0, sizeof *sa);
    struct sockaddr_in *v4 = (struct sockaddr_in *)sa;
    struct sockaddr_in6 *v6 = (struct sockaddr_in6 *)sa;
    if (inet_pton(AF_INET, text, &v4->sin_addr) == 1) {
        v4->sin_family = AF_INET;
        v4->sin_port = htons((uint16_t)port);
        return sizeof *v4;
    }
    if (inet_pton(AF_INET6, text, &v6->sin6_addr) == 1) {
        v6->sin6_family = AF_INET6;
        v6->sin6_port = htons((uint16_t)port);
        return sizeof *v6;
    }
    fastc_net_err = -1;
    return 0;
}

static inline __attribute__((unused)) int fastc_net_nonblocking(int fd) {
    int flags = fcntl(fd, F_GETFL);
    return flags < 0 ? -1 : fcntl(fd, F_SETFL, flags | O_NONBLOCK);
}

/* A close-on-exec stream socket, without SIGPIPE on macOS. */
static inline __attribute__((unused)) int fastc_net_socket(int family) {
    int fd = socket(family, SOCK_STREAM, 0);
    if (fd < 0) return fastc_net_fail();
    if (fcntl(fd, F_SETFD, FD_CLOEXEC) < 0) goto fail;
#ifdef __APPLE__
    int one = 1;
    if (setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one) < 0) goto fail;
#endif
    return fd;
fail:
    fastc_net_fail();
    close(fd);
    return -1;
}

static inline __attribute__((unused)) int fastc_net_listen(const char *address, int port) {
    struct sockaddr_storage sa;
    socklen_t len = fastc_net_address(address, port, &sa);
    if (!len) return -1;
    int fd = fastc_net_socket(sa.ss_family);
    if (fd < 0) return -1;
    int one = 1;
    if (setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) < 0
        || setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one) < 0
        || bind(fd, (struct sockaddr *)&sa, len) < 0
        || listen(fd, 1024) < 0
        || fastc_net_nonblocking(fd) < 0) {
        fastc_net_fail();
        close(fd);
        return -1;
    }
    return fd;
}

static inline __attribute__((unused)) int fastc_net_port(int fd) {
    struct sockaddr_storage sa;
    socklen_t len = sizeof sa;
    if (getsockname(fd, (struct sockaddr *)&sa, &len) < 0) return fastc_net_fail();
    return ntohs(sa.ss_family == AF_INET6 ? ((struct sockaddr_in6 *)&sa)->sin6_port
                                          : ((struct sockaddr_in *)&sa)->sin_port);
}

/* A waiting connection, non-blocking; -1 with error 0 when none waits.
 * accept4 would save the fcntl calls, but it is a GNU extension. */
static inline __attribute__((unused)) int fastc_net_accept(int fd) {
    for (;;) {
        int c = accept(fd, NULL, NULL);
        if (c >= 0) {
#ifdef __APPLE__
            int one = 1;
            if (setsockopt(c, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one) < 0) goto fail;
#endif
            if (fcntl(c, F_SETFD, FD_CLOEXEC) < 0 || fastc_net_nonblocking(c) < 0) goto fail;
            return c;
        fail:
            fastc_net_fail();
            close(c);
            return -1;
        }
        if (errno == EINTR || errno == ECONNABORTED) continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            fastc_net_err = 0;
            return -1;
        }
        return fastc_net_fail();
    }
}

/* Connects, blocking until it succeeds or fails, then makes the socket
 * non-blocking. An interrupted connect continues in the background, so it
 * is finished by waiting for the socket to become writable. */
static inline __attribute__((unused)) int fastc_net_connect(const char *address, int port) {
    struct sockaddr_storage sa;
    socklen_t len = fastc_net_address(address, port, &sa);
    if (!len) return -1;
    int fd = fastc_net_socket(sa.ss_family);
    if (fd < 0) return -1;
    if (connect(fd, (struct sockaddr *)&sa, len) < 0) {
        if (errno != EINTR) goto fail;
        struct pollfd p = { .fd = fd, .events = POLLOUT };
        int ready;
        while ((ready = poll(&p, 1, -1)) < 0 && errno == EINTR) {}
        if (ready < 0) goto fail;
        int err = 0;
        socklen_t err_len = sizeof err;
        if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &err, &err_len) < 0) goto fail;
        if (err) {
            errno = err;
            goto fail;
        }
    }
    if (fastc_net_nonblocking(fd) < 0) goto fail;
    return fd;
fail:
    fastc_net_fail();
    close(fd);
    return -1;
}

/* Bytes read, 0 when the peer has closed, -1 when nothing is available
 * yet, and -2 on failure. */
static inline __attribute__((unused)) ssize_t fastc_net_read(int fd, void *buf, size_t n) {
    for (;;) {
        ssize_t got = read(fd, buf, n);
        if (got >= 0) return got;
        if (errno == EINTR) continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) return -1;
        fastc_net_fail();
        return -2;
    }
}

/* Reads of up to this many bytes go through one reused buffer, so `read`
 * allocates only what arrived. fastc runs one thread per process. */
#define FASTC_NET_SCRATCH 65536
static unsigned char fastc_net_scratch[FASTC_NET_SCRATCH] __attribute__((unused));

/* `fastc_net_read` into the reused buffer, `n` at most FASTC_NET_SCRATCH. */
static inline __attribute__((unused)) ssize_t fastc_net_read_scratch(int fd, size_t n) {
    return fastc_net_read(fd, fastc_net_scratch, n < FASTC_NET_SCRATCH ? n : FASTC_NET_SCRATCH);
}

/* The first `n` bytes of the reused buffer, copied into `buf`. */
static inline __attribute__((unused)) void fastc_net_take_scratch(void *buf, size_t n) {
    if (n) memcpy(buf, fastc_net_scratch, n < FASTC_NET_SCRATCH ? n : FASTC_NET_SCRATCH);
}

/* Bytes written, 0 when the socket's buffer is full, -1 on failure. */
static inline __attribute__((unused)) ssize_t fastc_net_write(int fd, const void *buf, size_t n) {
#ifdef __APPLE__
    const int flags = 0;
#else
    const int flags = MSG_NOSIGNAL;
#endif
    for (;;) {
        ssize_t sent = send(fd, buf, n, flags);
        if (sent >= 0) return sent;
        if (errno == EINTR) continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) return 0;
        return fastc_net_fail();
    }
}

static inline __attribute__((unused)) int fastc_net_poller(void) {
#ifdef __APPLE__
    int fd = kqueue();
    if (fd < 0) return fastc_net_fail();
    if (fcntl(fd, F_SETFD, FD_CLOEXEC) < 0) {
        fastc_net_fail();
        close(fd);
        return -1;
    }
    return fd;
#else
    int fd = epoll_create1(EPOLL_CLOEXEC);
    return fd < 0 ? fastc_net_fail() : fd;
#endif
}

/* Watches `fd` for reading, and for writing when `write` is set; a second
 * call replaces the first. Polling is level-triggered. */
static inline __attribute__((unused)) int fastc_net_watch(int poller, int fd, int64_t token, bool write) {
#ifdef __APPLE__
    struct kevent ch[2];
    EV_SET(&ch[0], fd, EVFILT_READ, EV_ADD, 0, 0, (void *)(intptr_t)token);
    EV_SET(&ch[1], fd, EVFILT_WRITE, write ? EV_ADD : EV_DELETE, 0, 0, (void *)(intptr_t)token);
    if (kevent(poller, ch, 1, NULL, 0, NULL) < 0) return fastc_net_fail();
    if (kevent(poller, &ch[1], 1, NULL, 0, NULL) < 0 && !(errno == ENOENT && !write)) return fastc_net_fail();
    return 0;
#else
    struct epoll_event ev = { .events = EPOLLIN | EPOLLRDHUP | (write ? EPOLLOUT : 0u), .data.u64 = (uint64_t)token };
    if (epoll_ctl(poller, EPOLL_CTL_MOD, fd, &ev) == 0) return 0;
    if (errno == ENOENT && epoll_ctl(poller, EPOLL_CTL_ADD, fd, &ev) == 0) return 0;
    return fastc_net_fail();
#endif
}

/* Waits for events, at most FASTC_NET_MAX_EVENTS, keeping them for
 * fastc_net_event_token and fastc_net_event_flags: 1 readable,
 * 2 writable, 4 hung up. Returns how many there are. */
static inline __attribute__((unused)) int fastc_net_wait(int poller, int timeout_ms) {
    int n;
#ifdef __APPLE__
    struct kevent evs[FASTC_NET_MAX_EVENTS];
    struct timespec ts = { timeout_ms / 1000, (long)(timeout_ms % 1000) * 1000000L };
    while ((n = kevent(poller, NULL, 0, evs, FASTC_NET_MAX_EVENTS, timeout_ms < 0 ? NULL : &ts)) < 0 && errno == EINTR) {}
    if (n < 0) return fastc_net_fail();
    int out = 0;
    for (int i = 0; i < n; i++) {
        int64_t token = (int64_t)(intptr_t)evs[i].udata;
        int flags = (evs[i].filter == EVFILT_READ ? 1 : 2) | (evs[i].flags & (EV_EOF | EV_ERROR) ? 4 : 0);
        int j = 0;
        while (j < out && fastc_net_events[j].token != token) j++;
        if (j == out) {
            fastc_net_events[out].token = token;
            fastc_net_events[out++].flags = 0;
        }
        fastc_net_events[j].flags |= flags;
    }
    return out;
#else
    struct epoll_event evs[FASTC_NET_MAX_EVENTS];
    while ((n = epoll_wait(poller, evs, FASTC_NET_MAX_EVENTS, timeout_ms)) < 0 && errno == EINTR) {}
    if (n < 0) return fastc_net_fail();
    for (int i = 0; i < n; i++) {
        uint32_t e = evs[i].events;
        fastc_net_events[i].token = (int64_t)evs[i].data.u64;
        fastc_net_events[i].flags = (e & EPOLLIN ? 1 : 0) | (e & EPOLLOUT ? 2 : 0)
            | (e & (EPOLLHUP | EPOLLRDHUP | EPOLLERR) ? 4 : 0);
    }
    return n;
#endif
}

static inline __attribute__((unused)) int64_t fastc_net_event_token(int i) {
    return fastc_net_events[i].token;
}

static inline __attribute__((unused)) int fastc_net_event_flags(int i) {
    return fastc_net_events[i].flags;
}
