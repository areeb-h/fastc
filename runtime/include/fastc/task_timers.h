/* C2a: bounded, indexed timer queue for the structured scheduler.
 * Single owner thread. Caller supplies two arrays of capacity slots;
 * neither queue operations nor cancellation allocate. A slot can have
 * at most one armed timer. Tickets identify individual registrations:
 * the caller must not reuse a ticket for a slot (including on wrap).
 * Timer expiry is driven by an injected monotonic timestamp, not a clock.
 * This is an internal building block; C1 does not use it yet.
 */
#ifndef FASTC_TASK_TIMERS_H
#define FASTC_TASK_TIMERS_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifndef FC_TIMER_ARITY
#define FC_TIMER_ARITY 2
#endif
#if FC_TIMER_ARITY != 2 && FC_TIMER_ARITY != 4
#error "Unsupported timer heap arity"
#endif

typedef struct {
    int64_t due;
    uint64_t ticket;
    size_t pos; /* SIZE_MAX means not armed */
} FcTimerSlot;

typedef struct {
    FcTimerSlot *slots;
    size_t *heap; /* indices into slots */
    size_t len, capacity;
} FcTimers;

typedef struct {
    size_t slot;
    uint64_t ticket;
    int64_t due;
} FcTimerEvent;

/* Caller owns storage for the entire queue lifetime. The two arrays
 * must not overlap. Zero capacity permits null storage. */
static inline void fc_timers_init(FcTimers *q, FcTimerSlot *slots,
                                  size_t *heap, size_t capacity) {
    *q = (FcTimers){ .slots = slots, .heap = heap, .capacity = capacity };
    for (size_t i = 0; i < capacity; ++i)
        slots[i] = (FcTimerSlot){ .pos = SIZE_MAX };
}

static inline bool fc_timers_less(const FcTimers *q, size_t a, size_t b) {
    const int64_t x = q->slots[a].due, y = q->slots[b].due;
    return x < y || (x == y && a < b);
}

static inline void fc_timers_place(FcTimers *q, size_t pos, size_t slot) {
    q->heap[pos] = slot;
    q->slots[slot].pos = pos;
}

static inline void fc_timers_up(FcTimers *q, size_t pos, size_t slot) {
    while (pos) {
        size_t parent = (pos - 1) / FC_TIMER_ARITY;
        if (!fc_timers_less(q, slot, q->heap[parent])) break;
        fc_timers_place(q, pos, q->heap[parent]);
        pos = parent;
    }
    fc_timers_place(q, pos, slot);
}

static inline void fc_timers_down(FcTimers *q, size_t pos, size_t slot) {
    while (q->len > 1 && pos <= (q->len - 2) / FC_TIMER_ARITY) {
        size_t child = pos * FC_TIMER_ARITY + 1;
        size_t count = q->len - child;
        if (count > FC_TIMER_ARITY) count = FC_TIMER_ARITY;
        size_t first = child;
        for (size_t k = 1; k < count; ++k)
            if (fc_timers_less(q, q->heap[first + k], q->heap[child]))
                child = first + k;
        if (!fc_timers_less(q, q->heap[child], slot)) break;
        fc_timers_place(q, pos, q->heap[child]);
        pos = child;
    }
    fc_timers_place(q, pos, slot);
}

/* Reject an invalid slot, zero ticket, duplicate registration or full
 * queue without changing state. A past deadline is legal and is ready
 * on the next poll. Equal deadlines have stable slot-index order. */
static inline bool fc_timers_arm(FcTimers *q, size_t slot,
                                 uint64_t ticket, int64_t due) {
    if (slot >= q->capacity || !ticket || q->len == q->capacity ||
        q->slots[slot].pos != SIZE_MAX) return false;
    q->slots[slot].due = due;
    q->slots[slot].ticket = ticket;
    fc_timers_up(q, q->len++, slot);
    return true;
}

/* Tighten an existing registration without removing it. Equal deadlines
 * are a no-op; stale tickets and extensions leave the queue unchanged. */
static inline bool fc_timers_tighten(FcTimers *q, size_t slot,
                                     uint64_t ticket, int64_t due) {
    if (slot >= q->capacity || !ticket) return false;
    FcTimerSlot *s = &q->slots[slot];
    if (s->pos == SIZE_MAX || s->ticket != ticket || due > s->due)
        return false;
    if (due == s->due) return true;
    s->due = due;
    fc_timers_up(q, s->pos, slot);
    return true;
}

/* Internal removal, given a live slot. Repair in either direction. */
static inline void fc_timers_remove(FcTimers *q, size_t slot) {
    const size_t pos = q->slots[slot].pos;
    const size_t last = q->heap[--q->len];
    q->slots[slot].pos = SIZE_MAX;
    q->slots[slot].ticket = 0;
    if (pos == q->len) return;
    if (pos && fc_timers_less(q, last, q->heap[(pos - 1) / FC_TIMER_ARITY]))
        fc_timers_up(q, pos, last);
    else
        fc_timers_down(q, pos, last);
}

/* A cancellation from an older registration must not remove its successor. */
static inline bool fc_timers_cancel(FcTimers *q, size_t slot, uint64_t ticket) {
    if (slot >= q->capacity || !ticket ||
        q->slots[slot].pos == SIZE_MAX ||
        q->slots[slot].ticket != ticket) return false;
    fc_timers_remove(q, slot);
    return true;
}

/* No sentinel deadline: INT64_MAX is a valid timestamp. */
static inline bool fc_timers_next(const FcTimers *q, int64_t *due) {
    if (!q->len) return false;
    *due = q->slots[q->heap[0]].due;
    return true;
}

static inline bool fc_timers_pop(FcTimers *q, int64_t now, FcTimerEvent *event) {
    if (!q->len) return false;
    size_t slot = q->heap[0];
    FcTimerSlot s = q->slots[slot];
    if (s.due > now) return false;
    *event = (FcTimerEvent){ .slot = slot, .ticket = s.ticket, .due = s.due };
    fc_timers_remove(q, slot);
    return true;
}

#endif
