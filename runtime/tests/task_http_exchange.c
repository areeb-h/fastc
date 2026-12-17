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
    fc_task_sleep(1000000);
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
int main(void) {
    fc_out_init();
    fc_rt_init(true);
    http_exchange_cases();
    return fc_rt_finish(0);
}
