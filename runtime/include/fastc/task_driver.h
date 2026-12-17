/* C2b: opt-in driver for the existing generated C1 frame ABI.
 * A stable caller-owned descriptor is admitted before starting its frame.
 * This slice supports ordinary C1 timer waits and cooperative yields only.
 * An internal join hook can admit structured children between steps.
 * It does not implement language-level join lowering, cleanup waits or I/O.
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

/* Validate the lazy-start contract without transferring ownership. */
static inline bool fc_driver_prepare(FcDrivenTask *t, FcTaskCost cost,
                                     size_t root_frame_size, FcDriverStart start,
                                     FcDriverStep step, FcDriverTerminal terminal,
                                     size_t *root_bytes) {
    return t && !t->active && start && step && terminal &&
        !fc_context_active && !fc_task_state.depth && !fc_scratch_depth() &&
        fc_rt_al.fn && root_frame_size &&
        fc_frame_rounded(root_frame_size, root_bytes) &&
        cost.bytes != SIZE_MAX && *root_bytes <= cost.bytes;
}

static inline void fc_driver_initialize(FcDrivenTask *t, FcTaskCost cost,
                                         size_t root_bytes, void *args,
                                         FcDriverStart start, FcDriverStep step,
                                         FcDriverTerminal terminal) {
    *t = (FcDrivenTask){ .start = start, .step = step, .terminal = terminal,
                        .args = args, .status = FC_WAIT, .root_frame_bytes = root_bytes,
                        .active = true };
    fc_context_init(&t->context, fc_rt_al);
    t->context.budgeted = true;
    t->context.frame_limit = cost.bytes;
}

/* Descriptor must be zero initialized or have completed a prior task.
 * Failed admission invokes no callbacks and transfers no ownership.
 * The chain bound must include allocated slots and heap-frame bytes.
 * A nested allocation exceeding its reservation remains a fatal
 * invariant violation rather than a recoverable task failure. */
static inline FcAdmission fc_driver_admit_lanes(FcLife *life, FcTaskBudget *root,
                                         FcPermitBudget *lanes,
                                         FcTaskCost cost, size_t root_frame_size, FcDrivenTask *t,
                                         void *args, FcDriverStart start,
                                         FcDriverStep step,
                                         FcDriverTerminal terminal, FcTaskId *id) {
    size_t root_bytes;
    if (!life || !fc_driver_prepare(t, cost, root_frame_size, start, step, terminal, &root_bytes))
        return FC_ADMIT_IMPOSSIBLE;
    FcAdmission rc = fc_life_admit_lanes(life, root, lanes, cost, t, fc_driver_dispose, id);
    if (rc == FC_ADMIT_OK)
        fc_driver_initialize(t, cost, root_bytes, args, start, step, terminal);
    return rc;
}

static inline FcAdmission fc_driver_admit(FcLife *life, FcTaskBudget *root,
                                         FcTaskCost cost, size_t root_frame_size, FcDrivenTask *t,
                                         void *args, FcDriverStart start,
                                         FcDriverStep step, FcDriverTerminal terminal, FcTaskId *id) {
    return fc_driver_admit_lanes(life, root, NULL, cost, root_frame_size,
                                 t, args, start, step, terminal, id);
}

/* Admit a child using either the parent's precharged first-child loan
 * or an independent sibling reservation. This runs outside an active
 * frame context. The dormant parent's actual retained frame bytes are
 * unavailable to the loan. It cannot allocate again until all children
 * return, and the child has its own enforced byte ceiling.
 * Caller supplies stable args, descriptor and verified child chain.
 */
static inline FcAdmission fc_driver_join(FcLife *life, FcTaskId parent,
                                        bool first, FcTaskCost cost,
                                        size_t root_frame_size, FcDrivenTask *t,
                                        void *args, FcDriverStart start,
                                        FcDriverStep step, FcDriverTerminal terminal,
                                        FcTaskId *id) {
    size_t root_bytes;
    if (!life || !fc_life_valid(life, parent) ||
        !fc_driver_prepare(t, cost, root_frame_size, start, step, terminal, &root_bytes))
        return FC_ADMIT_IMPOSSIBLE;
    FcLifeSlot *p = &life->slots[parent.slot];
    if (p->dispose != fc_driver_dispose) return FC_ADMIT_IMPOSSIBLE;
    FcDrivenTask *owner = p->frame;
    if (!owner->active || !owner->frame || owner->status != FC_WAIT ||
        owner->context.timer || owner->context.cancelled)
        return FC_ADMIT_IMPOSSIBLE;
    FcAdmission rc = first
        ? fc_life_join_first(life, parent, owner->context.frame_bytes, cost,
                             t, fc_driver_dispose, id)
        : fc_life_join_extra(life, parent, cost, t, fc_driver_dispose, id);
    if (rc == FC_ADMIT_OK)
        fc_driver_initialize(t, cost, root_bytes, args, start, step, terminal);
    return rc;
}

/* Caller-owned immutable child descriptions. A cursor advances only
 * after ownership transfers. WAIT on an extra sibling leaves it pending;
 * after the admitted wave joins, the parent may submit the next wave
 * using its reserved first-child loan. No spin or global pending queue. */
typedef struct {
    FcTaskCost cost;
    size_t root_frame_size;
    FcDrivenTask *task;
    void *args;
    FcDriverStart start;
    FcDriverStep step;
    FcDriverTerminal terminal;
} FcDriverChild;

static inline FcAdmission fc_driver_join_wave(FcLife *life, FcTaskId parent,
    const FcDriverChild *children, size_t count, size_t *cursor) {
    if (!life || !cursor || *cursor >= count || !children ||
        !fc_life_running(life,parent)) return FC_ADMIT_IMPOSSIBLE;
    FcLifeSlot *p=&life->slots[parent.slot];
    if (p->dispose!=fc_driver_dispose || p->cancelled ||
        p->depth>=life->max_depth) return FC_ADMIT_IMPOSSIBLE;
    FcDrivenTask *owner=p->frame;
    FcTaskCost reserve=p->reservation.cost;
    if (!reserve.tasks || owner->context.frame_bytes>reserve.bytes)
        return FC_ADMIT_IMPOSSIBLE;
    FcTaskCost available={reserve.tasks-1,reserve.bytes-owner->context.frame_bytes};
    /* Validate the remaining descriptors before parking the parent.
     * A malformed later descriptor must not create a partial wave. */
    for (size_t i=*cursor;i<count;++i) {
        const FcDriverChild *c=&children[i];
        size_t bytes;
        if (!c->cost.tasks || !fc_task_cost_fits(c->cost,available) ||
            !fc_driver_prepare(c->task,c->cost,c->root_frame_size,
                c->start,c->step,c->terminal,&bytes))
            return FC_ADMIT_IMPOSSIBLE;
    }
    bool first=true;
    while (*cursor<count) {
        const FcDriverChild *c=&children[*cursor];
        FcTaskId id;
        FcAdmission rc=fc_driver_join(life,parent,first,c->cost,
            c->root_frame_size,c->task,c->args,c->start,c->step,c->terminal,&id);
        if (rc!=FC_ADMIT_OK) {
            /* Once a wave starts the parent is parked. Return the
             * failure to the adapter without losing admitted children. */
            return rc;
        }
        ++*cursor;
        first=false;
    }
    return FC_ADMIT_OK;
}

/* An opt-in boundary hook recognizes a join request in a suspended
 * frame's caller-owned arguments. It may atomically admit the first
 * child or leave the dispatch running (e.g. to deliver a typed failure
 * on the next step). It must not dispatch, block, or finish the parent.
 * A false result means ordinary FIFO yield. No hook runs on timer waits.
 */
typedef bool (*FcDriverJoinHook)(FcLife *, FcTaskId, FcDrivenTask *, void *);
/* A boundary adapter may park a frame on a registered I/O wait.
 * True requires a committed EVENT transition; false leaves it running.
 * Registration failures must be delivered by the adapter on resume. */
typedef bool (*FcDriverIoHook)(FcLife *, FcTaskId, FcDrivenTask *, void *);

/* Dispatch one task. The lazy start is run even on cancellation before
 * first dispatch: the generated step must be allowed to unwind any
 * resources transferred into the new frame by __start.
 * Invalid transitions fail closed (not an apparent successful result).
 * The driver owns all slots of the lifecycle passed to this function.
 */
static inline bool fc_driver_dispatch_hooks(FcLife *life, FcDriverJoinHook hook,
    FcDriverIoHook io, void *context) {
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
        if (t->context.timer) {
            fc_life_require(fc_life_sleep(life, run.id, t->context.wake));
        } else if (hook && hook(life, run.id, t, context)) {
            fc_life_require(fc_life_valid(life, run.id) &&
                            life->slots[run.id.slot].state == FC_LIFE_JOIN &&
                            life->running == SIZE_MAX);
        } else if (io && !run.cancelled && io(life, run.id, t, context)) {
            fc_life_require(fc_life_valid(life, run.id) &&
                            life->slots[run.id.slot].state == FC_LIFE_EVENT &&
                            life->running == SIZE_MAX);
        } else {
            fc_life_require(fc_life_yield(life, run.id));
        }
    } else {
        fc_life_require(fc_life_finish(life, run.id));
    }
    return true;
}
static inline bool fc_driver_dispatch_with_join(FcLife *life, FcDriverJoinHook hook, void *context) {
    return fc_driver_dispatch_hooks(life, hook, NULL, context);
}
static inline bool fc_driver_dispatch(FcLife *life) {
    return fc_driver_dispatch_with_join(life, NULL, NULL);
}
#endif
