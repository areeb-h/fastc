/* C2a: per-worker admission accounting. Reservations are taken atomically
 * on the owner thread, never piecemeal. This is a ledger, not the chain
 * reserve analysis: the caller must supply the whole verified reservation.
 * Worker and root counters are charged together, or neither changes.
 * No dynamic allocation or synchronization. One live root ledger per root,
 * and each reservation token is returned exactly once to that ledger.
 * Not connected to C1 yet.
 */
#ifndef FASTC_TASK_BUDGET_H
#define FASTC_TASK_BUDGET_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t tasks, bytes;
} FcTaskCost;

typedef struct {
    FcTaskCost limit, used;
} FcTaskBudget;

typedef enum {
    FC_ADMIT_OK,
    FC_ADMIT_IMPOSSIBLE,
    FC_ADMIT_WAIT
} FcAdmission;

static inline bool fc_task_cost_fits(FcTaskCost cost, FcTaskCost limit) {
    return cost.tasks <= limit.tasks && cost.bytes <= limit.bytes;
}

static inline bool fc_task_budget_room(const FcTaskBudget *b, FcTaskCost cost) {
    return fc_task_cost_fits(b->used, b->limit) &&
           cost.tasks <= b->limit.tasks - b->used.tasks &&
           cost.bytes <= b->limit.bytes - b->used.bytes;
}

/* Root and worker must be distinct, initialized ledgers. A request that
 * cannot fit the worker's configured limit is impossible, not a waiter.
 * The HTTP caller decides whether a WAIT becomes immediate 503. */
static inline FcAdmission fc_task_reserve(FcTaskBudget *root,
                                            FcTaskBudget *worker,
                                            FcTaskCost cost) {
    if (root == worker || !cost.tasks ||
        !fc_task_cost_fits(cost, root->limit) ||
        !fc_task_cost_fits(cost, worker->limit))
        return FC_ADMIT_IMPOSSIBLE;
    if (!fc_task_budget_room(root, cost) || !fc_task_budget_room(worker, cost))
        return FC_ADMIT_WAIT;
    root->used.tasks += cost.tasks;
    root->used.bytes += cost.bytes;
    worker->used.tasks += cost.tasks;
    worker->used.bytes += cost.bytes;
    return FC_ADMIT_OK;
}

/* Reject underflow without changing either ledger. The caller is
 * responsible for reservation identity and single release; this aggregate
 * ledger cannot distinguish two reservations with equal costs. */
static inline bool fc_task_release(FcTaskBudget *root, FcTaskBudget *worker,
                                   FcTaskCost cost) {
    if (root == worker || !cost.tasks ||
        !fc_task_cost_fits(cost, root->used) ||
        !fc_task_cost_fits(cost, worker->used))
        return false;
    root->used.tasks -= cost.tasks;
    root->used.bytes -= cost.bytes;
    worker->used.tasks -= cost.tasks;
    worker->used.bytes -= cost.bytes;
    return true;
}
#endif
