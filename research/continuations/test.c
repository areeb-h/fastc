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
    printf("continuation lifecycle passed; task storage=%zu bytes\n", sizeof(fc_task));
}
