/* Experimental C2c, Linux, single owner. One request per accepted fd.
 * The caller owns the fd, input, arguments and response backing store
 * until completion. It closes the fd after rejection or completion.
 * Use fc_http_turn for this worker, including for timer-only wakeups.
 * No additional event loop, pending queue, parser or background thread.
 */
#ifndef FASTC_TASK_HTTP_EXCHANGE_H
#define FASTC_TASK_HTTP_EXCHANGE_H
#include "task_http_admission.h"
#include "task_http_io.h"
#include "task_loop.h"

typedef struct { const void *data; size_t len; } FcHttpReply;

/* Bind scan to std/http.c's fastc_http_scan. start consumes the parser's
 * current spans synchronously, before any other request can be scanned.
 * Only per-request data may survive a suspension. finish must take/free
 * the handler frame exactly once. A reply must outlive the write phase,
 * be fully serialized and request connection close. No callbacks block. */
typedef struct {
    size_t frame_size, chain_bytes;
    int64_t (*scan)(const void *, size_t);
    void *(*start)(void *args, const void *data, size_t consumed);
    FcDriverStep step;
    FcHttpReply (*finish)(void *args, void *frame, int status);
} FcHttpHandler;

typedef struct {
    int fd;
    void *input, *args;
    size_t input_cap, reply_cap;
    int64_t deadline; /* absolute CLOCK_MONOTONIC nanoseconds */
    FcHttpHandler handler;
} FcHttpEndpoint;

typedef enum {
    FC_HTTP_READING, FC_HTTP_HANDLING, FC_HTTP_WRITING,
    FC_HTTP_SENT, FC_HTTP_CANCELLED, FC_HTTP_CLOSED, FC_HTTP_FAILED
} FcHttpPhase;

typedef struct {
    FcHttpRequest request;
    FcTaskBudget budget;
    FcPermitBudget lane;
    FcHttpEndpoint endpoint;
    FcHttpCursor rx, tx;
    FcHttpReply reply;
    FcHttpPhase phase;
    uint32_t interest;
    int error, refused; /* errno, HTTP parser refusal status (0 if none) */
} FcHttpExchange;

typedef struct {
    FcHttpExchange *exchange;
    void *handler;
} FcHttpFrame;

/* The entire generated chain runs inside the wrapper's context. */
static inline bool fc_http_chain_cost(const FcHttpHandler *h, FcTaskCost *out) {
    size_t wrapper, first;
    if (!h || !out || !h->frame_size ||
        !fc_frame_rounded(sizeof(FcHttpFrame), &wrapper) ||
        !fc_frame_rounded(h->frame_size, &first) || first > h->chain_bytes ||
        h->chain_bytes >= SIZE_MAX - wrapper) return false;
    *out = (FcTaskCost){1, wrapper + h->chain_bytes};
    return true;
}

static inline void *fc_http_frame_start(void *args) {
    FcHttpFrame *f = fc_frame_alloc(sizeof *f);
    *f = (FcHttpFrame){ .exchange = args };
    return f;
}

static inline int fc_http_fail(FcHttpExchange *x, int error) {
    x->error = error;
    x->phase = FC_HTTP_FAILED;
    return FC_DONE;
}

/* Fixed, bounded errors. Never echo request bytes or unknown statuses. */
static inline FcHttpReply fc_http_refusal(int status) {
#define FC_HTTP_EMPTY(s) "HTTP/1.1 " s "\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
#define FC_HTTP_REFUSE(s) (FcHttpReply){ FC_HTTP_EMPTY(s), sizeof(FC_HTTP_EMPTY(s)) - 1 }
    switch (status) {
    case 400: return FC_HTTP_REFUSE("400 Bad Request");
    case 413: return FC_HTTP_REFUSE("413 Content Too Large");
    case 431: return FC_HTTP_REFUSE("431 Request Header Fields Too Large");
    case 501: return FC_HTTP_REFUSE("501 Not Implemented");
    default: return (FcHttpReply){0};
    }
#undef FC_HTTP_REFUSE
#undef FC_HTTP_EMPTY
}

static inline int fc_http_begin_write(FcHttpExchange *x, FcHttpReply reply) {
    if (!reply.data || !reply.len) return fc_http_fail(x, EPROTO);
    if (reply.len > x->endpoint.reply_cap) return fc_http_fail(x, EMSGSIZE);
    x->reply = reply;
    x->phase = FC_HTTP_WRITING;
    return FC_WAIT; /* FIFO yield before the first send */
}

/* One bounded transfer per dispatch. Park only on would-block. */
static inline int fc_http_frame_step(void *ptr) {
    FcHttpFrame *f = ptr;
    FcHttpExchange *x = f->exchange;
    FcHttpEndpoint *e = &x->endpoint;
    x->interest = 0;
    if (fc_task_cancelled() && !f->handler) return FC_UNWOUND;
    if (x->phase == FC_HTTP_READING) {
        FcHttpIo rc = fc_http_recv(e->fd, e->input, e->input_cap, &x->rx);
        if (rc == FC_HTTP_IO_ERROR) return fc_http_fail(x, x->rx.error);
        if (rc == FC_HTTP_IO_EOF) { x->phase = FC_HTTP_CLOSED; return FC_DONE; }
        if (rc == FC_HTTP_IO_WAIT) { x->interest = EPOLLIN; return FC_WAIT; }
        if (rc == FC_HTTP_IO_RETRY) return FC_WAIT;
        int64_t n = e->handler.scan(e->input, x->rx.offset);
        if (!n && rc != FC_HTTP_IO_DONE) return FC_WAIT;
        if (n < -599 || n > (int64_t)x->rx.offset) return fc_http_fail(x, EPROTO);
        if (n <= 0) {
            x->refused = n ? (int)-n : 413;
            return fc_http_begin_write(x, fc_http_refusal(x->refused));
        }
        f->handler = e->handler.start(e->args, e->input, (size_t)n);
        if (!f->handler) return fc_http_fail(x, EPROTO);
        x->phase = FC_HTTP_HANDLING;
    }
    if (x->phase == FC_HTTP_HANDLING) {
        int status = e->handler.step(f->handler);
        if (status == FC_WAIT) return FC_WAIT;
        fc_life_require(status == FC_DONE || status == FC_UNWOUND);
        FcHttpReply reply = e->handler.finish(e->args, f->handler, status);
        f->handler = NULL;
        if (status == FC_UNWOUND || fc_task_cancelled()) return FC_UNWOUND;
        return fc_http_begin_write(x, reply);
    }
    fc_life_require(x->phase == FC_HTTP_WRITING);
    FcHttpIo rc = fc_http_send(e->fd, x->reply.data, x->reply.len, &x->tx);
    if (rc == FC_HTTP_IO_ERROR) return fc_http_fail(x, x->tx.error);
    if (rc == FC_HTTP_IO_DONE) { x->phase = FC_HTTP_SENT; return FC_DONE; }
    if (rc == FC_HTTP_IO_WAIT) x->interest = EPOLLOUT;
    return FC_WAIT;
}

static inline void fc_http_frame_terminal(void *args, void *ptr, int status) {
    FcHttpExchange *x = args;
    FcHttpFrame *f = ptr;
    fc_life_require(f->exchange == x && !f->handler);
    if (status == FC_UNWOUND)
        x->phase = x->error ? FC_HTTP_FAILED : FC_HTTP_CANCELLED;
    fc_frame_free(f, sizeof *f);
}

typedef enum {
    FC_HTTP_ACCEPTED, FC_HTTP_BUSY_SENT, FC_HTTP_BUSY_DROPPED, FC_HTTP_INVALID
} FcHttpOffer;

static inline FcHttpOffer fc_http_busy(int fd) {
    FcHttpCursor tx = {0};
    return fc_http_send_overload(fd, &tx) == FC_HTTP_IO_DONE
         ? FC_HTTP_BUSY_SENT : FC_HTTP_BUSY_DROPPED;
}

/* Zero-initialize each descriptor. Count slow readers as in-flight from
 * admission through the last write. No rejected fd/task is queued: one
 * nonblocking attempt, then the caller must close even on a short send.
 * Invalid configuration never becomes a retryable overload response. */
static inline FcHttpOffer fc_http_offer(FcPoller *p, FcHttpAdmission *gate,
    FcHttpExchange *x, FcHttpEndpoint endpoint, size_t frame_limit) {
    FcTaskCost cost;
    FcHttpHandler *h = &endpoint.handler;
    if (!p || p->fd < 0 || p->poisoned || !p->life ||
        !p->life->indexed_deadlines || p->life->running != SIZE_MAX ||
        p->life->sequence == UINT64_MAX || !gate || !gate->limit ||
        gate->active > gate->limit || !x || x->request.owner ||
        x->request.task.active || endpoint.fd < 0 || !endpoint.input ||
        !endpoint.input_cap || endpoint.input_cap > INT64_MAX ||
        !endpoint.reply_cap || !h->scan || !h->start || !h->step || !h->finish ||
        !fc_http_chain_cost(h, &cost) || cost.bytes > frame_limit ||
        !fc_task_cost_fits(cost, p->life->worker.limit) ||
        (p->life->limited_lanes && !p->life->lanes.limit)) return FC_HTTP_INVALID;
    *x = (FcHttpExchange){ .endpoint = endpoint, .phase = FC_HTTP_READING,
                           .budget.limit = {1, frame_limit}, .lane.limit = 1 };
    FcAdmission result = fc_http_admit(gate, p->life, &x->budget, &x->lane, cost,
        sizeof(FcHttpFrame), &x->request, x, fc_http_frame_start,
        fc_http_frame_step, fc_http_frame_terminal);
    if (result != FC_ADMIT_OK) {
        *x = (FcHttpExchange){0};
        return result == FC_ADMIT_WAIT ? fc_http_busy(endpoint.fd) : FC_HTTP_INVALID;
    }
    fc_life_require(fc_life_root_deadline(p->life, x->request.id, endpoint.deadline));
    return FC_HTTP_ACCEPTED;
}

static inline bool fc_http_park(FcLife *life, FcTaskId id, FcDrivenTask *task, void *ctx) {
    FcHttpExchange *x = task->args;
    FcPoller *p = ctx;
    fc_life_require(p->life == life && task == &x->request.task);
    if (!x->interest) return false;
    if (fc_poll_arm(p, id, x->endpoint.fd, x->interest) == 0) return true;
    x->error = errno; /* driver yields once, then cancel before resumption */
    return false;
}

/* A listener can share this dispatch path after the same poll turn. */
static inline FcTurn fc_http_dispatch_ready(FcPoller *p, FcHttpExchange **completed) {
    if (!p || !p->life || !p->life->ready.len || !completed || p->poisoned ||
        p->life->running != SIZE_MAX) { errno = EINVAL; return FC_TURN_ERROR; }
    *completed = NULL;
    FcLife *life = p->life;
    size_t i = life->ready.head;
    FcLifeSlot *slot = &life->slots[i];
    FcDrivenTask *task = slot->frame;
    if (slot->dispose != fc_driver_dispose || task->step != fc_http_frame_step) {
        errno = EINVAL;
        return FC_TURN_ERROR;
    }
    FcHttpExchange *x = task->args;
    FcTaskId id = x->request.id;
    fc_life_require(x->request.life == life && id.slot == i &&
                    id.generation == slot->generation && &x->request.task == task);
    /* A timer or yield may have won the race with disconnect. Remove the
     * old watch before any new add, terminal callback or slot recycling. */
    if (p->slots[i].watch_generation && fc_poll_retire(p, i) < 0)
        return FC_TURN_ERROR;
    fc_life_require(fc_driver_dispatch_hooks(life, NULL, fc_http_park, p));
    if (!task->active) {
        fc_life_require(fc_http_reap(&x->request));
        *completed = x;
    } else {
        if (x->phase == FC_HTTP_HANDLING &&
            fc_poll_watch_close(p, id, x->endpoint.fd) < 0)
            x->error = errno;
        if (x->error && fc_poll_cancel(p, id) < 0) return FC_TURN_ERROR;
    }
    return FC_TURN_READY;
}

/* One ordinary poll turn and at most one dispatch. This worker owns only
 * request roots. On completion the owner can immediately release the fd
 * and buffers or reuse the descriptor. ERROR stops the worker. */
static inline FcTurn fc_http_turn(FcPoller *p, FcLoopClock clock, void *ctx,
    struct epoll_event *events, int count, FcHttpExchange **completed) {
    if (!completed) { errno = EINVAL; return FC_TURN_ERROR; }
    *completed = NULL;
    FcTurn turn = fc_loop_turn(p, clock, ctx, events, count);
    if (turn != FC_TURN_READY) return turn;
    return fc_http_dispatch_ready(p, completed);
}
#endif
