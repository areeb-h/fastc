/* C2b: single-owner task lifecycle, independent of the clock and poller.
 * Composes the bounded C2a queues and reservation ledger. No heap allocation
 * in the engine; caller supplies separate arrays with capacity entries.
 * Scheduler, arrays and root ledgers must stay at stable addresses and
 * outlive every admitted task. The scheduler is not copyable or reentrant.
 * This slice is not yet connected to generated frames, HTTP or epoll.
 */
#ifndef FASTC_TASK_LIFECYCLE_H
#define FASTC_TASK_LIFECYCLE_H

#include "task_ready.h"
#include "task_timers.h"
#include "task_budget.h"
#include <stdlib.h>

typedef struct { size_t slot; uint64_t generation; } FcTaskId;
typedef struct { size_t slot; uint64_t ticket; } FcWaitId;

typedef enum {
    FC_LIFE_FREE, FC_LIFE_READY, FC_LIFE_RUNNING,
    FC_LIFE_TIMER, FC_LIFE_EVENT
} FcLifeState;

typedef void (*FcLifeDispose)(void *);

typedef struct {
    FcLifeState state;
    bool cancelled;
    uint64_t generation, wait_ticket;
    size_t free_next;
    void *frame;
    FcLifeDispose dispose;
    FcReservation reservation;
} FcLifeSlot;

typedef struct {
    FcReady ready;
    FcTimers timers;
    FcTaskBudget worker;
    FcLifeSlot *slots;
    size_t capacity, free_head, running, live;
    uint64_t sequence;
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
    *s = (FcLife){ .worker = { .limit = limit }, .slots = slots,
                   .capacity = capacity, .free_head = capacity ? 0 : SIZE_MAX,
                   .running = SIZE_MAX };
    fc_ready_init(&s->ready, ready, capacity);
    fc_timers_init(&s->timers, timers, heap, capacity);
    for (size_t i = 0; i < capacity; ++i)
        slots[i] = (FcLifeSlot){ .free_next = i + 1 < capacity ? i + 1 : SIZE_MAX };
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

/* Successful admission transfers frame ownership. On WAIT or IMPOSSIBLE
 * caller retains it. The cost must include the caller's full reservation;
 * computing and lending a descendant chain reserve is a later slice.
 * A dispose callback frees the frame only after the adapter has completed
 * normal or cancellation cleanup and taken any result. It must not call
 * into this scheduler, suspend, or destroy its backing storage. */
static inline FcAdmission fc_life_admit(FcLife *s, FcTaskBudget *root,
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
    s->free_head = slot->free_next;
    slot->generation = ++s->sequence;
    slot->frame = frame;
    slot->dispose = dispose;
    slot->cancelled = false;
    slot->free_next = SIZE_MAX;
    fc_life_enqueue(s, i);
    ++s->live;
    *id = (FcTaskId){ i, slot->generation };
    return FC_ADMIT_OK;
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

/* Cancellation is cooperative. A waiting frame becomes ready exactly once;
 * a running frame is marked for the adapter to observe. No frame is freed
 * by cancellation. Any poller registration must be retired by its adapter. */
static inline bool fc_life_cancel(FcLife *s, FcTaskId id) {
    if (!fc_life_valid(s, id)) return false;
    FcLifeSlot *slot = &s->slots[id.slot];
    if (slot->cancelled) return true;
    slot->cancelled = true;
    if (slot->state == FC_LIFE_TIMER) {
        fc_life_require(fc_timers_cancel(&s->timers, id.slot, slot->wait_ticket));
        fc_life_enqueue(s, id.slot);
    } else if (slot->state == FC_LIFE_EVENT) {
        fc_life_enqueue(s, id.slot);
    }
    return true;
}

/* The owner invokes this only after FC_DONE/FC_UNWOUND (or a terminal
 * typed failure) and after extracting the result. Completion cannot be
 * applied to a queued or waiting frame. Budget remains charged through
 * disposal. Only this operation returns the slot to the free list. */
static inline bool fc_life_finish(FcLife *s, FcTaskId id) {
    if (!fc_life_running(s, id)) return false;
    FcLifeSlot *slot = &s->slots[id.slot];
    slot->dispose(slot->frame);
    fc_life_require(fc_task_release(&slot->reservation));
    *slot = (FcLifeSlot){ .free_next = s->free_head };
    s->free_head = id.slot;
    s->running = SIZE_MAX;
    --s->live;
    return true;
}
#endif
