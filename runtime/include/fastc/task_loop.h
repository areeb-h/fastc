/* C2b: deterministic scheduler poll turns over the Linux adapter.
 * A turn makes timers and socket readiness runnable; it never invokes
 * frame code. The owner dispatches one ready frame between turns.
 * No production scheduler or request deadline semantics are enabled here.
 */
#ifndef FASTC_TASK_LOOP_H
#define FASTC_TASK_LOOP_H
#include "task_epoll.h"

typedef bool (*FcLoopClock)(void *context, int64_t *now);

typedef enum {
    FC_TURN_ERROR = -1,
    FC_TURN_IDLE,       /* no live task */
    FC_TURN_READY,      /* at least one ready dispatch */
    FC_TURN_WAITING,    /* no ready dispatch; poll can make progress */
    FC_TURN_STALLED,    /* live but no ready/timer/poller work */
    FC_TURN_INTERRUPTED /* recompute deadline next turn */
} FcTurn;

/* Ceil nanoseconds to milliseconds, without signed subtraction or
 * addition overflow. Cap at INT_MAX; long waits are revisited later.
 * An already due timer forces a nonblocking poll. */
static inline int fc_loop_timeout_ms(int64_t now, int64_t due) {
    if (due <= now) return 0;
    uint64_t ns = (uint64_t)due - (uint64_t)now;
    uint64_t ms = ns / UINT64_C(1000000) + (ns % UINT64_C(1000000) != 0);
    return ms > INT_MAX ? INT_MAX : (int)ms;
}

static inline bool fc_loop_read_clock(FcPoller *p, FcLoopClock clock,
                                       void *context, int64_t *now) {
    if (!clock(context, now) || (p->clock_seen && *now < p->last_clock)) {
        p->poisoned = true;
        errno = EIO;
        return false;
    }
    p->clock_seen = true;
    p->last_clock = *now;
    return true;
}

static inline void fc_loop_expire(FcLife *life, int64_t now) {
    while (fc_life_expire_one(life, now)) {}
}

/* The callback supplies monotonic nanoseconds. A backwards observation
 * is a contract failure; the worker must not continue dispatching.
 * Timers due before the poll are enqueued first; readiness returned by
 * epoll is enqueued next; newly expired timers follow. No ordering of
 * simultaneous kernel events is promised. Do not dispatch on ERROR.
 *
 * If runnable work exists, poll nonblocking before dispatch so a busy
 * FIFO cannot indefinitely starve sockets or timers. If no runnable work
 * exists, sleep until the earliest timer or an fd becomes ready. An EINTR
 * is returned without retrying a stale relative timeout.
 */
static inline FcTurn fc_loop_turn(FcPoller *p, FcLoopClock clock, void *context,
                                    struct epoll_event *events, int capacity) {
    if (!p || p->fd < 0 || p->poisoned || !clock || !events || capacity <= 0 ||
        p->life->running != SIZE_MAX) {
        errno = EINVAL;
        return FC_TURN_ERROR;
    }
    FcLife *life = p->life;
    if (!life->live) return FC_TURN_IDLE;
    int64_t before, after, due;
    if (!fc_loop_read_clock(p, clock, context, &before)) return FC_TURN_ERROR;
    if (life->indexed_deadlines &&
        !fc_life_expire_deadlines(life,before,fc_poll_before_cancel,p)) {
        p->poisoned=true;
        return FC_TURN_ERROR;
    }
    fc_loop_expire(life, before);
    bool timer = fc_timers_next(&life->timers, &due);
    int64_t deadline;
    if (life->indexed_deadlines && fc_timers_next(&life->deadlines,&deadline)) {
        if (!timer || deadline < due) due=deadline;
        timer=true;
    }
    if (!life->ready.len && !timer && !p->active) return FC_TURN_STALLED;
    if (life->ready.len && !p->active) return FC_TURN_READY;
    int timeout = life->ready.len ? 0 : timer ? fc_loop_timeout_ms(before, due) : -1;
    int rc = fc_poll_collect(p, events, capacity, timeout);
    if (rc < 0) {
        if (errno == EINTR && !p->poisoned) return FC_TURN_INTERRUPTED;
        p->poisoned = true;
        return FC_TURN_ERROR;
    }
    if (!fc_loop_read_clock(p, clock, context, &after)) return FC_TURN_ERROR;
    if (life->indexed_deadlines &&
        !fc_life_expire_deadlines(life,after,fc_poll_before_cancel,p)) {
        p->poisoned=true;
        return FC_TURN_ERROR;
    }
    fc_loop_expire(life, after);
    return life->ready.len ? FC_TURN_READY : FC_TURN_WAITING;
}
#endif
