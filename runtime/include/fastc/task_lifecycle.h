/* C2b: single-owner task lifecycle, independent of the clock and poller.
 * Composes the bounded C2a queues and reservation ledger. No heap allocation
 * in the engine; caller supplies separate arrays with capacity entries.
 * Scheduler, arrays and root ledgers must stay at stable addresses and
 * outlive every admitted task. The scheduler is not copyable or reentrant.
 * Internal scheduler API; production code generation remains unchanged.
 */
#ifndef FASTC_TASK_LIFECYCLE_H
#define FASTC_TASK_LIFECYCLE_H

#include "task_ready.h"
#include "task_timers.h"
#include "task_budget.h"
#include "task_permit.h"
#include <stdlib.h>

typedef struct { size_t slot; uint64_t generation; } FcTaskId;
typedef struct { size_t slot; uint64_t ticket; } FcWaitId;

typedef enum {
    FC_LIFE_FREE, FC_LIFE_READY, FC_LIFE_RUNNING,
    FC_LIFE_TIMER, FC_LIFE_EVENT, FC_LIFE_JOIN
} FcLifeState;

typedef void (*FcLifeDispose)(void *);

typedef struct {
    FcLifeState state;
    bool cancelled;
    bool has_deadline, owns_deadline;
    int64_t deadline;
    uint64_t generation, wait_ticket;
    size_t free_next;
    FcTaskId parent;
    size_t child_head, child_tail, sibling_prev, sibling_next, depth;
    void *frame;
    FcLifeDispose dispose;
    FcReservation reservation;
    FcPermit permit;
} FcLifeSlot;

typedef struct {
    FcReady ready;
    FcTimers timers;
    FcTimers deadlines;
    bool indexed_deadlines;
    FcTaskBudget worker;
    FcPermitBudget lanes;
    bool limited_lanes;
    FcLifeSlot *slots;
    size_t capacity, free_head, running, live;
    uint64_t sequence;
    size_t max_depth; /* root depth is zero */
} FcLife;

typedef struct {
    FcTaskId id;
    void *frame;
    bool cancelled;
} FcLifeRun;

/* Invariant failures are internal scheduler bugs, not ordinary admission
 * failures. Do not compile these checks out in optimized builds. */
static inline void fc_life_require(bool ok) {
    if (!ok) abort();
}

static inline void fc_life_init(FcLife *s, FcLifeSlot *slots,
                                FcReadySlot *ready, FcTimerSlot *timers,
                                size_t *heap, size_t capacity, FcTaskCost limit) {
    /* Reserved task slots must correspond to real backing storage:
     * an admitted first-child chain cannot wait for physical slots. */
    if (limit.tasks > capacity) limit.tasks = capacity;
    *s = (FcLife){ .worker = { .limit = limit }, .slots = slots,
                   .capacity = capacity, .free_head = capacity ? 0 : SIZE_MAX,
                   .running = SIZE_MAX, .max_depth = 16 };
    fc_ready_init(&s->ready, ready, capacity);
    fc_timers_init(&s->timers, timers, heap, capacity);
    for (size_t i = 0; i < capacity; ++i)
        slots[i] = (FcLifeSlot){ .free_next = i + 1 < capacity ? i + 1 : SIZE_MAX };
}

/* Separate storage: a task may have a sleep and a deadline simultaneously. */
static inline bool fc_life_init_deadlines(FcLife *s, FcTimerSlot *slots, size_t *heap) {
    if (s->live || (s->capacity && (!slots || !heap)) ||
        slots == s->timers.slots || heap == s->timers.heap) return false;
    fc_timers_init(&s->deadlines,slots,heap,s->capacity);
    s->indexed_deadlines=true;
    return true;
}

/* Configure before admission; zero lanes intentionally rejects work. */
static inline bool fc_life_limit_lanes(FcLife *s, size_t limit) {
    if (s->live) return false;
    s->limited_lanes = true;
    s->lanes = (FcPermitBudget){.limit=limit};
    return true;
}

/* Both task identities and individual wait registrations draw from a
 * strictly increasing ticket space. Exhaustion fails closed, never wraps. */
static inline bool fc_life_valid(const FcLife *s, FcTaskId id) {
    return id.slot < s->capacity && id.generation &&
           s->slots[id.slot].state != FC_LIFE_FREE &&
           s->slots[id.slot].generation == id.generation;
}

static inline bool fc_life_running(const FcLife *s, FcTaskId id) {
    return fc_life_valid(s, id) && s->running == id.slot &&
           s->slots[id.slot].state == FC_LIFE_RUNNING;
}

static inline void fc_life_enqueue(FcLife *s, size_t i) {
    FcLifeSlot *slot = &s->slots[i];
    fc_life_require(fc_ready_push(&s->ready, i, slot->generation));
    slot->state = FC_LIFE_READY;
    slot->wait_ticket = 0;
}

/* Publish only after the full reservation has been obtained. */
static inline void fc_life_publish(FcLife *s, size_t i, void *frame,
                                   FcLifeDispose dispose, FcTaskId *id) {
    FcLifeSlot *slot = &s->slots[i];
    fc_life_require(i == s->free_head && slot->state == FC_LIFE_FREE);
    s->free_head = slot->free_next;
    slot->generation = ++s->sequence;
    slot->frame = frame;
    slot->dispose = dispose;
    slot->free_next = SIZE_MAX;
    slot->child_head = slot->child_tail = SIZE_MAX;
    slot->sibling_prev = slot->sibling_next = SIZE_MAX;
    fc_life_enqueue(s, i);
    ++s->live;
    *id = (FcTaskId){ i, slot->generation };
}

/* Successful admission transfers frame ownership. On WAIT or IMPOSSIBLE
 * caller retains it. Cost includes every slot and frame byte reserved for
 * the first-child chain. Disposal must not reenter the scheduler. */
static inline FcAdmission fc_life_admit_lanes(FcLife *s, FcTaskBudget *root,
                                         FcPermitBudget *lanes,
                                         FcTaskCost cost, void *frame,
                                         FcLifeDispose dispose, FcTaskId *id) {
    if (!root || root == &s->worker || !frame || !dispose || !id ||
        !s->capacity || !cost.tasks || s->sequence == UINT64_MAX ||
        !fc_task_cost_fits(cost, root->limit) ||
        !fc_task_cost_fits(cost, s->worker.limit)) return FC_ADMIT_IMPOSSIBLE;
    if (s->free_head == SIZE_MAX) return FC_ADMIT_WAIT;
    size_t i = s->free_head;
    FcLifeSlot *slot = &s->slots[i];
    fc_life_require(slot->state == FC_LIFE_FREE);
    FcAdmission rc = fc_task_reserve(root, &s->worker, cost, &slot->reservation);
    if (rc != FC_ADMIT_OK) return rc;
    if (s->limited_lanes) {
        rc = fc_permit_take(lanes, &s->lanes, &slot->permit);
        if (rc != FC_ADMIT_OK) {
            fc_life_require(fc_task_release(&slot->reservation));
            return rc;
        }
    }
    fc_life_publish(s, i, frame, dispose, id);
    return FC_ADMIT_OK;
}

static inline FcAdmission fc_life_admit(FcLife *s, FcTaskBudget *root,
                                         FcTaskCost cost, void *frame,
                                         FcLifeDispose dispose, FcTaskId *id) {
    return fc_life_admit_lanes(s, root, NULL, cost, frame, dispose, id);
}

static inline void fc_life_link_child(FcLife *s, FcTaskId parent, FcTaskId child) {
    FcLifeSlot *p = &s->slots[parent.slot], *c = &s->slots[child.slot];
    c->parent = parent;
    c->has_deadline = p->has_deadline;
    c->deadline = p->deadline;
    /* The live ancestor enforces the inherited deadline for its subtree. */
    c->owns_deadline = false;
    c->depth = p->depth + 1;
    c->sibling_prev = p->child_tail;
    if (p->child_tail == SIZE_MAX) p->child_head = child.slot;
    else s->slots[p->child_tail].sibling_next = child.slot;
    p->child_tail = child.slot;
}

/* Atomically lend the first child's chain and suspend the parent at a
 * join. The parent's own retained frame bytes are supplied by the adapter
 * from its verified bound. Failure leaves the parent running and ownership
 * with the caller. No wait is possible for a correctly reserved chain:
 * the worker ledger includes its physical slots before the root starts. */
static inline FcAdmission fc_life_join_first(FcLife *s, FcTaskId parent,
                                              size_t own_bytes, FcTaskCost cost,
                                              void *frame, FcLifeDispose dispose,
                                              FcTaskId *id) {
    if (!fc_life_running(s, parent) || !frame || !dispose || !id ||
        s->sequence == UINT64_MAX) return FC_ADMIT_IMPOSSIBLE;
    FcLifeSlot *p = &s->slots[parent.slot];
    if (p->cancelled || p->child_head != SIZE_MAX ||
        p->depth >= s->max_depth || s->free_head == SIZE_MAX)
        return FC_ADMIT_IMPOSSIBLE;
    size_t i = s->free_head;
    FcLifeSlot *c = &s->slots[i];
    FcAdmission rc = fc_task_lend(&p->reservation, (FcTaskCost){1, own_bytes},
                                 cost, &c->reservation);
    if (rc != FC_ADMIT_OK) return rc;
    if (s->limited_lanes) {
        rc = fc_permit_lend(&p->permit, &c->permit);
        if (rc != FC_ADMIT_OK) {
            fc_life_require(fc_task_release(&c->reservation));
            return rc;
        }
    }
    fc_life_publish(s, i, frame, dispose, id);
    fc_life_link_child(s, parent, *id);
    p->state = FC_LIFE_JOIN;
    s->running = SIZE_MAX;
    return FC_ADMIT_OK;
}

/* Additional siblings take independent whole-chain charges. Only the
 * owner between dispatches may add them to a currently joining scope.
 * WAIT transfers nothing; the caller can try later or let the reserved
 * child finish. No implicit admission queue or stored arguments here. */
static inline FcAdmission fc_life_join_extra(FcLife *s, FcTaskId parent,
                                              FcTaskCost cost, void *frame,
                                              FcLifeDispose dispose, FcTaskId *id) {
    if (s->running != SIZE_MAX || !fc_life_valid(s, parent))
        return FC_ADMIT_IMPOSSIBLE;
    FcLifeSlot *p = &s->slots[parent.slot];
    if (p->state != FC_LIFE_JOIN || p->cancelled ||
        p->depth >= s->max_depth) return FC_ADMIT_IMPOSSIBLE;
    FcAdmission rc = fc_life_admit_lanes(s, p->reservation.root, p->permit.root, cost, frame, dispose, id);
    if (rc == FC_ADMIT_OK) fc_life_link_child(s, parent, *id);
    return rc;
}

/* At most one active dispatch. A task that yields goes to the FIFO tail. */
static inline bool fc_life_dispatch(FcLife *s, FcLifeRun *run) {
    if (s->running != SIZE_MAX) return false;
    FcReadyEvent event;
    if (!fc_ready_pop(&s->ready, &event)) return false;
    FcLifeSlot *slot = &s->slots[event.slot];
    fc_life_require(slot->state == FC_LIFE_READY && slot->generation == event.ticket);
    slot->state = FC_LIFE_RUNNING;
    s->running = event.slot;
    *run = (FcLifeRun){ { event.slot, event.ticket }, slot->frame, slot->cancelled };
    return true;
}

static inline bool fc_life_yield(FcLife *s, FcTaskId id) {
    if (!fc_life_running(s, id) || s->slots[id.slot].cancelled) return false;
    s->running = SIZE_MAX;
    fc_life_enqueue(s, id.slot);
    return true;
}

/* Cancelled frames cannot start another ordinary wait. A failed transition
 * leaves the dispatch running; the adapter must handle the failure and
 * unwind rather than lose the frame. Cleanup waits are not in this slice. */
static inline bool fc_life_sleep(FcLife *s, FcTaskId id, int64_t due) {
    if (!fc_life_running(s, id) || s->slots[id.slot].cancelled ||
        s->sequence == UINT64_MAX) return false;
    uint64_t ticket = ++s->sequence;
    fc_life_require(fc_timers_arm(&s->timers, id.slot, ticket, due));
    s->slots[id.slot].wait_ticket = ticket;
    s->slots[id.slot].state = FC_LIFE_TIMER;
    s->running = SIZE_MAX;
    return true;
}

static inline bool fc_life_wait(FcLife *s, FcTaskId id, FcWaitId *wait) {
    if (!wait || !fc_life_running(s, id) || s->slots[id.slot].cancelled ||
        s->sequence == UINT64_MAX) return false;
    uint64_t ticket = ++s->sequence;
    s->slots[id.slot].wait_ticket = ticket;
    s->slots[id.slot].state = FC_LIFE_EVENT;
    s->running = SIZE_MAX;
    *wait = (FcWaitId){ id.slot, ticket };
    return true;
}

/* A duplicate, cancelled or stale readiness event cannot enqueue a task,
 * including an old event for the same task's previous wait. */
static inline bool fc_life_wake(FcLife *s, FcWaitId wait) {
    if (wait.slot >= s->capacity || !wait.ticket) return false;
    FcLifeSlot *slot = &s->slots[wait.slot];
    if (slot->state != FC_LIFE_EVENT || slot->wait_ticket != wait.ticket)
        return false;
    fc_life_enqueue(s, wait.slot);
    return true;
}

static inline bool fc_life_expire_one(FcLife *s, int64_t now) {
    FcTimerEvent event;
    if (!fc_timers_pop(&s->timers, now, &event)) return false;
    FcLifeSlot *slot = &s->slots[event.slot];
    fc_life_require(slot->state == FC_LIFE_TIMER && slot->wait_ticket == event.ticket);
    fc_life_enqueue(s, event.slot);
    return true;
}

/* Cancellation never disposes a frame. Joining ancestors stay blocked
 * until every descendant has acknowledged cleanup. */
static inline void fc_life_cancel_one(FcLife *s, size_t i) {
    FcLifeSlot *slot = &s->slots[i];
    if (slot->cancelled) return;
    slot->cancelled = true;
    if (s->indexed_deadlines && slot->owns_deadline)
        fc_life_require(fc_timers_cancel(&s->deadlines,i,slot->generation));
    if (slot->state == FC_LIFE_TIMER) {
        fc_life_require(fc_timers_cancel(&s->timers, i, slot->wait_ticket));
        fc_life_enqueue(s, i);
    } else if (slot->state == FC_LIFE_EVENT) {
        fc_life_enqueue(s, i);
    }
}

typedef bool (*FcLifeBeforeCancel)(void *context, FcTaskId id);

/* Iterative preorder traversal of the bounded live tree. A poller hook
 * retires each registration BEFORE its task becomes runnable. Hooks may
 * not mutate the tree or dispatch. If a hook fails, the owner must stop
 * dispatching and tear down the failed poller. No rollback of cancellation.
 * Links cannot reference recycled slots because parents cannot finish
 * before all their children have finished and unlinked. */
static inline bool fc_life_cancel_tree(FcLife *s, FcTaskId id,
                                       FcLifeBeforeCancel before, void *context) {
    if (!fc_life_valid(s, id)) return false;
    size_t i = id.slot;
    for (;;) {
        FcLifeSlot *slot = &s->slots[i];
        if (!slot->cancelled) {
            FcTaskId current = {i, slot->generation};
            if (before && !before(context, current)) return false;
            fc_life_cancel_one(s, i);
        }
        if (slot->child_head != SIZE_MAX) {
            i = slot->child_head;
            continue;
        }
        while (i != id.slot && s->slots[i].sibling_next == SIZE_MAX) {
            FcTaskId parent = s->slots[i].parent;
            fc_life_require(fc_life_valid(s, parent));
            i = parent.slot;
        }
        if (i == id.slot) return true;
        i = s->slots[i].sibling_next;
    }
}

/* Caller validates the dispatch or admission state first. */
static inline bool fc_life_set_deadline(FcLife *s, FcTaskId id, int64_t due) {
    FcLifeSlot *slot=&s->slots[id.slot];
    if (slot->cancelled || slot->child_head != SIZE_MAX ||
        (slot->has_deadline && due > slot->deadline)) return false;
    if (slot->has_deadline && due == slot->deadline) return true;
    if (s->indexed_deadlines) {
        if (slot->owns_deadline)
            fc_life_require(fc_timers_tighten(&s->deadlines,id.slot,id.generation,due));
        else fc_life_require(fc_timers_arm(&s->deadlines,id.slot,id.generation,due));
    }
    slot->has_deadline=true;
    slot->owns_deadline=true;
    slot->deadline=due;
    return true;
}

/* Tighten a running scope before it creates children. Descendants
 * inherit the bound. Deadlines cannot be extended or cleared. */
static inline bool fc_life_deadline(FcLife *s, FcTaskId id, int64_t due) {
    return fc_life_running(s,id) && fc_life_set_deadline(s,id,due);
}

/* Include time in the initial ready queue. A newly accepted root can
 * expire before any frame starts. Never replace an existing deadline. */
static inline bool fc_life_root_deadline(FcLife *s, FcTaskId id, int64_t due) {
    if (!fc_life_valid(s,id)) return false;
    FcLifeSlot *slot = &s->slots[id.slot];
    return slot->state == FC_LIFE_READY && !slot->parent.generation &&
           !slot->has_deadline && fc_life_set_deadline(s,id,due);
}

/* Reference deadline sweep, bounded by physical capacity. The owner
 * supplies monotonic time and the same retirement hook as cancellation.
 * This is not the production timer index. */
static inline bool fc_life_expire_deadlines(FcLife *s, int64_t now,
                                         FcLifeBeforeCancel before, void *context) {
    if (s->indexed_deadlines) {
        int64_t due;
        while (fc_timers_next(&s->deadlines,&due) && due <= now) {
            size_t i=s->deadlines.heap[0];
            FcTaskId id={i,s->deadlines.slots[i].ticket};
            fc_life_require(fc_life_valid(s,id));
            if (!fc_life_cancel_tree(s,id,before,context)) return false;
        }
        return true;
    }
    for (size_t i=0;i<s->capacity;++i) {
        FcLifeSlot *slot=&s->slots[i];
        if (slot->state != FC_LIFE_FREE && slot->has_deadline &&
            slot->deadline <= now && !slot->cancelled &&
            !fc_life_cancel_tree(s,(FcTaskId){i,slot->generation},before,context))
            return false;
    }
    return true;
}

/* Only for trees with no outstanding kernel registrations. */
static inline bool fc_life_cancel(FcLife *s, FcTaskId id) {
    return fc_life_cancel_tree(s, id, NULL, NULL);
}

/* The owner invokes this only after FC_DONE/FC_UNWOUND (or a terminal
 * typed failure) and after extracting the result. Completion cannot be
 * applied to a queued or waiting frame. Budget remains charged through
 * disposal. Only this operation returns the slot to the free list. */
static inline bool fc_life_finish(FcLife *s, FcTaskId id) {
    if (!fc_life_running(s, id)) return false;
    FcLifeSlot *slot = &s->slots[id.slot];
    if (slot->child_head != SIZE_MAX || slot->reservation.child) return false;
    if (slot->permit.child) return false;
    slot->dispose(slot->frame);
    if (s->indexed_deadlines && slot->owns_deadline && !slot->cancelled)
        fc_life_require(fc_timers_cancel(&s->deadlines,id.slot,id.generation));
    if (s->limited_lanes) fc_life_require(fc_permit_return(&slot->permit));
    fc_life_require(fc_task_release(&slot->reservation));
    if (slot->parent.generation) {
        fc_life_require(fc_life_valid(s, slot->parent));
        FcLifeSlot *p = &s->slots[slot->parent.slot];
        fc_life_require(p->state == FC_LIFE_JOIN);
        if (slot->sibling_prev == SIZE_MAX) p->child_head = slot->sibling_next;
        else s->slots[slot->sibling_prev].sibling_next = slot->sibling_next;
        if (slot->sibling_next == SIZE_MAX) p->child_tail = slot->sibling_prev;
        else s->slots[slot->sibling_next].sibling_prev = slot->sibling_prev;
        if (p->child_head == SIZE_MAX) {
            fc_life_require(p->child_tail == SIZE_MAX && !p->reservation.child);
            fc_life_enqueue(s, slot->parent.slot);
        }
    }
    *slot = (FcLifeSlot){ .free_next = s->free_head };
    s->free_head = id.slot;
    s->running = SIZE_MAX;
    --s->live;
    return true;
}
#endif
