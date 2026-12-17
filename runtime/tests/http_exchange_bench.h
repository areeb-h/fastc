/* Single-owner Linux TCP measurement. Preconnect before timing. No
 * throughput assertions on shared CI. Every response is checked. */
#include <arpa/inet.h>
#include <sys/resource.h>

enum { HTTP_BENCH_MAX = 64 };
typedef struct {
    FcHttpExchange exchange;
    ProbeArgs args;
    unsigned char input[128];
    int client, server;
    int64_t admitted;
} HttpBenchPeer;

static const char bench_post[] =
    "POST /wait HTTP/1.1\r\nHost: localhost\r\nContent-Length: 3\r\nConnection: close\r\n\r\n100";
static const char bench_response[] =
    "HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n606";

static void *bench_start(void *args, const void *data, size_t n) {
    HttpBenchPeer *peer = args;
    assert(n == sizeof bench_post - 1 && !memcmp(data, bench_post, n));
    assert(fastc_http_body_end() - fastc_http_body_start() == 3);
    peer->args.input = 100;
    return probe_start(&peer->args);
}

static FcHttpReply bench_finish(void *args, void *frame, int status) {
    HttpBenchPeer *peer = args;
    probe_terminal(&peer->args, frame, status);
    assert(status == FC_DONE && peer->args.result == 606);
    return (FcHttpReply){bench_response, sizeof bench_response - 1};
}

static bool bench_clock(void *ctx, int64_t *now) {
    (void)ctx;
    *now = fc_task_now();
    return true;
}

static int64_t bench_cpu(void) {
    struct timespec ts;
    assert(clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts) == 0);
    return (int64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
}

static void bench_connect(HttpBenchPeer *peers, size_t count) {
    int listener = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
    assert(listener >= 0);
    struct sockaddr_in addr = { .sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK) };
    socklen_t len = sizeof addr;
    assert(bind(listener, (struct sockaddr *)&addr, len) == 0);
    assert(getsockname(listener, (struct sockaddr *)&addr, &len) == 0);
    assert(listen(listener, 1) == 0);
    for (size_t i = 0; i < count; ++i) {
        HttpBenchPeer *peer = &peers[i];
        peer->client = socket(AF_INET, SOCK_STREAM | SOCK_CLOEXEC, 0);
        assert(peer->client >= 0);
        assert(connect(peer->client, (struct sockaddr *)&addr, len) == 0);
        peer->server = accept(listener, NULL, NULL);
        assert(peer->server >= 0);
        size_t sent = 0;
        while (sent < sizeof bench_post - 1) {
            ssize_t n = send(peer->client, bench_post + sent,
                             sizeof bench_post - 1 - sent, MSG_NOSIGNAL);
            assert(n > 0);
            sent += (size_t)n;
        }
    }
    assert(close(listener) == 0);
}

static void bench_verify(HttpBenchPeer *peer) {
    assert(peer->args.starts == 1 && peer->args.terminals == 1);
    assert(peer->exchange.phase == FC_HTTP_SENT);
    assert(peer->exchange.rx.offset == sizeof bench_post - 1);
    assert(peer->exchange.tx.offset == sizeof bench_response - 1);
    assert(close(peer->server) == 0);
    char buf[sizeof bench_response];
    ssize_t n = recv(peer->client, buf, sizeof buf, MSG_WAITALL);
    assert(n == (ssize_t)sizeof bench_response - 1);
    assert(!memcmp(buf, bench_response, (size_t)n));
    assert(close(peer->client) == 0);
}

static int bench_compare(const void *a, const void *b) {
    int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return (x > y) - (x < y);
}

static void http_bench_batch(size_t count, size_t limit) {
    assert(count && count <= HTTP_BENCH_MAX && limit && limit <= count);
    HttpBenchPeer peers[HTTP_BENCH_MAX] = {0};
    FcLife life;
    FcLifeSlot slots[HTTP_BENCH_MAX];
    FcReadySlot ready[HTTP_BENCH_MAX];
    FcTimerSlot timers[HTTP_BENCH_MAX], deadlines[HTTP_BENCH_MAX];
    size_t heap[HTTP_BENCH_MAX], index[HTTP_BENCH_MAX];
    FcPoller poll;
    FcPollSlot polls[HTTP_BENCH_MAX];
    struct epoll_event events[HTTP_BENCH_MAX];
    int64_t latencies[HTTP_BENCH_MAX];
    FcHttpAdmission gate = {.limit = limit};
    FcHttpHandler h = {sizeof(PROBE_FRAME), chain_bytes(), fastc_http_scan,
                       bench_start, PROBE_STEP, bench_finish};
    FcTaskCost cost;
    assert(fc_http_chain_cost(&h, &cost) && cost.bytes <= SIZE_MAX / limit);
    fc_life_init(&life, slots, ready, timers, heap, limit, (FcTaskCost){limit, limit*cost.bytes});
    assert(fc_life_init_deadlines(&life, deadlines, index));
    assert(fc_life_limit_lanes(&life, limit));
    assert(fc_poll_init(&poll, &life, polls) == 0);
    bench_connect(peers, count);
    size_t admitted = 0, finished = 0, peak = 0, sleeping = 0;
    int64_t cpu = bench_cpu(), start = fc_task_now();
    while (finished < count) {
        while (admitted < count && gate.active < limit) {
            HttpBenchPeer *peer = &peers[admitted++];
            peer->admitted = fc_task_now();
            FcHttpEndpoint e = {.fd=peer->server, .input=peer->input, .input_cap=sizeof peer->input,
                .args=peer, .handler=h, .reply_cap=sizeof bench_response-1,
                .deadline=peer->admitted + INT64_C(5000000000)};
            assert(fc_http_offer(&poll, &gate, &peer->exchange, e, cost.bytes) == FC_HTTP_ACCEPTED);
        }
        FcHttpExchange *done;
        FcTurn turn = fc_http_turn(&poll, bench_clock, NULL, events, HTTP_BENCH_MAX, &done);
        assert(turn == FC_TURN_READY || turn == FC_TURN_WAITING || turn == FC_TURN_INTERRUPTED);
        if (life.timers.len > sleeping) sleeping = life.timers.len;
        if (!done) continue;
        assert(done->phase == FC_HTTP_SENT);
        HttpBenchPeer *peer = done->endpoint.args;
        latencies[finished++] = fc_task_now() - peer->admitted;
        if (done->request.task.peak_frame_bytes > peak) peak = done->request.task.peak_frame_bytes;
    }
    int64_t elapsed = fc_task_now() - start;
    cpu = bench_cpu() - cpu;
    assert(!gate.active && !life.live && !life.worker.used.bytes && !life.worker.used.tasks);
    assert(!life.timers.len && !life.deadlines.len && !life.lanes.used && !poll.active);
    assert(peak == cost.bytes && sleeping && sleeping <= limit);
    assert(fc_poll_close(&poll) == 0);
    for (size_t i = 0; i < count; ++i) bench_verify(&peers[i]);
    qsort(latencies, count, sizeof *latencies, bench_compare);
    struct rusage usage;
    assert(getrusage(RUSAGE_SELF, &usage) == 0);
    printf("TCP requests=%zu limit=%zu peak_sleepers=%zu wall_ms=%.3f cpu_ms=%.3f "
           "admitted_p50_ms=%.3f admitted_p99_ms=%.3f frame_bytes=%zu process_maxrss_KiB=%ld\n",
           count, limit, sleeping, elapsed/1e6, cpu/1e6, latencies[(count-1)/2]/1e6,
           latencies[(99*count-1)/100]/1e6, peak, usage.ru_maxrss);
    assert(fflush(stdout) == 0);
}

static void http_benchmark(void) {
    size_t slot = sizeof(FcLifeSlot) + sizeof(FcReadySlot) + 2*sizeof(FcTimerSlot) +
                  2*sizeof(size_t) + sizeof(FcPollSlot) + sizeof(struct epoll_event);
    printf("Per-slot bytes: exchange=%zu scheduler_tables=%zu. Excludes shared state, "
           "buffers, application data, allocator overhead and sockets.\n",
           sizeof(FcHttpExchange), slot);
    puts("Times exclude TCP setup and client verification. Percentiles start at admission.");
    http_bench_batch(4, 4); /* warm up */
    http_bench_batch(64, 1);
    http_bench_batch(64, 8);
    http_bench_batch(64, 64);
}
