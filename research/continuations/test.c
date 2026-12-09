#include "scheduler.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned value; unsigned *drops; } frame;
static unsigned started, resumed;
static void destroy(void *ptr) {
    frame *f = ptr;
    ++*f->drops;
    free(f);
}
static void step(fc_task *t, uint64_t now) {
    frame *f = t->frame;
    if (t->pc == 0) {
        ++started;
        f->value += 7;
        assert(fc_task_suspend(t, 1, now + UINT64_C(20000000)));
    } else {
        assert(t->pc == 1);
        assert(started == 3);
        assert(f->value == 42);
        ++resumed;
        assert(fc_task_finish(t));
        assert(!fc_task_finish(t));
    }
}
static void cancel_waiter(fc_task *t, uint64_t now) {
    (void)now;
    fc_task *waiting = t->frame;
    assert(waiting->state == FC_WAITING);
    assert(fc_task_cancel(waiting));
    assert(!fc_task_cancel(waiting));
    assert(fc_task_finish(t));
}

static void verify_waiting_cancellation(void) {
    unsigned drops = 0;
    fc_task tasks[2];
    frame *f = malloc(sizeof *f);
    assert(f);
    *f = (frame){35, &drops};
    fc_task_init(&tasks[0], f, step, destroy);
    fc_task_init(&tasks[1], &tasks[0], cancel_waiter, NULL);
    assert(fc_scheduler_run(tasks, 2));
    assert(tasks[0].state == FC_CANCELLED);
    assert(tasks[0].frame == NULL);
    assert(drops == 1);
    assert(fc_scheduler_run(tasks, 2));
    assert(drops == 1);
}

static void fail_step(fc_task *t, uint64_t now) {
    (void)now;
    assert(fc_task_fail(t));
    assert(!fc_task_fail(t));
    assert(!fc_task_finish(t));
    assert(!fc_task_cancel(t));
}
static void verify_failure_cleanup(void) {
    unsigned drops = 0;
    frame *f = malloc(sizeof *f);
    assert(f);
    *f = (frame){42, &drops};
    fc_task task;
    fc_task_init(&task, f, fail_step, destroy);
    assert(fc_scheduler_run(&task, 1));
    assert(task.state == FC_FAILED && task.frame == NULL && drops == 1);
    assert(fc_scheduler_run(&task, 1) && drops == 1);
}

int main(void) {
    unsigned drops = 0;
    fc_task tasks[4];
    for (size_t i = 0; i < 4; ++i) {
        frame *f = malloc(sizeof *f);
        assert(f);
        *f = (frame){35, &drops};
        fc_task_init(&tasks[i], f, step, destroy);
    }
    assert(fc_task_cancel(&tasks[3]));
    assert(!fc_task_cancel(&tasks[3]));
    assert(!fc_task_suspend(&tasks[3], 1, 0));
    assert(fc_scheduler_run(tasks, 4));
    assert(started == 3 && resumed == 3 && drops == 4);
    assert(fc_scheduler_run(tasks, 4));
    assert(drops == 4);
    verify_waiting_cancellation();
    verify_failure_cleanup();
    printf("continuation lifecycle passed; task storage=%zu bytes\n", sizeof(fc_task));
}
