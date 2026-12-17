/* Only used in a separate benchmark process. SIGUSR1 interrupts the
 * wait and asks the single owner to stop accepting and drain. */
#include <signal.h>

static volatile sig_atomic_t bench_stopping;
static void bench_signal_stop(int sig) { (void)sig; bench_stopping = 1; }
static int bench_descriptor(const char *s) {
    char *end;
    errno = 0;
    long fd = strtol(s, &end, 10);
    assert(!errno && s != end && !*end && fd >= 0 && fd <= INT_MAX);
    return (int)fd;
}

static int bench_shared_worker(int fd, int marker) {
    enum { N = 17 }; /* listener plus sixteen requests */
    struct sigaction sa = { .sa_handler = bench_signal_stop };
    assert(sigemptyset(&sa.sa_mask) == 0);
    assert(sigaction(SIGUSR1, &sa, NULL) == 0);
    FcLife life;
    FcLifeSlot slots[N];
    FcReadySlot ready[N];
    FcTimerSlot timers[N], deadlines[N];
    size_t heap[N], index[N];
    FcPoller poll;
    FcPollSlot polls[N];
    struct epoll_event events[N];
    FcHttpListener listener = {0};
    FcHttpBinding bindings[N];
    HttpBenchPeer peers[N] = {0};
    FcHttpHandler h = {sizeof(PROBE_FRAME),chain_bytes(),fastc_http_scan,
                       bench_start,PROBE_STEP,bench_finish};
    FcTaskCost cost;
    assert(fc_http_chain_cost(&h, &cost));
    fc_life_init(&life, slots, ready, timers, heap, N,(FcTaskCost){N,(N-1)*cost.bytes});
    assert(fc_life_init_deadlines(&life,deadlines,index));
    assert(fc_life_limit_lanes(&life,N));
    assert(fc_poll_init(&poll,&life,polls)==0);
    for (size_t i=0; i<N; ++i)
        bindings[i]=(FcHttpBinding){.input=peers[i].input,.args=&peers[i]};
    FcHttpListenConfig cfg = {.fd=fd, .accept_one=fastc_net_accept,
        .accept_error=fastc_net_error, .handler=h, .timeout_ns=5000000000LL,
        .input_cap=sizeof peers[0].input, .reply_cap=sizeof bench_response-1,
        .frame_limit=cost.bytes, .shared=true, .capacity_fd=marker, .max_in_flight=N-1, .bindings=bindings, .count=N};
    assert(fc_http_listen(&listener,&poll,cfg));
    FcHttpEvent e;
    assert(fc_http_listener_turn(&listener,bench_clock,NULL,events,N,&e)==FC_TURN_READY);
    assert(!e.offered && !e.accept_error && poll.active==1);
    puts("READY");
    fflush(stdout);
    size_t finished=0, refused=0, peak=0;
    int64_t cpu=bench_cpu();
    while (life.live) {
        if (bench_stopping && listener.accepting) assert(fc_http_stop(&listener,false));
        FcTurn turn=fc_http_listener_turn(&listener,bench_clock,NULL,events,N,&e);
        assert(turn==FC_TURN_READY || turn==FC_TURN_INTERRUPTED || turn==FC_TURN_WAITING);
        assert(!e.accept_error && !e.close_error);
        if (e.offered && e.offer!=FC_HTTP_ACCEPTED) {
            assert(e.offer==FC_HTTP_BUSY_SENT);
            ++refused;
        }
        size_t sleepers = life.timers.len - (listener.accepting &&
            slots[listener.id.slot].state == FC_LIFE_TIMER);
        if (sleepers > peak) peak = sleepers;
        if (e.completed) {
            assert(e.completed->phase==FC_HTTP_SENT);
            HttpBenchPeer *peer=e.completed->endpoint.args;
            assert(peer->args.terminals==1 && peer->args.result==606);
            peer->args=(ProbeArgs){0};
            finished++;
        }
    }
    assert(!poll.active && !life.worker.used.bytes && !life.worker.used.tasks);
    assert(!life.lanes.used && !life.deadlines.len && !life.timers.len);
    assert(fc_poll_close(&poll)==0 && close(fd)==0);
    if (fastc_net_reserve>=0) assert(close(fastc_net_reserve)==0);
    assert(peak <= N-1);
    printf("%zu %zu %zu %.3f\n", finished, refused, peak, (bench_cpu()-cpu)/1e6);
    return fc_rt_finish(0);
}
