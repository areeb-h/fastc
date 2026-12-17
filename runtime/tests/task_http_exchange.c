/* Standalone C1-shaped handler for the compiler-independent suite. The
 * generated suite runs the same socket cases with a real Fastc function. */
#define FC_TASK_FRAME_BUDGET
#include "fastc/task_driver.h"
#include <assert.h>

typedef struct {
    i64 input, result;
    unsigned starts, terminals;
    int status;
} ProbeArgs;
typedef struct { i64 n; unsigned sleeps; } ProbeFrame;
#define PROBE_FRAME ProbeFrame

static size_t chain_bytes(void) {
    size_t bytes;
    assert(fc_frame_rounded(sizeof(ProbeFrame), &bytes));
    return bytes;
}

static void *probe_start(void *ptr) {
    ProbeArgs *a = ptr;
    assert(!a->starts++);
    ProbeFrame *f = fc_frame_alloc(sizeof *f);
    *f = (ProbeFrame){ .n = a->input };
    return f;
}

static int probe_step(void *ptr) {
    ProbeFrame *f = ptr;
    if (fc_task_cancelled()) return FC_UNWOUND;
    if (f->sleeps++ == 3) return FC_DONE;
    int ms = f->n == 100 ? (f->sleeps == 1 ? 34 : 33) : 1;
    fc_task_sleep(ms * INT64_C(1000000));
    return FC_WAIT;
}
#define PROBE_STEP probe_step

static void probe_terminal(void *ptr, void *frame, int status) {
    ProbeArgs *a = ptr;
    ProbeFrame *f = frame;
    assert(a->starts == 1 && !a->terminals++);
    a->status = status;
    if (status == FC_DONE) a->result = 6 * f->n + 6;
    fc_frame_free(f, sizeof *f);
}

#include "http_exchange_cases.h"
#include "http_exchange_bench.h"
#include "http_listener_cases.h"
#include "http_worker_bench.h"
int main(int argc, char **argv) {
    fc_out_init();
    if (argc == 4 && !strcmp(argv[1], "http-worker")) {
        fc_rt_init(false);
        return bench_shared_worker(bench_descriptor(argv[2]), bench_descriptor(argv[3]));
    }
    if (argc == 2 && !strcmp(argv[1], "http-bench")) {
        fc_rt_init(false);
        puts("Standalone C fixture, three sleeps totalling 100 ms");
        http_benchmark();
        return fc_rt_finish(0);
    }
    assert(argc == 1);
    fc_rt_init(true);
    http_bench_batch(4, 4);
    http_exchange_cases();
    http_listener_cases();
    return fc_rt_finish(0);
}
