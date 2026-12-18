/* C2b: Linux readiness adapter for the isolated lifecycle engine.
 * One owner thread. The caller owns each nonblocking descriptor and must
 * not close, dup over, or change it until registration is retired.
 * No callback, allocation, or descriptor ownership transfer on a wait.
 * Use this adapter (not raw lifecycle wake/cancel) for registered tasks.
 * A failed DEL is fatal to the poller: the worker must stop dispatching
 * and tear down; it must not reuse a possibly still-registered slot.
 */
#ifndef FASTC_TASK_EPOLL_H
#define FASTC_TASK_EPOLL_H
#include "task_lifecycle.h"
#include <errno.h>
#include <limits.h>
#include <sys/epoll.h>
#include <unistd.h>

typedef struct {
    int fd;
    uint64_t serial; /* retained on retirement; never wraps */
    FcWaitId wait;
    uint64_t watch_generation; /* disconnect watch, independent of a sleep */
    uint32_t events; /* last delivered readiness, including ERR/HUP */
} FcPollSlot;

typedef struct {
    FcLife *life;
    FcPollSlot *slots;
    int fd;
    unsigned shift;
    uint64_t mask;
    size_t active;
    bool poisoned;
    bool clock_seen;
    int64_t last_clock;
} FcPoller;

/* A packed kernel token is slot index plus per-slot registration serial.
 * Limit the slot bits to 20, leaving at least 44 serial bits per slot.
 * Never reset serials while an epoll instance can deliver old events. */
static inline int fc_poll_init(FcPoller *p, FcLife *life, FcPollSlot *slots) {
    if (!life || !life->capacity || life->capacity > (UINT64_C(1) << 20) || !slots) {
        errno = EINVAL;
        return -1;
    }
    unsigned shift = 0;
    while ((UINT64_C(1) << shift) < life->capacity) ++shift;
    int fd = epoll_create1(EPOLL_CLOEXEC);
    if (fd < 0) return -1;
    *p = (FcPoller){ .life = life, .slots = slots, .fd = fd, .shift = shift,
                     .mask = (UINT64_C(1) << shift) - 1 };
    for (size_t i = 0; i < life->capacity; ++i)
        slots[i] = (FcPollSlot){ .fd = -1 };
    return 0;
}

static inline int fc_poll_ctl(int epfd, int op, int fd, struct epoll_event *ev) {
    int rc;
    do { rc = epoll_ctl(epfd, op, fd, ev); } while (rc < 0 && errno == EINTR);
    return rc;
}

static inline uint64_t fc_poll_token(const FcPoller *p, size_t slot) {
    return (p->slots[slot].serial << p->shift) | (uint64_t)slot;
}

/* Share the same serial space for ordinary waits and disconnect watches.
 * Request RDHUP only on reads. A client can stop sending while it still
 * wants a response. A write-only wait would spin on that half-close. */
static inline int fc_poll_register(FcPoller *p, FcTaskId id, int fd, uint32_t interest,
                                   bool watch) {
    if (p->fd < 0 || p->poisoned || fd < 0 || !fc_life_valid(p->life, id) ||
        p->life->slots[id.slot].cancelled ||
        (watch ? (interest || (p->life->slots[id.slot].state != FC_LIFE_TIMER &&
                               p->life->slots[id.slot].state != FC_LIFE_READY))
               : (!interest || (interest & ~(uint32_t)(EPOLLIN | EPOLLOUT)) ||
                  !fc_life_running(p->life, id)))) {
        errno = EINVAL;
        return -1;
    }
    FcPollSlot *slot = &p->slots[id.slot];
    if (slot->fd != -1) { errno = EBUSY; return -1; }
    if (slot->serial == (UINT64_MAX >> p->shift) ||
        (!watch && p->life->sequence == UINT64_MAX)) { errno = EOVERFLOW; return -1; }
    uint64_t serial = slot->serial + 1;
    struct epoll_event ev = {
        .events = interest | EPOLLONESHOT | ((interest & EPOLLIN) ? EPOLLRDHUP : 0),
        .data.u64 = (serial << p->shift) | (uint64_t)id.slot
    };
    if (fc_poll_ctl(p->fd, EPOLL_CTL_ADD, fd, &ev) < 0) return -1;
    *slot = (FcPollSlot){ .fd = fd, .serial = serial };
    if (watch) slot->watch_generation = id.generation;
    else fc_life_require(fc_life_wait(p->life, id, &slot->wait));
    ++p->active;
    return 0;
}

/* Transactional ADD. On failure the dispatch is still running. */
static inline int fc_poll_arm(FcPoller *p, FcTaskId id, int fd, uint32_t interest) {
    return fc_poll_register(p, id, fd, interest, false);
}

/* ERR/HUP only. The original wait or ready ticket remains authoritative.
 * Retire the watch before resuming the task, even if its timer won. */
static inline int fc_poll_watch_close(FcPoller *p, FcTaskId id, int fd) {
    return fc_poll_register(p, id, fd, 0, true);
}

static inline int fc_poll_retire(FcPoller *p, size_t i) {
    FcPollSlot *slot = &p->slots[i];
    if (fc_poll_ctl(p->fd, EPOLL_CTL_DEL, slot->fd, NULL) < 0) {
        p->poisoned = true;
        return -1;
    }
    slot->fd = -1;
    slot->watch_generation = 0;
    --p->active;
    return 0;
}

static inline int fc_poll_cancel(FcPoller *p, FcTaskId id);

/* Also used by deterministic stale-event tests. Retire before enqueue;
 * never let a new dispatch inherit a live registration. */
static inline int fc_poll_deliver(FcPoller *p, uint64_t token, uint32_t events) {
    if (p->fd < 0 || p->poisoned) { errno = EIO; return -1; }
    size_t i = (size_t)(token & p->mask);
    if (i >= p->life->capacity) return 0;
    FcPollSlot *slot = &p->slots[i];
    if (slot->fd < 0 || fc_poll_token(p, i) != token) return 0;
    uint64_t watch = slot->watch_generation;
    if (watch && !(events & (EPOLLHUP | EPOLLERR))) return 0;
    if (fc_poll_retire(p, i) < 0) return -1;
    slot->events = events;
    if (watch) return fc_poll_cancel(p, (FcTaskId){i, watch});
    fc_life_require(fc_life_wake(p->life, slot->wait));
    return 1;
}

/* Retire each registration before its task is marked runnable. A failed
 * retirement poisons the poller and stops the entire cancellation walk. */
static inline bool fc_poll_before_cancel(void *context, FcTaskId id) {
    FcPoller *p = context;
    FcPollSlot *slot = &p->slots[id.slot];
    if (slot->fd >= 0) {
        if (fc_poll_retire(p, id.slot) < 0) return false;
        slot->events = 0;
    }
    return true;
}

/* Cancel an entire structured subtree. Joining parents remain blocked
 * until their children have acknowledged cleanup. Stale identities
 * are rejected before touching any descriptor. */
static inline int fc_poll_cancel(FcPoller *p, FcTaskId id) {
    if (p->fd < 0 || p->poisoned) { errno = EIO; return -1; }
    if (!fc_life_valid(p->life, id)) return 0;
    if (!fc_life_cancel_tree(p->life, id, fc_poll_before_cancel, p)) return -1;
    return 1;
}

/* Caller chooses a timeout from the monotonic timer heap. EINTR is
 * returned to the caller, which must recompute its absolute deadline.
 * A batch is bounded by caller-provided event storage. Return delivered
 * count, not raw epoll count (stale events are ignored). */
static inline int fc_poll_collect(FcPoller *p, struct epoll_event *events,
                                  int capacity, int timeout_ms) {
    if (p->fd < 0 || p->poisoned || !events || capacity <= 0 || timeout_ms < -1) {
        errno = EINVAL;
        return -1;
    }
    int n = epoll_wait(p->fd, events, capacity, timeout_ms);
    if (n < 0) return -1;
    int delivered = 0;
    for (int j = 0; j < n; ++j) {
        int rc = fc_poll_deliver(p, events[j].data.u64, events[j].events);
        if (rc < 0) return -1;
        delivered += rc;
    }
    return delivered;
}

/* Normal close requires no registrations. A poisoned instance can only
 * be destroyed with the worker (the caller still owns all socket fds).
 * Do not retry close on Linux, even on EINTR: the fd may be recycled. */
static inline int fc_poll_close(FcPoller *p) {
    if (p->fd < 0) { errno = EINVAL; return -1; }
    if (p->active && !p->poisoned) { errno = EBUSY; return -1; }
    int fd = p->fd;
    p->fd = -1;
    return close(fd);
}
#endif
