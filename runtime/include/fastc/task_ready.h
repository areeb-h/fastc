/* C2a: bounded, indexed FIFO for scheduler readiness.
 * Single owner thread; caller owns storage for the queue lifetime.
 * O(1) enqueue, dequeue and cancellation, with no allocation or scan.
 * Each slot may be queued once. Tickets distinguish registrations; the
 * scheduler must never reuse a ticket for the same slot.
 * Internal only: not yet used by the production C1 run loop.
 */
#ifndef FASTC_TASK_READY_H
#define FASTC_TASK_READY_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t prev, next;
    uint64_t ticket; /* zero means absent */
} FcReadySlot;

typedef struct {
    FcReadySlot *slots;
    size_t head, tail, len, capacity;
} FcReady;

typedef struct {
    size_t slot;
    uint64_t ticket;
} FcReadyEvent;

static inline void fc_ready_init(FcReady *q, FcReadySlot *slots, size_t capacity) {
    *q = (FcReady){ .slots = slots, .head = SIZE_MAX, .tail = SIZE_MAX,
                    .capacity = capacity };
    for (size_t i = 0; i < capacity; ++i)
        slots[i] = (FcReadySlot){ .prev = SIZE_MAX, .next = SIZE_MAX };
}

static inline bool fc_ready_push(FcReady *q, size_t slot, uint64_t ticket) {
    if (slot >= q->capacity || !ticket || q->len == q->capacity ||
        q->slots[slot].ticket) return false;
    q->slots[slot] = (FcReadySlot){ .prev = q->tail, .next = SIZE_MAX,
                                    .ticket = ticket };
    if (q->tail == SIZE_MAX) q->head = slot;
    else q->slots[q->tail].next = slot;
    q->tail = slot;
    ++q->len;
    return true;
}

/* Internal unlink: slot is a live member. */
static inline void fc_ready_unlink(FcReady *q, size_t slot) {
    FcReadySlot s = q->slots[slot];
    if (s.prev == SIZE_MAX) q->head = s.next;
    else q->slots[s.prev].next = s.next;
    if (s.next == SIZE_MAX) q->tail = s.prev;
    else q->slots[s.next].prev = s.prev;
    q->slots[slot] = (FcReadySlot){ .prev = SIZE_MAX, .next = SIZE_MAX };
    --q->len;
}

static inline bool fc_ready_cancel(FcReady *q, size_t slot, uint64_t ticket) {
    if (slot >= q->capacity || !ticket || q->slots[slot].ticket != ticket)
        return false;
    fc_ready_unlink(q, slot);
    return true;
}

static inline bool fc_ready_pop(FcReady *q, FcReadyEvent *event) {
    if (!q->len) return false;
    const size_t slot = q->head;
    *event = (FcReadyEvent){ .slot = slot, .ticket = q->slots[slot].ticket };
    fc_ready_unlink(q, slot);
    return true;
}
#endif
