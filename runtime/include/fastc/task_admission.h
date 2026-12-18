/* Optional single-owner root admission queue. Caller supplies storage.
 * Pending requests own descriptors, not allocated task frames. Strict FIFO
 * prevents small requests bypassing an older request. Never enqueue a
 * structured child here: its parent could otherwise deadlock on capacity.
 * Root ledgers and descriptors must outlive queued requests.
 */
#ifndef FASTC_TASK_ADMISSION_H
#define FASTC_TASK_ADMISSION_H
#include "task_lifecycle.h"

typedef struct {
    FcTaskBudget *root;
    FcPermitBudget *lanes;
    FcTaskCost cost;
    void *frame;
    FcLifeDispose dispose;
    uint64_t ticket;
} FcPendingAdmission;

typedef struct {
    FcPendingAdmission *items;
    size_t capacity, head, len;
    uint64_t sequence;
} FcAdmissionQueue;

static inline void fc_admission_init(FcAdmissionQueue *q, FcPendingAdmission *items,
                                      size_t capacity) {
    *q = (FcAdmissionQueue){.items=items,.capacity=capacity};
}

static inline size_t fc_admission_index(const FcAdmissionQueue *q, size_t offset) {
    size_t tail = q->capacity - q->head;
    return offset < tail ? q->head + offset : offset - tail;
}

/* OK transfers descriptor ownership to the queue. WAIT means queue full.
 * IMPOSSIBLE means invalid request or exhausted identity space. */
static inline FcAdmission fc_admission_push_lanes(FcAdmissionQueue *q, FcLife *life,
    FcTaskBudget *root, FcPermitBudget *lanes, FcTaskCost cost, void *frame, FcLifeDispose dispose,
    uint64_t *ticket) {
    if (!root || root == &life->worker || !frame || !dispose || !ticket ||
        (life->limited_lanes && (!lanes || lanes == &life->lanes ||
                                 !lanes->limit || !life->lanes.limit)) ||
        !cost.tasks || !life->capacity || life->sequence == UINT64_MAX ||
        q->sequence == UINT64_MAX ||
        !fc_task_cost_fits(cost,root->limit) ||
        !fc_task_cost_fits(cost,life->worker.limit)) return FC_ADMIT_IMPOSSIBLE;
    if (q->len == q->capacity) return FC_ADMIT_WAIT;
    size_t i = fc_admission_index(q,q->len++);
    *ticket = ++q->sequence;
    q->items[i] = (FcPendingAdmission){root,lanes,cost,frame,dispose,*ticket};
    return FC_ADMIT_OK;
}

static inline FcAdmission fc_admission_push(FcAdmissionQueue *q, FcLife *life,
    FcTaskBudget *root, FcTaskCost cost, void *frame, FcLifeDispose dispose,
    uint64_t *ticket) {
    return fc_admission_push_lanes(q,life,root,NULL,cost,frame,dispose,ticket);
}

/* Cancellation transfers the pending descriptor back to the caller.
 * No task disposal callback runs on a never-admitted descriptor.
 * O(n), bounded by configured queue capacity; stale tickets do nothing. */
static inline bool fc_admission_cancel(FcAdmissionQueue *q, uint64_t ticket,
                                       FcPendingAdmission *out) {
    if (!ticket || !out) return false;
    for (size_t i=0;i<q->len;++i) {
        if (q->items[fc_admission_index(q,i)].ticket != ticket) continue;
        *out = q->items[fc_admission_index(q,i)];
        for (size_t j=i+1;j<q->len;++j)
            q->items[fc_admission_index(q,j-1)] = q->items[fc_admission_index(q,j)];
        q->items[fc_admission_index(q,--q->len)] = (FcPendingAdmission){0};
        return true;
    }
    return false;
}

/* Try exactly one head. WAIT leaves queue and ownership unchanged.
 * OK transfers ownership to lifecycle. IMPOSSIBLE returns the rejected
 * descriptor to caller (limits may have changed since enqueue).
 * Empty queue returns WAIT. No hidden callbacks or busy retry loop. */
static inline FcAdmission fc_admission_pump(FcAdmissionQueue *q, FcLife *life,
    FcTaskId *id, FcPendingAdmission *out) {
    if (!id || !out) return FC_ADMIT_IMPOSSIBLE;
    if (!q->len) return FC_ADMIT_WAIT;
    FcPendingAdmission item = q->items[q->head];
    FcAdmission rc = fc_life_admit_lanes(life,item.root,item.lanes,item.cost,item.frame,item.dispose,id);
    if (rc == FC_ADMIT_WAIT) return rc;
    *out = item;
    q->items[q->head] = (FcPendingAdmission){0};
    q->head = q->head + 1 == q->capacity ? 0 : q->head + 1;
    --q->len;
    return rc;
}
#endif
