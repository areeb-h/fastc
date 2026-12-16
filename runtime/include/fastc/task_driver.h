/* C2b: opt-in driver for the existing generated C1 frame ABI.
 * A stable caller-owned descriptor is admitted before starting its frame.
 * This slice supports ordinary C1 timer waits and cooperative yields only.
 * It does not implement child admission, asynchronous cleanup or I/O.
 * A single worker owns all callbacks, contexts and frame allocations.
 */
#ifndef FASTC_TASK_DRIVER_H
#define FASTC_TASK_DRIVER_H
#ifndef FC_TASK_FRAME_BUDGET
#error "The experimental scheduler driver requires FC_TASK_FRAME_BUDGET before task.h"
#endif
#include "task_context.h"
#include "task_lifecycle.h"

typedef void *(*FcDriverStart)(void *args);
typedef int (*FcDriverStep)(void *frame);
/* On DONE, extract the result and free the root (generated __take).
 * On UNWOUND, free the already-unwound root (generated __free).
 * The callback executes with the task's context active. It must not
 * suspend, reenter the scheduler, or retain the root frame. */
typedef void (*FcDriverTerminal)(void *args, void *frame, int status);

typedef struct {
    FcTaskContext context;
    FcDriverStart start;
    FcDriverStep step;
    FcDriverTerminal terminal;
    void *args, *frame;
    int status;
    size_t root_frame_bytes, peak_frame_bytes; /* retained after terminal cleanup */
    bool active;
} FcDrivenTask;

static inline void fc_driver_dispose(void *ptr) {
    FcDrivenTask *t = ptr;
    fc_life_require(t->active && t->frame &&
                    (t->status == FC_DONE || t->status == FC_UNWOUND));
    FcTaskScope scope;
    fc_life_require(fc_context_enter(&t->context, &scope));
    t->terminal(t->args, t->frame, t->status);
    t->frame = NULL;
    fc_life_require(fc_context_leave(&scope));
    t->peak_frame_bytes = t->context.frame_peak;
    fc_life_require(fc_context_dispose(&t->context));
    t->active = false;
}

/* Descriptor must be zero initialized or have completed a prior task.
 * Args must outlive the task, including cancellation before first step.
 * Failed admission invokes no callbacks and transfers no ownership.
 * A verified full chain cost is required from the caller. Root size is
 * checked before admission; nested allocation exceeding the reservation
 * is an internal invariant violation, not a recoverable task failure.
 */
static inline FcAdmission fc_driver_admit(FcLife *life, FcTaskBudget *root,
                                         FcTaskCost cost, size_t root_frame_size, FcDrivenTask *t,
                                         void *args, FcDriverStart start,
                                         FcDriverStep step,
                                         FcDriverTerminal terminal, FcTaskId *id) {
    if (!life || !t || t->active || !start || !step || !terminal ||
        fc_context_active || fc_task_state.depth || fc_scratch_depth() ||
        !fc_rt_al.fn) return FC_ADMIT_IMPOSSIBLE;
    size_t root_bytes;
    if (!root_frame_size || !fc_frame_rounded(root_frame_size, &root_bytes) ||
        cost.bytes == SIZE_MAX || root_bytes > cost.bytes) return FC_ADMIT_IMPOSSIBLE;
    FcAdmission rc = fc_life_admit(life, root, cost, t, fc_driver_dispose, id);
    if (rc != FC_ADMIT_OK) return rc;
    *t = (FcDrivenTask){ .start = start, .step = step, .terminal = terminal,
                        .args = args, .status = FC_WAIT, .root_frame_bytes = root_bytes,
                        .active = true };
    fc_context_init(&t->context, fc_rt_al);
    t->context.budgeted = true;
    t->context.frame_limit = cost.bytes;
    return FC_ADMIT_OK;
}

/* Dispatch one task. The lazy start is run even on cancellation before
 * first dispatch: the generated step must be allowed to unwind any
 * resources transferred into the new frame by __start.
 * Invalid transitions fail closed (not an apparent successful result).
 * The driver owns all slots of the lifecycle passed to this function.
 */
static inline bool fc_driver_dispatch(FcLife *life) {
    FcLifeRun run;
    if (!fc_life_dispatch(life, &run)) return false;
    FcDrivenTask *t = run.frame;
    fc_life_require(t->active && t->status == FC_WAIT);
    if (!t->frame) {
        FcTaskScope scope;
        fc_life_require(fc_context_enter(&t->context, &scope));
        t->frame = t->start(t->args);
        fc_life_require(t->frame != NULL);
        fc_life_require(fc_context_leave(&scope));
        fc_life_require(t->context.live == 1 && t->context.frame_bytes == t->root_frame_bytes);
    }
    t->status = fc_context_step(&t->context, t->step, t->frame, run.cancelled);
    if (t->status == FC_WAIT) {
        bool ok = t->context.timer
            ? fc_life_sleep(life, run.id, t->context.wake)
            : fc_life_yield(life, run.id);
        fc_life_require(ok);
    } else {
        fc_life_require(fc_life_finish(life, run.id));
    }
    return true;
}
#endif
