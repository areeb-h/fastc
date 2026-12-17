/* Internal Linux single-worker adapter. One listener occupies one control
 * slot and, if enabled, one lane. It has no generated frame. All sockets
 * share the lifecycle's FIFO, timer heaps and epoll instance.
 *
 * Zero-initialize the listener and bindings. The caller owns the listening
 * socket and preallocates one binding per lifecycle slot.
 * Reset per-request arguments after completion and before the next turn.
 * The listener's own binding is unused. The worker
 * owns every accepted fd through its single close. No persistent HTTP
 * connections. Only call stop and turn between dispatches on this worker.
 */
#ifndef FASTC_TASK_HTTP_LISTENER_H
#define FASTC_TASK_HTTP_LISTENER_H
#include "task_http_exchange.h"
#include <fcntl.h>

typedef struct {
    FcHttpExchange exchange;
    void *input, *args; /* stable, separate per slot, outlive all requests */
} FcHttpBinding;

typedef struct {
    int fd;
    int (*accept_one)(int); /* std.net fastc_net_accept */
    int (*accept_error)(void); /* zero for would-block */
    FcHttpHandler handler;
    int64_t timeout_ns;
    size_t input_cap, reply_cap, frame_limit, max_in_flight;
    FcHttpBinding *bindings;
    size_t count;
} FcHttpListenConfig;

typedef struct {
    FcHttpListenConfig config;
    FcHttpAdmission gate;
    FcPoller *poll;
    FcTaskId id;
    FcTaskBudget budget;
    FcPermitBudget lane;
    bool accepting;
} FcHttpListener;

typedef struct {
    bool offered;
    FcHttpOffer offer; /* valid only if offered */
    FcHttpExchange *completed; /* inspect before the next turn */
    int accept_error, close_error;
} FcHttpEvent;

static inline void fc_http_listener_dispose(void *ptr) {
    FcHttpListener *l = ptr;
    l->accepting = false;
}

/* Start on an empty worker. No request can be blocked permanently by the
 * listener consuming its last lane, slot or byte. No callbacks on failure. */
static inline bool fc_http_listen(FcHttpListener *l, FcPoller *p, FcHttpListenConfig c) {
    FcTaskCost cost;
    if (!l || l->accepting || l->gate.active || !p || p->poisoned || p->fd < 0 ||
        !p->life || p->life->live || p->active || !p->life->indexed_deadlines ||
        p->life->worker.limit.tasks < 2 || (p->life->limited_lanes && p->life->lanes.limit < 2) ||
        !c.bindings || c.count != p->life->capacity || !c.max_in_flight ||
        c.timeout_ns <= 0 || !c.input_cap || c.input_cap > INT64_MAX || !c.reply_cap ||
        !c.accept_one || !c.accept_error || !c.handler.scan || !c.handler.start ||
        !c.handler.step || !c.handler.finish || !fc_http_chain_cost(&c.handler, &cost) ||
        cost.bytes > c.frame_limit || cost.bytes > p->life->worker.limit.bytes) {
        errno = EINVAL;
        return false;
    }
    int flags = fcntl(c.fd, F_GETFL);
    if (flags < 0) return false;
    int listening = 0;
    socklen_t len = sizeof listening;
    if (getsockopt(c.fd, SOL_SOCKET, SO_ACCEPTCONN, &listening, &len) < 0) return false;
    if (!(flags & O_NONBLOCK) || !listening) { errno = EINVAL; return false; }
    for (size_t i = 0; i < c.count; ++i) {
        FcHttpBinding *b = &c.bindings[i];
        if ((i != p->life->free_head && !b->input) ||
            b->exchange.request.owner || b->exchange.request.task.active) {
            errno = EINVAL;
            return false;
        }
    }
    *l = (FcHttpListener){ .config=c, .gate.limit=c.max_in_flight, .poll=p,
                            .budget.limit={1, 0}, .lane.limit=1 };
    if (fc_life_admit_lanes(p->life, &l->budget, &l->lane, l->budget.limit,
            l, fc_http_listener_dispose, &l->id) != FC_ADMIT_OK) {
        errno = EOVERFLOW;
        return false;
    }
    l->accepting = true;
    return true;
}

/* First stop admission. A later forced stop can also unwind outstanding
 * requests. Drive turns until IDLE before releasing the binding array. */
static inline bool fc_http_stop(FcHttpListener *l, bool cancel_requests) {
    if (!l || !l->poll || l->poll->life->running != SIZE_MAX) return false;
    if (l->accepting && fc_poll_cancel(l->poll, l->id) != 1) return false;
    if (cancel_requests) {
        for (size_t i = 0; i < l->config.count; ++i) {
            FcHttpRequest *r = &l->config.bindings[i].exchange.request;
            if (r->owner == &l->gate && fc_poll_cancel(l->poll, r->id) != 1) return false;
        }
    }
    return true;
}

/* Linux close consumes the fd even on EINTR. Report and never retry. */
static inline void fc_http_close_client(int fd, FcHttpEvent *event) {
    if (close(fd) < 0) event->close_error = errno;
}

static inline FcHttpOffer fc_http_offer_client(FcHttpListener *l, int fd) {
    FcPoller *p = l->poll;
    size_t index = p->life->free_head;
    if (index == SIZE_MAX || l->gate.active == l->gate.limit)
        return fc_http_busy(fd);
    FcHttpListenConfig *c = &l->config;
    FcHttpBinding *b = &c->bindings[index];
    int64_t due = p->last_clock > INT64_MAX - c->timeout_ns
                ? INT64_MAX : p->last_clock + c->timeout_ns;
    FcHttpEndpoint e = {.fd=fd, .input=b->input, .args=b->args,
        .input_cap=c->input_cap, .reply_cap=c->reply_cap, .deadline=due,
        .handler=c->handler};
    FcHttpOffer result = fc_http_offer(p, &l->gate, &b->exchange, e, c->frame_limit);
    if (result == FC_HTTP_ACCEPTED)
        fc_life_require(b->exchange.request.id.slot == index);
    return result;
}

/* One accept or one request step per turn. Rearm before publishing an
 * accepted request. A hard accept/registration error retires admission
 * and reports the error while already accepted requests can still drain.
 * A poisoned poller or clock instead requires worker teardown. */
static inline FcTurn fc_http_listener_turn(FcHttpListener *l, FcLoopClock clock, void *ctx,
    struct epoll_event *events, int count, FcHttpEvent *event) {
    if (!event || !l || !l->poll) { errno = EINVAL; return FC_TURN_ERROR; }
    *event = (FcHttpEvent){0};
    FcPoller *p = l->poll;
    FcTurn turn = fc_loop_turn(p, clock, ctx, events, count);
    if (turn != FC_TURN_READY) return turn;
    FcLife *life = p->life;
    if (!l->accepting || life->ready.head != l->id.slot) {
        turn = fc_http_dispatch_ready(p, &event->completed);
        if (event->completed) {
            FcHttpEndpoint *e = &event->completed->endpoint;
            fc_http_close_client(e->fd, event);
            e->fd = -1;
        }
        return turn;
    }
    FcLifeRun run;
    fc_life_require(fc_life_dispatch(life, &run) && run.frame == l &&
                    run.id.generation == l->id.generation);
    if (run.cancelled) {
        fc_life_require(fc_life_finish(life, run.id));
        return FC_TURN_READY;
    }
    int fd = l->config.accept_one(l->config.fd);
    if (fd < 0) event->accept_error = l->config.accept_error();
    if (!event->accept_error && fc_poll_arm(p, run.id, l->config.fd, EPOLLIN) < 0)
        event->accept_error = errno;
    if (event->accept_error) {
        if (fd >= 0) fc_http_close_client(fd, event);
        fc_life_require(fc_life_finish(life, run.id));
    } else if (fd >= 0) {
        event->offered = true;
        event->offer = fc_http_offer_client(l, fd);
        if (event->offer != FC_HTTP_ACCEPTED) fc_http_close_client(fd, event);
    }
    return FC_TURN_READY;
}
#endif
