/* Execute C1-shaped stackless frames using the real runtime, switching
 * between multiple roots with live scratch arrays and child frames.
 * No generated-code or production scheduler change is implied by this test.
 */
#define _POSIX_C_SOURCE 200809L
#include "fastc/task_context.h"
#include "fastc/task_lifecycle.h"
#include <assert.h>
#include <stdio.h>

#define CAP 3
#define SPILL_COUNT 9000

typedef struct {
    uint32_t pc;
    usize mark;
    i64 value;
    i64 result;
} Child;

typedef struct {
    uint32_t pc;
    Child *child;
    usize mark;
    i64 value;
    i64 result;
    bool spill;
} Root;

static Child *child_start(i64 value) {
    Child *fc_fr = fc_frame_alloc(sizeof *fc_fr);
    *fc_fr = (Child){ .value = value };
    return fc_fr;
}

static int child_step(void *ptr) {
    Child *fc_fr = ptr;
    switch (fc_fr->pc) {
    case 0: break;
    case 1: goto resume;
    default: abort();
    }
    if (fc_task_cancelled()) FC_UNWIND();
    fc_fr->mark = fc_scratch_mark();
    fc_scratch_push(&fc_t_int, &fc_fr->value);
    fc_task_sleep(1);
    FC_SUSPEND(1);
resume:
    if (fc_task_cancelled()) {
        fc_scratch_unwind(fc_fr->mark);
        FC_UNWIND();
    }
    FcArr *values = fc_scratch_take(&fc_t_int, fc_fr->mark);
    assert(values->len == 1);
    fc_fr->result = ((i64 *)values->data)[0];
    fc_arr_release(values);
    return FC_DONE;
}

static int nested_direct(void *ptr) {
    i64 *value = ptr;
    assert(fc_task_state.depth == 2);
    *value += 1;
    return FC_DONE;
}

static int root_step(void *ptr) {
    Root *fc_fr = ptr;
    switch (fc_fr->pc) {
    case 0: break;
    case 1: goto resume;
    default: abort();
    }
    if (fc_task_cancelled()) FC_UNWIND();
    assert(fc_scratch_depth() == 0);
    fc_fr->mark = fc_scratch_mark();
    for (size_t i = 0; i < (fc_fr->spill ? SPILL_COUNT : 1); ++i)
        fc_scratch_push(&fc_t_int, &fc_fr->value);
    fc_fr->child = child_start(fc_fr->value);
resume:;
    int rc = child_step(fc_fr->child);
    if (rc == FC_WAIT) FC_SUSPEND(1);
    if (rc == FC_UNWOUND) {
        fc_frame_free(fc_fr->child, sizeof *fc_fr->child);
        fc_fr->child = NULL;
        fc_scratch_unwind(fc_fr->mark);
        FC_UNWIND();
    }
    assert(rc == FC_DONE);
    i64 value = fc_fr->child->result;
    fc_frame_free(fc_fr->child, sizeof *fc_fr->child);
    fc_fr->child = NULL;
    FcArr *values = fc_scratch_take(&fc_t_int, fc_fr->mark);
    assert(values->len == (fc_fr->spill ? SPILL_COUNT : 1));
    for (usize i = 0; i < values->len; ++i)
        assert(((i64 *)values->data)[i] == fc_fr->value);
    fc_arr_release(values);
    assert(fc_task_run(nested_direct, &value) == FC_DONE);
    fc_fr->result = value;
    return FC_DONE;
}

typedef struct {
    FcTaskContext context;
    Root *frame;
    int result_status;
    i64 result;
    unsigned drops;
} Task;

static void start(Task *t, i64 value, bool spill) {
    *t = (Task){ .result_status = -1 };
    fc_context_init(&t->context, fc_rt_al);
    FcTaskScope scope;
    assert(fc_context_enter(&t->context, &scope));
    t->frame = fc_frame_alloc(sizeof *t->frame);
    *t->frame = (Root){ .value = value, .spill = spill };
    assert(fc_context_leave(&scope));
    assert(t->context.live == 1);
    assert(!fc_context_dispose(&t->context));
}

/* Lifecycle owns the wrapper; terminal result extraction and root frame
 * free happen inside the same context, before reservation release. */
static void dispose(void *ptr) {
    Task *t = ptr;
    assert(t->drops == 0 && t->context.live == 1);
    assert(t->result_status == FC_DONE || t->result_status == FC_UNWOUND);
    FcTaskScope scope;
    assert(fc_context_enter(&t->context, &scope));
    if (t->result_status == FC_DONE) t->result = t->frame->result;
    fc_frame_free(t->frame, sizeof *t->frame);
    t->frame = NULL;
    assert(fc_context_leave(&scope));
    assert(fc_context_dispose(&t->context));
    ++t->drops;
}

static void run_one(FcLife *life, FcTaskId expected, int status) {
    FcLifeRun run;
    assert(fc_life_dispatch(life, &run));
    assert(run.id.slot == expected.slot && run.id.generation == expected.generation);
    Task *t = run.frame;
    int rc = fc_context_step(&t->context, root_step, t->frame, run.cancelled);
    assert(rc == status && fc_task_state.depth == 0 && !fc_context_active);
    assert(fc_scratch_depth() == 0 && fc_task_state.live == 0);
    if (rc == FC_WAIT) {
        assert(t->context.timer && t->context.live == 2 && t->context.scratch.depth == 2);
        assert(fc_life_sleep(life, run.id, t->context.wake));
    } else {
        t->result_status = rc;
        assert(fc_life_finish(life, run.id));
    }
}

static void interleave(bool cancel_spill) {
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root = { .limit = {CAP, 1024} };
    fc_life_init(&life, slots, ready, timers, heap, CAP, root.limit);
    Task a, b, c;
    start(&a, 11, cancel_spill);
    start(&b, 29, !cancel_spill);
    start(&c, 47, false);
    FcTaskId ai, bi, ci;
    assert(fc_life_admit(&life, &root, (FcTaskCost){1, 100}, &a, dispose, &ai) == FC_ADMIT_OK);
    assert(fc_life_admit(&life, &root, (FcTaskCost){1, 100}, &b, dispose, &bi) == FC_ADMIT_OK);
    assert(fc_life_admit(&life, &root, (FcTaskCost){1, 100}, &c, dispose, &ci) == FC_ADMIT_OK);
    assert(fc_life_cancel(&life, ci)); /* cancelled before first step */
    run_one(&life, ai, FC_WAIT);
    run_one(&life, bi, FC_WAIT);
    run_one(&life, ci, FC_UNWOUND);
    assert(a.context.scratch.frames != b.context.scratch.frames);
    assert(a.context.scratch.base != b.context.scratch.base);
    assert(fc_life_cancel(&life, ai)); /* nested scratch and child live */
    assert(fc_life_expire_one(&life, INT64_MAX));
    assert(!fc_life_expire_one(&life, INT64_MAX));
    run_one(&life, ai, FC_UNWOUND);
    run_one(&life, bi, FC_DONE);
    assert(b.result == 30 && a.drops == 1 && b.drops == 1 && c.drops == 1);
    assert(!life.live && !root.used.tasks && !root.used.bytes);
    assert(!life.worker.used.tasks && !life.worker.used.bytes);
    assert(!fc_task_state.cancelled && !fc_task_state.timer);
}

static void guards_and_outer_state(void) {
    FcTaskContext a, b;
    FcTaskScope scope, second;
    fc_context_init(&a, fc_rt_al);
    fc_context_init(&b, fc_rt_al);
    usize mark = fc_scratch_mark();
    i64 value = 123;
    fc_scratch_push(&fc_t_int, &value);
    assert(!fc_context_enter(&a, &scope)); /* active outer scratch */
    FcArr *arr = fc_scratch_take(&fc_t_int, mark);
    fc_arr_release(arr);
    FcRegion region = {0};
    fc_region_enter(&region);
    assert(!fc_context_enter(&a, &scope));
    fc_region_leave(&region);
    fc_task_state.cancelled = true;
    fc_task_state.live = 7;
    assert(fc_context_enter(&a, &scope));
    assert(!fc_task_cancelled() && !fc_task_state.live);
    assert(!fc_context_enter(&b, &second));
    assert(!fc_context_dispose(&a));
    fc_region_enter(&region);
    assert(!fc_context_leave(&scope));
    fc_region_leave(&region);
    assert(fc_context_leave(&scope));
    assert(fc_task_state.cancelled && fc_task_state.live == 7);
    fc_task_state.cancelled = false;
    fc_task_state.live = 0;
    assert(!fc_context_leave(&scope));
    assert(fc_context_dispose(&a) && fc_context_dispose(&b));
    assert(!fc_context_dispose(&a));
}

int main(void) {
    fc_rt_init(true);
    guards_and_outer_state();
    for (unsigned i = 0; i < 32; ++i) interleave(i % 2 == 0);
    /* Release the empty direct scratch cache as well for leak checking. */
    FcScratchState scratch = {0};
    fc_scratch_exchange(&scratch);
    fc_scratch_dispose(&scratch);
    puts("task contexts: 96 interleaved roots, nested calls, scratch spill, cancellation and cleanup passed");
    return fc_rt_finish(0);
}
