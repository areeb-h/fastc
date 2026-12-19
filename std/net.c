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
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <sys/event.h>
#else
#include <sys/epoll.h>
#include <sys/syscall.h>
/* The listener group's filter (fastc_net_group_listen) needs classic BPF.
 * Toolchains without the kernel headers, such as musl-gcc, lack
 * linux/filter.h, so its few definitions are repeated here; they are
 * the kernel's stable user ABI. */
#if defined(__has_include) && __has_include(<linux/filter.h>)
#include <linux/filter.h>
#else
struct sock_filter { uint16_t code; uint8_t jt, jf; uint32_t k; };
struct sock_fprog { unsigned short len; struct sock_filter *filter; };
#define BPF_LD 0x00
#define BPF_LDX 0x01
#define BPF_ALU 0x04
#define BPF_JMP 0x05
#define BPF_RET 0x06
#define BPF_W 0x00
#define BPF_H 0x08
#define BPF_B 0x10
#define BPF_ABS 0x20
#define BPF_IND 0x40
#define BPF_MSH 0xa0
#define BPF_MUL 0x20
#define BPF_RSH 0x70
#define BPF_MOD 0x90
#define BPF_JA 0x00
#define BPF_JEQ 0x10
#define BPF_K 0x00
#define BPF_A 0x10
#define SKF_NET_OFF (-0x100000)
#define BPF_STMT(code, k) { (unsigned short)(code), 0, 0, k }
#define BPF_JUMP(code, k, jt, jf) { (unsigned short)(code), jt, jf, k }
#endif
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

/* Listener groups, for std.http's workers (ADR 0048, amended for 0.2.3).
 * fastc_net_group_want(n) before a listen asks for n sockets instead of
 * one. On Linux they share the port with SO_REUSEPORT, so each worker has
 * its own accept queue, and a classic BPF program picks the socket for
 * each connection from these n only: another process of the same user
 * that joins the group by setting SO_REUSEPORT itself is never handed a
 * connection. Where that isn't available the group is one ordinary socket
 * the workers share, and listen gives the same as without a group. The
 * parent holds every socket until fastc_net_group_end, so the port stays
 * taken while workers restart. */
#define FASTC_NET_GROUP_MAX 1024
static int fastc_net_group_wanted __attribute__((unused));
static int fastc_net_group_fds[FASTC_NET_GROUP_MAX] __attribute__((unused));
static int fastc_net_group_n __attribute__((unused));

static inline __attribute__((unused)) void fastc_net_group_want(int n) {
    fastc_net_group_wanted = n < 1 ? 1 : n > FASTC_NET_GROUP_MAX ? FASTC_NET_GROUP_MAX : n;
}

/* One listening socket of a group: SO_REUSEPORT as well, when `reuse`. */
static inline __attribute__((unused)) int fastc_net_bind_listen(const struct sockaddr_storage *sa, socklen_t len, bool reuse) {
    int fd = fastc_net_socket(sa->ss_family);
    if (fd < 0) return -1;
    int one = 1;
    if (setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) < 0
#ifdef SO_REUSEPORT
        || (reuse && setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one) < 0)
#endif
        || bind(fd, (const struct sockaddr *)sa, len) < 0
        || listen(fd, 1024) < 0
        || fastc_net_nonblocking(fd) < 0) {
        fastc_net_fail();
        close(fd);
        return -1;
    }
    return fd;
}

/* Counts the groups made, so std.http can tell whether the group held
 * is the one a listener was given: 0 while none is held. */
static int fastc_net_group_made __attribute__((unused));
static inline __attribute__((unused)) int fastc_net_group_held(void) {
    return fastc_net_group_n > 1 ? fastc_net_group_made : 0;
}

static inline __attribute__((unused)) void fastc_net_group_close(void) {
    for (int i = 1; i < fastc_net_group_n; i++) close(fastc_net_group_fds[i]);
    fastc_net_group_n = 0;
}

#if defined(__linux__) && defined(SO_ATTACH_REUSEPORT_CBPF)
/* Binds `n` sockets to the address and steers each connection to one of
 * them by a hash of the client's port; the first socket, or -1 (errno
 * kept) when the group can't be made. */
static inline __attribute__((unused)) int fastc_net_group_listen(struct sockaddr_storage *sa, socklen_t len, int n) {
    /* A bind without SO_REUSEPORT fails if anything else holds the port,
     * a group included, so a second copy of the server fails with
     * AddressInUse instead of joining this one. With port 0, the probe's
     * port is the group's. */
    int probe = fastc_net_socket(sa->ss_family);
    if (probe < 0) return -1;
    int one = 1;
    socklen_t got = len;
    if (setsockopt(probe, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) < 0
        || bind(probe, (const struct sockaddr *)sa, len) < 0
        || getsockname(probe, (struct sockaddr *)sa, &got) < 0) {
        fastc_net_fail();
        close(probe);
        return -1;
    }
    close(probe);
    for (int i = 0; i < n; i++) {
        int fd = fastc_net_bind_listen(sa, len, true);
        if (fd < 0) goto fail;
        fastc_net_group_fds[fastc_net_group_n++] = fd;
    }
    struct sock_filter code[] = {
        BPF_STMT(BPF_LD | BPF_B | BPF_ABS, (uint32_t)SKF_NET_OFF),          /* IP version */
        BPF_STMT(BPF_ALU | BPF_RSH | BPF_K, 4),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 6, 0, 2),
        BPF_STMT(BPF_LD | BPF_H | BPF_ABS, (uint32_t)(SKF_NET_OFF + 40)),   /* IPv6: the TCP source port */
        BPF_STMT(BPF_JMP | BPF_JA, 2),
        BPF_STMT(BPF_LDX | BPF_B | BPF_MSH, (uint32_t)SKF_NET_OFF),         /* IPv4: its header's length */
        BPF_STMT(BPF_LD | BPF_H | BPF_IND, (uint32_t)SKF_NET_OFF),          /* then the TCP source port */
        BPF_STMT(BPF_ALU | BPF_MUL | BPF_K, 2654435761u),                    /* spread consecutive ports */
        BPF_STMT(BPF_ALU | BPF_RSH | BPF_K, 16),
        BPF_STMT(BPF_ALU | BPF_MOD | BPF_K, (uint32_t)n),                    /* always one of the n */
        BPF_STMT(BPF_RET | BPF_A, 0),
    };
    struct sock_fprog prog = { .len = sizeof code / sizeof code[0], .filter = code };
    if (setsockopt(fastc_net_group_fds[0], SOL_SOCKET, SO_ATTACH_REUSEPORT_CBPF, &prog, sizeof prog) < 0) goto fail;
    fastc_net_group_made++;
    return fastc_net_group_fds[0];
fail:
    fastc_net_fail();
    for (int i = 0; i < fastc_net_group_n; i++) close(fastc_net_group_fds[i]);
    fastc_net_group_n = 0;
    return -1;
}
#endif

/* In worker `slot` of a group, makes the group's first socket, the
 * listener the parent gave the worker, this worker's own socket. 1 when
 * each worker has its own, 0 when they share one. */
static inline __attribute__((unused)) int fastc_net_group_join(int slot) {
    if (fastc_net_group_n <= 1) return 0;
    int fd = fastc_net_group_fds[0];
    int mine = fastc_net_group_fds[slot % fastc_net_group_n];
    if (mine != fd && dup2(mine, fd) < 0) return 0;
    /* The other sockets stay open in the parent; this worker doesn't
     * need its copies. dup2 cleared close-on-exec on `fd`. */
    for (int i = 1; i < fastc_net_group_n; i++) close(fastc_net_group_fds[i]);
    fastc_net_group_n = 0;
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    return 1;
}

static inline __attribute__((unused)) int fastc_net_listen(const char *address, int port) {
    struct sockaddr_storage sa;
    socklen_t len = fastc_net_address(address, port, &sa);
    if (!len) return -1;
    int n = fastc_net_group_wanted;
    fastc_net_group_wanted = 0;
    fastc_net_group_close();
#if defined(__linux__) && defined(SO_ATTACH_REUSEPORT_CBPF)
    if (n > 1) {
        int fd = fastc_net_group_listen(&sa, len, n);
        if (fd >= 0 || fastc_net_err == EADDRINUSE || fastc_net_err == EACCES || fastc_net_err == EADDRNOTAVAIL) return fd;
        /* No group here (an old kernel, or a filter refused): share one. */
    }
#else
    (void)n;
#endif
    /* SO_REUSEADDR only, so a restarted server can bind while old
     * connections linger in TIME_WAIT. Never SO_REUSEPORT alone: any other
     * process of the same user could then bind this port too and be
     * handed a share of its connections, silently. */
    return fastc_net_bind_listen(&sa, len, false);
}

static inline __attribute__((unused)) int fastc_net_port(int fd) {
    struct sockaddr_storage sa;
    socklen_t len = sizeof sa;
    if (getsockname(fd, (struct sockaddr *)&sa, &len) < 0) return fastc_net_fail();
    return ntohs(sa.ss_family == AF_INET6 ? ((struct sockaddr_in6 *)&sa)->sin6_port
                                          : ((struct sockaddr_in *)&sa)->sin_port);
}

/* A waiting connection, non-blocking; -1 with error 0 when none waits.
 * On Linux accept4 makes it non-blocking and close-on-exec in the same
 * call; elsewhere that takes three fcntl calls per connection. glibc and
 * musl declare accept4 only for _GNU_SOURCE, which the generated C
 * doesn't define, so it is declared here; the C library has it either way. */
#ifdef __linux__
extern int accept4(int, struct sockaddr *, socklen_t *, int);
#endif
/* A descriptor held back for accept: when the process has none left
 * (EMFILE), it is closed so the waiting connection can be accepted and
 * closed at once, then taken again. Otherwise the listener would stay
 * readable with nothing able to accept, and a level-triggered wait would
 * report it in a loop until a connection ended. */
static int fastc_net_reserve = -1;

static inline __attribute__((unused)) void fastc_net_shed(int fd) {
    int saved = errno;
    close(fastc_net_reserve);
    fastc_net_reserve = -1;
    int c = accept(fd, NULL, NULL);
    if (c >= 0) close(c);
    fastc_net_reserve = open("/dev/null", O_RDONLY | O_CLOEXEC);
    errno = saved;
}

/* The socket the last successful accept gave, or -1: std.http reads it
 * right after `accept`, to answer that connection if the process panics
 * (ADR 0121). Written and read by the one thread running Fastc code. */
static int fastc_net_accepted __attribute__((unused)) = -1;

static inline __attribute__((unused)) int fastc_net_last_accepted(void) {
    return fastc_net_accepted;
}

static inline __attribute__((unused)) int fastc_net_accept(int fd) {
    if (fastc_net_reserve < 0) fastc_net_reserve = open("/dev/null", O_RDONLY | O_CLOEXEC);
    fastc_net_accepted = -1;
    for (;;) {
#ifdef __linux__
        int c = accept4(fd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
        if (c >= 0) return fastc_net_accepted = c;
#else
        int c = accept(fd, NULL, NULL);
        if (c >= 0) {
#ifdef __APPLE__
            int one = 1;
            if (setsockopt(c, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one) < 0) goto fail;
#endif
            if (fcntl(c, F_SETFD, FD_CLOEXEC) < 0 || fastc_net_nonblocking(c) < 0) goto fail;
            return fastc_net_accepted = c;
        fail:
            fastc_net_fail();
            close(c);
            return -1;
        }
#endif
        if (errno == EINTR || errno == ECONNABORTED) continue;
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            fastc_net_err = 0;
            return -1;
        }
        if ((errno == EMFILE || errno == ENFILE) && fastc_net_reserve >= 0) fastc_net_shed(fd);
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

/* A parked HTTP request already has a registered socket. When later
 * input arrives, keep the unread bytes in TCP and watch only for a
 * disconnect. This worker arms the hint for the immediately following
 * watch of the same positive token. Ordinary read:false is unchanged.
 * kqueue keeps the original buffered read path. */
#ifndef __APPLE__
static _Thread_local int64_t fastc_net_defer_token;
#endif

static inline __attribute__((unused)) bool fastc_net_defer_next_read(int64_t token) {
#ifdef __APPLE__
    (void)token;
    return false;
#else
    fastc_net_defer_token = token > 0 ? token : 0;
    return fastc_net_defer_token != 0;
#endif
}

/* Watches `fd` for reading when `read` is set, and for writing when
 * `write` is; a second call replaces the first. Polling is level-triggered,
 * so a socket its owner has stopped reading is watched without `read`, or
 * every wait would report it again; that drops the peer's half-close too,
 * which is read as end of input once reading resumes. A full hangup or an
 * error is always reported. The
 * first call for a socket, once per connection, is the common one, so
 * epoll is asked to add before it is asked to change. */
static inline __attribute__((unused)) int fastc_net_watch(int poller, int fd, int64_t token, bool write, bool read) {
#ifdef __APPLE__
    struct kevent ch[2];
    EV_SET(&ch[0], fd, EVFILT_READ, read ? EV_ADD : EV_DELETE, 0, 0, (void *)(intptr_t)token);
    EV_SET(&ch[1], fd, EVFILT_WRITE, write ? EV_ADD : EV_DELETE, 0, 0, (void *)(intptr_t)token);
    if (kevent(poller, ch, 1, NULL, 0, NULL) < 0 && !(errno == ENOENT && !read)) return fastc_net_fail();
    if (kevent(poller, &ch[1], 1, NULL, 0, NULL) < 0 && !(errno == ENOENT && !write)) return fastc_net_fail();
    return 0;
#else
    if (fastc_net_defer_token) {
        int64_t deferred = fastc_net_defer_token;
        fastc_net_defer_token = 0;
        if (token == deferred && !read && !write) {
            struct epoll_event only = { .events = EPOLLRDHUP, .data.u64 = (uint64_t)token };
            if (epoll_ctl(poller, EPOLL_CTL_MOD, fd, &only) < 0) return fastc_net_fail();
            return 0;
        }
    }
    struct epoll_event ev = { .events = (read ? EPOLLIN | EPOLLRDHUP : 0u) | (write ? EPOLLOUT : 0u), .data.u64 = (uint64_t)token };
    if (epoll_ctl(poller, EPOLL_CTL_ADD, fd, &ev) == 0) return 0;
    if (errno == EEXIST && epoll_ctl(poller, EPOLL_CTL_MOD, fd, &ev) == 0) return 0;
    return fastc_net_fail();
#endif
}

/* Watches a listener for reading. On Linux the watch is exclusive, so a
 * connection wakes one of the worker processes sharing the listener, not
 * all of them. */
static inline __attribute__((unused)) int fastc_net_watch_listener(int poller, int fd, int64_t token) {
#ifdef __APPLE__
    return fastc_net_watch(poller, fd, token, false, true);
#else
    struct epoll_event ev = { .events = EPOLLIN | EPOLLEXCLUSIVE, .data.u64 = (uint64_t)token };
    if (epoll_ctl(poller, EPOLL_CTL_ADD, fd, &ev) == 0) return 0;
    /* Watched already: an exclusive watch can't be changed, only replaced. */
    if (errno == EEXIST && epoll_ctl(poller, EPOLL_CTL_DEL, fd, NULL) == 0
        && epoll_ctl(poller, EPOLL_CTL_ADD, fd, &ev) == 0) return 0;
    return fastc_net_fail();
#endif
}

/* A finer bound, in microseconds, for the next wait only: std.http sets
 * it from its earliest task timer (ADR 0107 C2), so a waiting handler is
 * woken when it is due rather than up to a millisecond late. -1 is none;
 * it never lengthens a wait. Not part of std.net's API.
 * Each worker consumes its own bound once, including all retries. */
static _Thread_local int64_t fastc_net_wait_bound_us = -1;

static inline __attribute__((unused)) void fastc_net_bound_next_wait(int64_t us) {
    fastc_net_wait_bound_us = us;
}

/* One worker can ask for a shorter readiness batch when it also has
 * parked handlers. Let the kernel rotate the rest of its ready list.
 * This thread's next wait consumes the hint even on an empty poll or
 * an error. Signal retries and fallback keep the same local limit. */
static _Thread_local int fastc_net_batch = FASTC_NET_MAX_EVENTS;

static inline __attribute__((unused)) void fastc_net_bound_next_batch(int64_t limit) {
    fastc_net_batch = limit > 0 && limit <= FASTC_NET_MAX_EVENTS
        ? (int)limit : FASTC_NET_MAX_EVENTS;
}

/* Waits for events, at most FASTC_NET_MAX_EVENTS, keeping them for
 * fastc_net_event_token and fastc_net_event_flags: 1 readable,
 * 2 writable, 4 hung up. Returns how many there are. */
static inline __attribute__((unused)) int fastc_net_wait(int poller, int timeout_ms) {
    int n;
    const int batch = fastc_net_batch;
    fastc_net_batch = FASTC_NET_MAX_EVENTS;
    int64_t bound = fastc_net_wait_bound_us;
    fastc_net_wait_bound_us = -1;
    /* The public millisecond timeout fits i32. Clamp the private hint
     * before converting so the nanosecond budget and ceil both fit. */
    const int64_t max_us = (int64_t)INT32_MAX * 1000;
    if (bound > max_us) bound = max_us;
    if (timeout_ms >= 0 && bound >= (int64_t)timeout_ms * 1000) bound = -1;
    const int64_t budget = bound >= 0 ? bound * 1000 :
        (timeout_ms < 0 ? -1 : (int64_t)timeout_ms * 1000000);
    int64_t left = budget;
    struct timespec start = {0, 0};
    /* No clock reads for nonblocking polls or indefinite waits. */
    if (budget > 0 && clock_gettime(CLOCK_MONOTONIC, &start) < 0) return fastc_net_fail();
#ifdef __APPLE__
    struct kevent evs[FASTC_NET_MAX_EVENTS];
#else
    struct epoll_event evs[FASTC_NET_MAX_EVENTS];
#ifdef SYS_epoll_pwait2
    /* A worker remembers when its kernel lacks epoll_pwait2, or a seccomp
       or LSM policy (a container's default profile) refuses it. */
    static _Thread_local bool fine = true;
#endif
#endif
    for (;;) {
#ifdef __APPLE__
        struct timespec ts = { (time_t)(left / 1000000000), (long)(left % 1000000000) };
        n = kevent(poller, NULL, 0, evs, batch, left < 0 ? NULL : &ts);
#else
#ifdef SYS_epoll_pwait2
        if (bound >= 0 && fine) {
            struct timespec ts = { (time_t)(left / 1000000000), (long)(left % 1000000000) };
            n = (int)syscall(SYS_epoll_pwait2, poller, evs, batch, &ts, NULL, 0);
        } else
#endif
        {
            int ms = left < 0 ? -1 : (int)((left + 999999) / 1000000);
            n = epoll_wait(poller, evs, batch, ms);
        }
#endif
        if (n >= 0) break;
#if !defined(__APPLE__) && defined(SYS_epoll_pwait2)
        if (bound >= 0 && fine && (errno == ENOSYS || errno == EPERM || errno == EACCES)) {
            fine = false;
        } else
#endif
        if (errno != EINTR) return fastc_net_fail();
        if (budget <= 0) continue;
        struct timespec now;
        if (clock_gettime(CLOCK_MONOTONIC, &now) < 0) return fastc_net_fail();
        /* Recompute from the original start, even after a rounded-up
         * millisecond fallback. Bound the seconds before multiplying. */
        int64_t seconds = (int64_t)now.tv_sec - (int64_t)start.tv_sec;
        if (seconds > budget / 1000000000 + 1) return 0;
        int64_t elapsed = seconds * 1000000000 + now.tv_nsec - start.tv_nsec;
        if (elapsed >= budget) return 0;
        left = budget - elapsed;
    }
#ifdef __APPLE__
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
