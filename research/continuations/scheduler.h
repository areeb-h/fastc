#ifndef FC_RESEARCH_SCHEDULER_H
#define FC_RESEARCH_SCHEDULER_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef enum { FC_READY, FC_RUNNING, FC_WAITING, FC_DONE, FC_CANCELLED, FC_FAILED } fc_task_state;
typedef struct fc_task fc_task;
typedef void (*fc_step)(fc_task *, uint64_t);
typedef void (*fc_drop)(void *);
struct fc_task {
    fc_task_state state;
    uint32_t pc;
    uint64_t deadline;
    void *frame;
    fc_step step;
    fc_drop drop;
};
void fc_task_init(fc_task *, void *, fc_step, fc_drop);
bool fc_task_suspend(fc_task *, uint32_t, uint64_t);
bool fc_task_finish(fc_task *);
bool fc_task_fail(fc_task *);
bool fc_task_cancel(fc_task *);
bool fc_scheduler_run(fc_task *, size_t);
#endif
