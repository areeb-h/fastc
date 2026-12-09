/* Linux-only research transport. No HTTP interpretation or public listener. */
#define _GNU_SOURCE
#include <sys/socket.h>
#include <netinet/in.h>
#include <poll.h>
#include <unistd.h>
#include <errno.h>
#include <stdint.h>
#include <stddef.h>
#include <time.h>
#include <limits.h>

int64_t fc_net_now_ms(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return -1;
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}

/* Returns fd or -1 with errno. Caller owns successful descriptors. */
int fc_net_listen(unsigned port) {
    if (port > 65535) { errno = EINVAL; return -1; }
    int fd = socket(AF_INET, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (fd < 0) return -1;
    struct sockaddr_in addr = {0};
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = htons((uint16_t)port);
    if (bind(fd, (struct sockaddr *)&addr, sizeof addr) < 0 ||
        listen(fd, 64) < 0) {
        int saved = errno;
        close(fd);
        errno = saved;
        return -1;
    }
    return fd;
}

static int wait_ready(int fd, short events, int64_t deadline) {
    for (;;) {
        int64_t now = fc_net_now_ms();
        if (now < 0) return -1;
        if (deadline <= now) { errno = ETIMEDOUT; return -1; }
        int64_t remaining = deadline - now;
        struct pollfd p = { .fd = fd, .events = events };
        int rc = poll(&p, 1, remaining > INT_MAX ? INT_MAX : (int)remaining);
        if (rc < 0 && errno == EINTR) continue;
        if (rc < 0) return -1;
        if (rc == 0) continue;
        if (p.revents & POLLNVAL) { errno = EBADF; return -1; }
        if (p.revents & (events | POLLERR | POLLHUP)) return 0;
    }
}

int fc_net_accept(int listener, int64_t deadline) {
    if (listener < 0) { errno = EBADF; return -1; }
    for (;;) {
        if (wait_ready(listener, POLLIN, deadline) < 0) return -1;
        int fd = accept4(listener, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
        if (fd >= 0) return fd;
        if (errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK) return -1;
    }
}

/* Read at most cap bytes; 0 means EOF. No hidden allocation. */
ssize_t fc_net_read(int fd, void *buf, size_t cap, int64_t deadline) {
    if (fd < 0 || !buf || cap == 0 || cap > 1048576) {
        errno = EINVAL; return -1;
    }
    for (;;) {
        if (wait_ready(fd, POLLIN, deadline) < 0) return -1;
        ssize_t n = recv(fd, buf, cap, MSG_DONTWAIT);
        if (n >= 0) return n;
        if (errno != EINTR && errno != EAGAIN && errno != EWOULDBLOCK) return -1;
    }
}

/* On failure some bytes may already have been sent: close, never retry
 * the whole message. Deadline is shared across every partial write. */
int fc_net_write_all(int fd, const void *buf, size_t len, int64_t deadline) {
    if (fd < 0 || (!buf && len) || len > 1048576) {
        errno = EINVAL; return -1;
    }
    const unsigned char *p = buf;
    while (len) {
        if (wait_ready(fd, POLLOUT, deadline) < 0) return -1;
        ssize_t n = send(fd, p, len, MSG_DONTWAIT | MSG_NOSIGNAL);
        if (n < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == EWOULDBLOCK) continue;
            return -1;
        }
        if (n == 0) { errno = EIO; return -1; }
        p += (size_t)n;
        len -= (size_t)n;
    }
    return 0;
}

/* Linux close must not be retried after EINTR. */
void fc_net_close(int fd) { if (fd >= 0) (void)close(fd); }
