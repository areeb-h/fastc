/* Same parser, adapter and wire assertions in the C and generated suites.
 * No timing thresholds. An injected clock moves to the next real C1 timer. */
#include "fastc/task_http_exchange.h"
#include "http.c"
#include <assert.h>
#include <stdio.h>

enum { HTTP_CAP = 3 };
typedef struct {
    FcLife life;
    FcLifeSlot slots[HTTP_CAP];
    FcReadySlot ready[HTTP_CAP];
    FcTimerSlot timers[HTTP_CAP], deadlines[HTTP_CAP];
    size_t heap[HTTP_CAP], index[HTTP_CAP];
    FcPoller poll;
    FcPollSlot registrations[HTTP_CAP];
    FcHttpAdmission gate;
    int64_t now;
    size_t bytes;
} HttpWorker;

typedef struct {
    FcHttpExchange x;
    ProbeArgs probe;
    char input[256], output[128];
    int fd[2];
    FcHttpReply override;
} HttpClient;

static const char http_head[] = "POST /run HTTP/1.1\r\nHost: localhost\r\nContent-Length: 1\r\n\r\n";
static const char http_ok[] = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n";
static const char http_busy[] = "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\n"
                                "Content-Length: 0\r\nConnection: close\r\n\r\n";

static void *http_probe_start(void *args, const void *data, size_t consumed) {
    HttpClient *c = args;
    assert(data == c->input && consumed == sizeof http_head);
    assert(fastc_http_body_start() == (int64_t)sizeof http_head - 1);
    assert(fastc_http_body_end() == (int64_t)consumed);
    c->probe.input = c->input[consumed - 1] - '0';
    assert(c->probe.input > 0 && c->probe.input <= 9);
    return probe_start(&c->probe);
}

static FcHttpReply http_probe_finish(void *args, void *frame, int status) {
    HttpClient *c = args;
    probe_terminal(&c->probe, frame, status);
    if (status == FC_UNWOUND) return (FcHttpReply){0};
    assert(c->probe.result == 6 * c->probe.input + 6);
    if (c->override.data) return c->override;
    int n = snprintf(c->output, sizeof c->output, "%s%d", http_ok, (int)c->probe.result);
    assert(n > 0 && (size_t)n < sizeof c->output);
    return (FcHttpReply){c->output, (size_t)n};
}

static FcHttpHandler http_handler(void) {
    return (FcHttpHandler){ sizeof(PROBE_FRAME), chain_bytes(), fastc_http_scan,
                             http_probe_start, PROBE_STEP, http_probe_finish };
}

static void http_setup(HttpWorker *w) {
    FcTaskCost cost;
    FcHttpHandler h = http_handler();
    assert(fc_http_chain_cost(&h, &cost));
    assert(cost.tasks == 1 && cost.bytes == chain_bytes() + 16);
    *w = (HttpWorker){ .bytes = cost.bytes, .gate.limit = HTTP_CAP };
    fc_life_init(&w->life, w->slots, w->ready, w->timers, w->heap, HTTP_CAP,
                 (FcTaskCost){HTTP_CAP, HTTP_CAP * cost.bytes});
    assert(fc_life_init_deadlines(&w->life, w->deadlines, w->index));
    assert(fc_life_limit_lanes(&w->life, HTTP_CAP));
    assert(fc_poll_init(&w->poll, &w->life, w->registrations) == 0);
}

static void http_empty(HttpWorker *w) {
    assert(!w->gate.active && !w->poll.active && !w->life.live);
    assert(!w->life.worker.used.tasks && !w->life.worker.used.bytes && !w->life.lanes.used);
    assert(!w->life.ready.len && !w->life.timers.len && !w->life.deadlines.len);
    assert(!w->poll.poisoned && !fc_task_state.live && !fc_scratch_depth());
}

static FcHttpEndpoint http_client(HttpClient *c) {
    *c = (HttpClient){0};
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, c->fd) == 0);
    return (FcHttpEndpoint){ .fd = c->fd[0], .input = c->input, .args = c,
        .input_cap = sizeof c->input, .reply_cap = sizeof c->output,
        .deadline = INT64_MAX, .handler = http_handler() };
}

static void http_close_client(HttpClient *c) {
    assert(!c->x.request.task.active && !c->x.request.owner && !c->x.request.life);
    assert(!c->x.budget.used.tasks && !c->x.budget.used.bytes && !c->x.lane.used);
    assert(c->probe.starts == c->probe.terminals && c->probe.starts <= 1);
    assert(close(c->fd[0]) == 0);
    if (c->fd[1] >= 0) assert(close(c->fd[1]) == 0);
}

static void http_accept_client(HttpWorker *w, HttpClient *c, FcHttpEndpoint e) {
    assert(fc_http_offer(&w->poll, &w->gate, &c->x, e, w->bytes) == FC_HTTP_ACCEPTED);
    assert(c->x.request.task.active && !c->x.request.task.frame && !c->probe.starts);
    assert(c->x.budget.used.bytes == w->bytes && c->x.lane.used == 1);
    assert(!fc_life_root_deadline(&w->life, c->x.request.id, e.deadline));
}

static bool http_clock(void *ptr, int64_t *now) {
    *now = ((HttpWorker *)ptr)->now;
    return true;
}

static FcHttpExchange *http_dispatch(HttpWorker *w) {
    struct epoll_event events[HTTP_CAP];
    FcHttpExchange *done;
    assert(fc_http_turn(&w->poll, http_clock, w, events, HTTP_CAP, &done) == FC_TURN_READY);
    if (done) {
        assert(!done->request.owner && !done->request.task.active);
        assert(!fc_http_reap(&done->request));
        assert(!fc_life_valid(&w->life, done->request.id));
    }
    assert(w->gate.active == w->life.live && w->life.lanes.used == w->life.live);
    assert(w->life.worker.used.bytes == w->bytes * w->life.live);
    return done;
}

static void http_tick(HttpWorker *w) {
    int64_t due;
    if (!w->life.ready.len && fc_timers_next(&w->life.timers, &due) && due > w->now)
        w->now = due;
}

static void http_submit(HttpClient *c, char digit) {
    char packet[sizeof http_head];
    memcpy(packet, http_head, sizeof http_head - 1);
    packet[sizeof packet - 1] = digit;
    assert(write(c->fd[1], packet, sizeof packet) == (ssize_t)sizeof packet);
}

static void http_expect(HttpClient *c, const char *wire) {
    char buf[192];
    ssize_t n = recv(c->fd[1], buf, sizeof buf, MSG_DONTWAIT);
    assert(n > 0 && (size_t)n == strlen(wire) && !memcmp(buf, wire, (size_t)n));
    assert(recv(c->fd[1], buf, sizeof buf, MSG_DONTWAIT) < 0 && errno == EAGAIN);
}

static void http_interleave(HttpWorker *w, unsigned round) {
    HttpClient slow, a, b, extra;
    http_accept_client(w, &slow, http_client(&slow));
    assert(write(slow.fd[1], http_head, sizeof http_head-1) == (ssize_t)sizeof http_head-1);
    assert(!http_dispatch(w) && !slow.probe.starts);
    assert(!http_dispatch(w) && w->poll.active == 1);
    uint64_t old = fc_poll_token(&w->poll, slow.x.request.id.slot);
    http_accept_client(w, &a, http_client(&a));
    http_accept_client(w, &b, http_client(&b));
    http_submit(&a, '2');
    http_submit(&b, '7');
    assert(shutdown(a.fd[1], SHUT_WR) == 0);
    assert(!http_dispatch(w) && !http_dispatch(w));
    assert(w->life.timers.len == 2 && w->poll.active == 3 && w->gate.active == 3);
    assert(a.probe.starts && b.probe.starts && !slow.probe.starts);
    FcHttpEndpoint e = http_client(&extra);
    /* Validate impossible bounds even while capacity is exhausted. */
    assert(fc_http_offer(&w->poll, &w->gate, &extra.x, e, w->bytes-1) == FC_HTTP_INVALID);
    assert(fc_http_offer(&w->poll, &w->gate, &extra.x, e, w->bytes) == FC_HTTP_BUSY_SENT);
    http_expect(&extra, http_busy);
    assert(!extra.probe.starts && !extra.x.request.task.active && w->life.live == 3);
    http_close_client(&extra);
    for (unsigned t=0; w->gate.active > 1 && t<32; ++t) {
        http_tick(w);
        FcHttpExchange *done = http_dispatch(w);
        if (done) assert(done == &a.x || done == &b.x);
    }
    assert(a.x.phase == FC_HTTP_SENT && b.x.phase == FC_HTTP_SENT);
    assert(a.x.request.task.peak_frame_bytes == w->bytes);
    assert(b.x.request.task.peak_frame_bytes == w->bytes);
    char expected[128];
    assert(snprintf(expected, sizeof expected, "%s18", http_ok) > 0);
    http_expect(&a, expected);
    assert(snprintf(expected, sizeof expected, "%s48", http_ok) > 0);
    http_expect(&b, expected);
    http_close_client(&a);
    http_close_client(&b);
    assert(w->gate.active == 1 && w->poll.active == 1);
    /* Append a second request in the same packet. Only the first runs. */
    static const char tail[] = "9GET /extra HTTP/1.1\r\n\r\n";
    assert(write(slow.fd[1], tail, sizeof tail-1) == (ssize_t)sizeof tail-1);
    assert(!http_dispatch(w));
    assert(fc_poll_deliver(&w->poll, old, EPOLLHUP) == 0);
    assert(slow.probe.input == 9 && !slow.probe.terminals);
    if (round % 2 == 0) {
        assert(close(slow.fd[1]) == 0);
        slow.fd[1] = -1;
    } else {
        assert(fc_poll_cancel(&w->poll, slow.x.request.id) == 1);
        assert(fc_poll_cancel(&w->poll, slow.x.request.id) == 1);
    }
    assert(http_dispatch(w) == &slow.x);
    assert(slow.x.phase == FC_HTTP_CANCELLED && slow.probe.status == FC_UNWOUND);
    assert(slow.probe.terminals == 1 && !slow.x.tx.offset);
    http_close_client(&slow);
    http_empty(w);
}

static void http_expiry(HttpWorker *w, unsigned when) {
    HttpClient c;
    FcHttpEndpoint e = http_client(&c);
    e.deadline = w->now + 1;
    http_accept_client(w, &c, e);
    if (when != 1) http_submit(&c, '3');
    if (when) {
        assert(!http_dispatch(w) && w->poll.active == 1);
        assert(c.x.phase == (when == 1 ? FC_HTTP_READING : FC_HTTP_HANDLING));
        if (when == 1) http_submit(&c, '3'); /* readable at the deadline */
    }
    w->now = e.deadline;
    assert(http_dispatch(w) == &c.x);
    assert(c.x.phase == FC_HTTP_CANCELLED && !c.x.tx.offset);
    assert(c.probe.starts == (when == 2));
    if (when == 2) assert(c.probe.status == FC_UNWOUND);
    http_close_client(&c);
    http_empty(w);
}

static void http_refusals(HttpWorker *w) {
    static const struct { const char *packet, *status; int code; } cases[] = {
        {"GET / HTTP/1.1\r\nInvalid\r\n\r\n", "400 Bad Request", 400},
        {"POST / HTTP/1.1\r\nContent-Length: 1048577\r\n\r\n", "413 Content Too Large", 413},
        {"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", "501 Not Implemented", 501},
        {"GET /incomplete", "413 Content Too Large", 413}
    };
    for (size_t i = 0; i < sizeof cases / sizeof cases[0]; ++i) {
        HttpClient c;
        FcHttpEndpoint e = http_client(&c);
        size_t n = strlen(cases[i].packet);
        e.input_cap = n;
        http_accept_client(w, &c, e);
        assert(write(c.fd[1], cases[i].packet, n) == (ssize_t)n);
        assert(!http_dispatch(w) && http_dispatch(w) == &c.x);
        char expected[128];
        int len = snprintf(expected, sizeof expected,
            "HTTP/1.1 %s\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", cases[i].status);
        assert(len > 0 && (size_t)len < sizeof expected);
        http_expect(&c, expected);
        assert(!c.probe.starts && c.x.phase == FC_HTTP_SENT && c.x.refused == cases[i].code);
        http_close_client(&c);
        http_empty(w);
    }
}

static void http_failures(HttpWorker *w) {
    HttpClient c, extra;
    FcHttpEndpoint e = http_client(&c);
    e.handler.chain_bytes = SIZE_MAX;
    assert(fc_http_offer(&w->poll, &w->gate, &c.x, e, SIZE_MAX) == FC_HTTP_INVALID);
    e.handler = http_handler();
    e.reply_cap = 1;
    http_accept_client(w, &c, e);
    assert(fc_http_offer(&w->poll, &w->gate, &c.x, e, w->bytes) == FC_HTTP_INVALID);
    http_submit(&c, '4');
    for (unsigned t=0; t<12 && c.x.request.owner; ++t) {
        http_tick(w);
        http_dispatch(w);
    }
    assert(c.x.phase == FC_HTTP_FAILED && c.x.error == EMSGSIZE && !c.x.tx.offset);
    assert(c.probe.status == FC_DONE && c.probe.terminals == 1);
    http_close_client(&c);
    http_empty(w);

    http_accept_client(w, &c, http_client(&c));
    assert(!http_dispatch(w) && w->poll.active == 1);
    /* Simulate temporary exhaustion of the worker byte budget. */
    size_t limit = w->life.worker.limit.bytes;
    w->life.worker.limit.bytes = w->bytes;
    e = http_client(&extra);
    assert(close(extra.fd[1]) == 0);
    extra.fd[1] = -1;
    assert(fc_http_offer(&w->poll, &w->gate, &extra.x, e, w->bytes) == FC_HTTP_BUSY_DROPPED);
    assert(w->gate.active == 1 && w->life.live == 1 && !extra.probe.starts);
    w->life.worker.limit.bytes = limit;
    http_close_client(&extra);
    assert(shutdown(c.fd[1], SHUT_WR) == 0);
    assert(http_dispatch(w) == &c.x && c.x.phase == FC_HTTP_CLOSED && !c.probe.starts);
    http_close_client(&c);
    http_empty(w);
}

/* Force actual EPOLLOUT waits. Exercise resumption, deadline and peer
 * loss after the handler's generated frame has already been taken. */
static void http_backpressure(HttpWorker *w, unsigned mode) {
    HttpClient c;
    FcHttpEndpoint e = http_client(&c);
    int small = 4096;
    assert(setsockopt(c.fd[0], SOL_SOCKET, SO_SNDBUF, &small, sizeof small) == 0);
    const char prefix[] = "HTTP/1.1 200 OK\r\nContent-Length: 131072\r\nConnection: close\r\n\r\n";
    unsigned char expected[sizeof prefix-1 + 131072], actual[sizeof expected];
    memcpy(expected, prefix, sizeof prefix-1);
    for (size_t i=sizeof prefix-1; i<sizeof expected; ++i) expected[i] = (unsigned char)i;
    e.reply_cap = sizeof expected;
    c.override = (FcHttpReply){expected, sizeof expected};
    http_accept_client(w, &c, e);
    http_submit(&c, '1');
    assert(shutdown(c.fd[1], SHUT_WR) == 0);
    for (unsigned i=0; i<32 && c.x.interest != EPOLLOUT; ++i) {
        http_tick(w);
        assert(!http_dispatch(w));
    }
    assert(c.x.phase == FC_HTTP_WRITING && c.x.interest == EPOLLOUT);
    assert(c.x.tx.offset && c.x.tx.offset < sizeof expected && w->poll.active == 1);
    assert(!w->life.ready.len && c.probe.terminals == 1 && c.probe.status == FC_DONE);
    struct epoll_event event;
    assert(fc_poll_collect(&w->poll, &event, 1, 0) == 0);
    if (mode == 0) {
        FcHttpCursor rx = {0};
        for (unsigned t=0; t<512 && rx.offset<sizeof actual; ++t) {
            FcHttpIo rc = fc_http_recv(c.fd[1], actual, sizeof actual, &rx);
            assert(rc == FC_HTTP_IO_PROGRESS || rc == FC_HTTP_IO_DONE);
            if (c.x.request.owner) http_dispatch(w);
        }
        assert(c.x.phase == FC_HTTP_SENT && c.x.tx.offset == sizeof expected);
        assert(rx.offset == sizeof expected && !memcmp(actual, expected, sizeof expected));
    } else if (mode == 1) {
        assert(close(c.fd[1]) == 0);
        c.fd[1] = -1;
        assert(http_dispatch(w) == &c.x && c.x.phase == FC_HTTP_FAILED);
        assert(c.x.error == EPIPE || c.x.error == ECONNRESET);
    } else {
        w->now = e.deadline;
        assert(http_dispatch(w) == &c.x && c.x.phase == FC_HTTP_CANCELLED);
    }
    assert(c.probe.terminals == 1);
    http_close_client(&c);
    http_empty(w);
}

static void http_registration_failure(HttpWorker *w, bool sleeping) {
    HttpClient c;
    http_accept_client(w, &c, http_client(&c));
    struct epoll_event other = {.events = EPOLLONESHOT};
    assert(epoll_ctl(w->poll.fd, EPOLL_CTL_ADD, c.fd[0], &other) == 0);
    if (sleeping) http_submit(&c, '5');
    assert(!http_dispatch(w));
    assert(c.x.error == EEXIST && !w->poll.active && !w->life.timers.len);
    assert(epoll_ctl(w->poll.fd, EPOLL_CTL_DEL, c.fd[0], NULL) == 0);
    assert(http_dispatch(w) == &c.x && c.x.phase == FC_HTTP_FAILED);
    assert(c.probe.terminals == (unsigned)sleeping);
    if (sleeping) assert(c.probe.status == FC_UNWOUND);
    http_close_client(&c);
    http_empty(w);
}

static void http_exchange_cases(void) {
    HttpWorker w;
    http_setup(&w);
    for (unsigned i=0; i<32; ++i) http_interleave(&w, i);
    for (unsigned i=0; i<3; ++i) http_expiry(&w, i);
    http_refusals(&w);
    http_failures(&w);
    http_registration_failure(&w, false);
    http_registration_failure(&w, true);
    for (unsigned i=0; i<3; ++i) http_backpressure(&w, i);
    assert(fc_poll_close(&w.poll) == 0);
    printf("HTTP exchanges: 32 interleaving rounds, timeouts, errors and backpressure passed, %zu peak frame bytes\n", w.bytes);
}
