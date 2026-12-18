/* C2b: isolated execution context for compiler-style C1 frames.
 * Internal opt-in adapter, not included by generated C yet. An owner
 * thread can enter one context at a time, only between direct C1 calls.
 * The worker allocator and frame free lists remain shared; regions must
 * be closed before suspension. Scratch ownership is exchanged, not copied.
 * Context storage must remain at a stable address until disposal.
 */
#ifndef FASTC_TASK_CONTEXT_H
#define FASTC_TASK_CONTEXT_H

#include "rt.h"
#include "task.h"

typedef struct {
    FcAlloc allocator; /* worker's initialized base allocator */
    FcScratchState scratch;
    size_t live;
#ifdef FC_TASK_FRAME_BUDGET
    bool budgeted;
    size_t frame_bytes, frame_limit, frame_peak;
#endif
    int64_t wake;
    bool timer, cancelled, initialized;
} FcTaskContext;

typedef struct {
    FcTaskContext *context;
    size_t outer_live;
#ifdef FC_TASK_FRAME_BUDGET
    bool outer_budgeted;
    size_t outer_frame_bytes, outer_frame_limit, outer_frame_peak;
#endif
    int64_t outer_wake;
    bool outer_timer, outer_cancelled;
} FcTaskScope;

static FcTaskContext *fc_context_active;

static inline bool fc_context_allocator_is(FcAlloc a) {
    return fc_rt_al.fn == a.fn && fc_rt_al.ctx == a.ctx;
}

/* Only initialize fresh storage, or storage successfully disposed.
 * The allocator argument is the worker base, captured outside regions. */
static inline void fc_context_init(FcTaskContext *c, FcAlloc allocator) {
    *c = (FcTaskContext){ .allocator = allocator, .initialized = true };
}

/* Use enter/leave around root __start, __step, __take and __free so
 * allocation accounting includes the root. Nested resumable calls run
 * within the same context. No context switch in a direct C1 run loop. */
static inline bool fc_context_enter(FcTaskContext *c, FcTaskScope *scope) {
    if (!c || !scope || !c->initialized || fc_context_active ||
        fc_task_state.depth || !c->allocator.fn ||
        !fc_context_allocator_is(c->allocator) || fc_scratch_depth())
        return false;
#ifdef FC_DEBUG
    if (fc_task_state.nchain) return false;
#endif
    *scope = (FcTaskScope){ .context = c, .outer_live = fc_task_state.live,
                            .outer_wake = fc_task_state.wake,
                            .outer_timer = fc_task_state.timer,
                            .outer_cancelled = fc_task_state.cancelled };
    fc_context_active = c;
    fc_task_state.live = c->live;
#ifdef FC_TASK_FRAME_BUDGET
    scope->outer_budgeted = fc_task_state.budgeted;
    scope->outer_frame_bytes = fc_task_state.frame_bytes;
    scope->outer_frame_limit = fc_task_state.frame_limit;
    scope->outer_frame_peak = fc_task_state.frame_peak;
    fc_task_state.budgeted = c->budgeted;
    fc_task_state.frame_bytes = c->frame_bytes;
    fc_task_state.frame_limit = c->frame_limit;
    fc_task_state.frame_peak = c->frame_peak;
#endif
    fc_task_state.wake = c->wake;
    fc_task_state.timer = c->timer;
    fc_task_state.cancelled = c->cancelled;
    /* Nested direct wrappers do not become new debug-injection roots. */
    fc_task_state.depth = 1;
    fc_scratch_exchange(&c->scratch);
    return true;
}

/* Refuse a suspended region or unmatched nested run loop. The caller
 * must treat failure as a worker invariant violation, not dispatch another
 * context. This function does not unwind a region or fabricate cleanup. */
static inline bool fc_context_leave(FcTaskScope *scope) {
    FcTaskContext *c = scope->context;
    if (!c || fc_context_active != c || fc_task_state.depth != 1 ||
        !fc_context_allocator_is(c->allocator))
        return false;
    fc_scratch_exchange(&c->scratch);
    c->live = fc_task_state.live;
#ifdef FC_TASK_FRAME_BUDGET
    c->frame_bytes = fc_task_state.frame_bytes;
    c->frame_peak = fc_task_state.frame_peak;
    fc_task_state.budgeted = scope->outer_budgeted;
    fc_task_state.frame_bytes = scope->outer_frame_bytes;
    fc_task_state.frame_limit = scope->outer_frame_limit;
    fc_task_state.frame_peak = scope->outer_frame_peak;
#endif
    c->wake = fc_task_state.wake;
    c->timer = fc_task_state.timer;
    c->cancelled = fc_task_state.cancelled;
    fc_task_state.live = scope->outer_live;
    fc_task_state.wake = scope->outer_wake;
    fc_task_state.timer = scope->outer_timer;
    fc_task_state.cancelled = scope->outer_cancelled;
    fc_task_state.depth = 0;
#ifdef FC_DEBUG
    /* The existing C1 debug injection is for direct roots only. C2
     * drives cancellation explicitly. Never retain another root's chain. */
    fc_task_state.nchain = 0;
#endif
    fc_context_active = NULL;
    *scope = (FcTaskScope){0};
    return true;
}

/* Called only after the lifecycle marks the frame runnable. The previous
 * timer has been consumed or cancelled by the scheduler. Cancellation is
 * sticky within a context, including nested resumable calls. The caller
 * handles FC_WAIT by arming c->wake if c->timer, or yielding otherwise.
 * FC_DONE/FC_UNWOUND leave result extraction and disposal to the caller.
 * Failed context transitions and invalid step results are internal bugs.
 */
static inline int fc_context_step(FcTaskContext *c, int (*step)(void *),
                                   void *frame, bool cancelled) {
    FcTaskScope scope;
    if (!step || !frame || !fc_context_enter(c, &scope)) abort();
    fc_task_state.timer = false;
    fc_task_state.cancelled |= cancelled;
    int rc = step(frame);
    if (!fc_context_leave(&scope)) abort();
    if (rc != FC_WAIT && rc != FC_DONE && rc != FC_UNWOUND) abort();
    if (rc != FC_WAIT && (c->timer || c->scratch.depth)) abort();
    if (rc == FC_WAIT && c->cancelled) abort(); /* cleanup waits not yet supported */
    return rc;
}

/* No implicit frame destruction or scratch unwinding. A completed context
 * has no live C1 allocations, timer, or open scratch frame. Release all
 * retained scratch heap memory, including the empty decoder's cache. */
static inline bool fc_context_dispose(FcTaskContext *c) {
    if (!c || !c->initialized || fc_context_active == c ||
        c->live || c->timer || c->scratch.depth) return false;
#ifdef FC_TASK_FRAME_BUDGET
    if (c->frame_bytes) return false;
#endif
    fc_scratch_dispose(&c->scratch);
    *c = (FcTaskContext){0};
    return true;
}
#endif
