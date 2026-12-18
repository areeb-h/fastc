/* Deterministic interprocess admission tests. Pipes order the two owners
 * so a wall-clock delay or a lucky accept distribution cannot pass them. */
#include <sys/wait.h>

enum HttpPeerAction { HTTP_PEER_ACCEPT, HTTP_PEER_EXIT, HTTP_PEER_STALL, HTTP_PEER_STOP };

static void http_shared_case(enum HttpPeerAction action) {
    HttpWorker w;
    http_setup(&w);
    FcHttpBinding bindings[HTTP_CAP];
    HttpClient clients[HTTP_CAP] = {0};
    FcHttpListener l = {0};
    FcHttpListenConfig c = listener_config(&w, bindings, clients);
    c.max_in_flight = 1;
    c.shared = true;
    c.capacity_fd = c.fd;
    assert(!fc_http_listen(&l, &w.poll, c) && errno == EINVAL);
    FILE *file = tmpfile();
    assert(file);
    c.capacity_fd = fileno(file);
    assert(fc_http_listen(&l, &w.poll, c));
    assert(!listener_next(&l, &w).offered && l.published);
    assert(fc_http_peer_spare(&l) == 0); /* our own lock is invisible */
    int port = fastc_net_port(c.fd);
    int slow = listener_connect(port, 0);
    FcHttpEvent e = listener_next(&l, &w);
    assert(e.offered && e.offer == FC_HTTP_ACCEPTED && !l.published);
    assert(!listener_next(&l, &w).completed && fc_http_at_capacity(&l));

    int ready[2], go[2];
    assert(pipe(ready) == 0 && pipe(go) == 0);
    pid_t child = fork();
    assert(child >= 0);
    if (child == 0) {
        assert(close(ready[0]) == 0 && close(go[1]) == 0);
        FcHttpListener peer = {.config = c};
        assert(fc_http_publish_spare(&peer, true));
        assert(write(ready[1], "r", 1) == 1);
        char signal;
        assert(read(go[0], &signal, 1) == 1);
        if (action == HTTP_PEER_ACCEPT) {
            int fd = fastc_net_accept(c.fd);
            assert(fd >= 0 && close(fd) == 0);
        }
        /* Deliberately exit without withdrawing the capacity marker. */
        _exit(0);
    }
    assert(close(ready[1]) == 0 && close(go[0]) == 0);
    char signal;
    assert(read(ready[0], &signal, 1) == 1 && close(ready[0]) == 0);
    assert(fc_http_peer_spare(&l) == 1);
    int waiting = listener_connect(port, 0);
    assert(!listener_next(&l, &w).offered && l.deferred && w.life.timers.len == 1);
    assert(w.poll.active == 1 && l.gate.active == 1);
    if (action == HTTP_PEER_STALL) {
        /* Advance well beyond each tick. A delayed process must not
         * restart the deferral count and strand the connection. */
        for (unsigned i=0; i<16; ++i) {
            w.now += INT64_C(5000000);
            e = listener_next(&l, &w);
            if (e.offered) break;
        }
        assert(e.offered && e.offer == FC_HTTP_BUSY_SENT);
        listener_expect(waiting, http_busy);
    }
    if (action == HTTP_PEER_STOP) {
        assert(fc_http_stop(&l, false) && !w.life.timers.len);
        assert(!listener_next(&l, &w).offered && !l.accepting);
    }
    assert(write(go[1], "g", 1) == 1 && close(go[1]) == 0);
    int status;
    assert(waitpid(child, &status, 0) == child && WIFEXITED(status) && WEXITSTATUS(status) == 0);
    assert(fc_http_peer_spare(&l) == 0);
    if (action == HTTP_PEER_ACCEPT || action == HTTP_PEER_EXIT) {
        http_tick(&w);
        e = listener_next(&l, &w);
        if (action == HTTP_PEER_ACCEPT) {
            assert(!e.offered && !l.deferred && w.poll.active == 2);
        } else {
            assert(e.offered && e.offer == FC_HTTP_BUSY_SENT);
            listener_expect(waiting, http_busy);
        }
    }
    assert(fc_http_stop(&l, true));
    while (w.life.live) listener_next(&l, &w);
    http_empty(&w);
    assert(!l.published && !l.accepting);
    assert(close(waiting) == 0 && close(slow) == 0 && close(c.fd) == 0);
    assert(fclose(file) == 0 && fc_poll_close(&w.poll) == 0);
}

static void http_shared_cases(void) {
    http_shared_case(HTTP_PEER_ACCEPT);
    http_shared_case(HTTP_PEER_EXIT);
    http_shared_case(HTTP_PEER_STALL);
    http_shared_case(HTTP_PEER_STOP);
    puts("Shared listener: peer handoff, exit, bounded stall and stop passed");
}
