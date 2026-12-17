/* Exercise the actual std.net listener and accept shim with the Fastc
 * scanner and both implementations of the suspended handler fixture. */
#include "fastc/task_http_listener.h"
#include "net.c"

static FcHttpEvent listener_next(FcHttpListener *l, HttpWorker *w) {
    FcHttpEvent e;
    struct epoll_event ev[HTTP_CAP];
    FcTurn turn = fc_http_listener_turn(l, http_clock, w, ev, HTTP_CAP, &e);
    assert(turn == FC_TURN_READY && !e.accept_error && !e.close_error);
    assert(w->life.live == l->gate.active + l->accepting);
    assert(w->life.lanes.used == w->life.live);
    if (e.completed) assert(e.completed->endpoint.fd == -1 && !e.completed->request.owner);
    return e;
}

static void listener_expect(int fd, const char *expected) {
    char bytes[192];
    size_t n = strlen(expected), got = 0;
    assert(n <= sizeof bytes);
    while (got < n) {
        struct pollfd p = {.fd=fd, .events=POLLIN};
        assert(poll(&p, 1, 2000) == 1);
        ssize_t rc = recv(fd, bytes + got, sizeof bytes - got, MSG_DONTWAIT);
        assert(rc > 0);
        got += (size_t)rc;
    }
    assert(got == n && !memcmp(bytes, expected, n));
}

static FcHttpListenConfig listener_config(HttpWorker *w, FcHttpBinding *bindings,
                                           HttpClient *clients) {
    for (size_t i=0; i<HTTP_CAP; ++i) {
        bindings[i] = (FcHttpBinding){ .input=clients[i].input, .args=&clients[i] };
    }
    int fd = fastc_net_listen("127.0.0.1", 0);
    assert(fd >= 0);
    return (FcHttpListenConfig){ .fd=fd, .accept_one=fastc_net_accept,
        .accept_error=fastc_net_error, .handler=http_handler(), .timeout_ns=INT64_MAX,
        .input_cap=sizeof clients[0].input, .reply_cap=sizeof clients[0].output,
        .frame_limit=w->bytes, .max_in_flight=2, .bindings=bindings, .count=HTTP_CAP };
}

static int listener_connect(int port, char digit) {
    int fd = fastc_net_connect("127.0.0.1", port);
    assert(fd >= 0);
    if (digit) {
        HttpClient client = {.fd={-1, fd}};
        http_submit(&client, digit);
    }
    return fd;
}

static void listener_round(bool force) {
    HttpWorker w;
    http_setup(&w);
    FcHttpListener l = {0};
    FcHttpBinding bindings[HTTP_CAP];
    HttpClient clients[HTTP_CAP] = {0};
    FcHttpListenConfig c = listener_config(&w, bindings, clients);
    int port = fastc_net_port(c.fd);
    assert(port > 0);
    FcHttpListenConfig bad = c;
    bad.frame_limit--;
    assert(!fc_http_listen(&l, &w.poll, bad) && errno == EINVAL && !w.life.live);
    assert(fc_http_listen(&l, &w.poll, c) && l.id.slot == 0);
    assert(!fc_http_listen(&l, &w.poll, c));
    assert(!listener_next(&l, &w).offered && w.poll.active == 1);
    /* A silent connection occupies one slot. The worker keeps accepting
     * while the next handler owns a live block across its first sleep. */
    int slow = listener_connect(port, 0);
    FcHttpEvent e = listener_next(&l, &w);
    assert(e.offered && e.offer == FC_HTTP_ACCEPTED);
    assert(!listener_next(&l, &w).completed && w.poll.active == 2);
    FcTaskId old = bindings[1].exchange.request.id;
    uint64_t token = fc_poll_token(&w.poll, old.slot);
    assert(old.slot == 1 && !clients[1].probe.starts);
    int active = listener_connect(port, '2');
    e = listener_next(&l, &w);
    assert(e.offered && e.offer == FC_HTTP_ACCEPTED);
    assert(!listener_next(&l, &w).completed && w.life.timers.len == 1);
    assert(w.poll.active == 3 && clients[2].probe.starts == 1 && l.gate.active == 2);
    int busy = listener_connect(port, '8');
    e = listener_next(&l, &w);
    assert(e.offered && e.offer == FC_HTTP_BUSY_SENT && l.gate.active == 2);
    listener_expect(busy, http_busy);
    assert(close(busy) == 0);
    assert(fc_poll_cancel(&w.poll, old) == 1);
    e = listener_next(&l, &w);
    assert(e.completed == &bindings[1].exchange && e.completed->phase == FC_HTTP_CANCELLED);
    assert(close(slow) == 0);
    int next = listener_connect(port, '7');
    e = listener_next(&l, &w);
    assert(e.offered && e.offer == FC_HTTP_ACCEPTED);
    assert(bindings[1].exchange.request.id.generation != old.generation);
    assert(fc_poll_cancel(&w.poll, old) == 0);
    assert(!listener_next(&l, &w).completed && w.life.timers.len == 2);
    assert(fc_poll_deliver(&w.poll, token, EPOLLHUP) == 0);
    assert(fc_http_stop(&l, false));
    if (force) assert(fc_http_stop(&l, true));
    size_t finished = 0;
    for (unsigned i=0; i<32 && w.life.live; ++i) {
        http_tick(&w);
        e = listener_next(&l, &w);
        if (e.completed) {
            assert(e.completed->phase == (force ? FC_HTTP_CANCELLED : FC_HTTP_SENT));
            ++finished;
        }
    }
    assert(!l.accepting && !l.gate.active && !l.budget.used.tasks && !l.lane.used);
    assert(finished == 2 && !w.life.live);
    assert(clients[1].probe.terminals == 1 && clients[2].probe.terminals == 1);
    if (!force) {
        char wire[128];
        assert(snprintf(wire, sizeof wire, "%s18", http_ok) > 0);
        listener_expect(active, wire);
        assert(snprintf(wire, sizeof wire, "%s48", http_ok) > 0);
        listener_expect(next, wire);
    } else {
        assert(clients[1].probe.status == FC_UNWOUND && clients[2].probe.status == FC_UNWOUND);
    }
    assert(close(active) == 0 && close(next) == 0);
    http_empty(&w);
    assert(fc_poll_close(&w.poll) == 0 && close(c.fd) == 0);
}

static int listener_no_fd(int fd) { (void)fd; return -1; }
static int listener_exhausted(void) { return EMFILE; }

/* Admission errors are observable and retire the control slot. A socket
 * accepted just before a failed rearm must be closed without a handler. */
static void listener_failure(bool rearm) {
    HttpWorker w;
    http_setup(&w);
    FcHttpListener l = {0};
    FcHttpBinding bindings[HTTP_CAP];
    HttpClient clients[HTTP_CAP] = {0};
    FcHttpListenConfig c = listener_config(&w, bindings, clients);
    int flags = fcntl(c.fd, F_GETFL);
    assert(flags >= 0 && fcntl(c.fd, F_SETFL, flags & ~O_NONBLOCK) == 0);
    assert(!fc_http_listen(&l, &w.poll, c) && errno == EINVAL);
    assert(fcntl(c.fd, F_SETFL, flags) == 0);
    int client = -1;
    struct epoll_event ev = {.events=EPOLLONESHOT};
    if (rearm) {
        assert(epoll_ctl(w.poll.fd, EPOLL_CTL_ADD, c.fd, &ev) == 0);
        client = listener_connect(fastc_net_port(c.fd), 0);
    } else {
        c.accept_one = listener_no_fd;
        c.accept_error = listener_exhausted;
    }
    assert(fc_http_listen(&l, &w.poll, c));
    FcHttpEvent event;
    assert(fc_http_listener_turn(&l, http_clock, &w, &ev, 1, &event) == FC_TURN_READY);
    assert(!l.accepting && event.accept_error == (rearm ? EEXIST : EMFILE));
    assert(!event.offered && !event.completed && !event.close_error);
    if (rearm) {
        assert(epoll_ctl(w.poll.fd, EPOLL_CTL_DEL, c.fd, NULL) == 0);
        struct pollfd p = {.fd=client, .events=POLLIN};
        char byte;
        assert(poll(&p, 1, 2000) == 1 && recv(client, &byte, 1, MSG_DONTWAIT) == 0);
        assert(close(client) == 0);
    }
    http_empty(&w);
    assert(fc_http_listener_turn(&l, http_clock, &w, &ev, 1, &event) == FC_TURN_IDLE);
    assert(fc_poll_close(&w.poll) == 0 && close(c.fd) == 0);
}

#include "http_shared_listener.h"

static void http_listener_cases(void) {
    http_shared_cases();
    listener_failure(false);
    listener_failure(true);
    for (unsigned i=0; i<16; ++i) listener_round(i % 2 == 0);
    /* Release std.net's process-lifetime EMFILE guard at test teardown. */
    if (fastc_net_reserve >= 0) {
        assert(close(fastc_net_reserve) == 0);
        fastc_net_reserve = -1;
    }
    puts("HTTP listener: 16 TCP admission, overload, slot reuse, drain and forced shutdown rounds passed");
}
