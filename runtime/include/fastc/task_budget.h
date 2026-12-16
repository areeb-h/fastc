/* C2a: per-worker admission accounting. Reservations are taken atomically
 * on the owner thread, never piecemeal. This is a ledger, not the chain
 * reserve analysis: the caller must supply the whole verified reservation.
 * Worker and root counters are charged together, or neither changes.
 * No dynamic allocation or synchronization. One live root ledger per root.
 * Tokens live in scheduler-owned slots: initialize to zero, never copy,
 * and never reuse or destroy a live token. Ledgers outlive their tokens.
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

typedef struct FcReservation {
    FcTaskBudget *root, *worker;
    FcTaskCost cost;
    /* First-child chain lending. The outermost token owns the charge;
     * a borrowed token owns a disjoint portion of its parent's reserve.
     * Stable addresses are mandatory until the last descendant returns. */
    struct FcReservation *parent, *child;
} FcReservation;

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
                                            FcTaskCost cost, FcReservation *token) {
    if (token->root || token->worker || token->parent || token->child ||
        root == worker || !cost.tasks ||
        !fc_task_cost_fits(cost, root->limit) ||
        !fc_task_cost_fits(cost, worker->limit))
        return FC_ADMIT_IMPOSSIBLE;
    if (!fc_task_budget_room(root, cost) || !fc_task_budget_room(worker, cost))
        return FC_ADMIT_WAIT;
    root->used.tasks += cost.tasks;
    root->used.bytes += cost.bytes;
    worker->used.tasks += cost.tasks;
    worker->used.bytes += cost.bytes;
    *token = (FcReservation){ .root = root, .worker = worker, .cost = cost };
    return FC_ADMIT_OK;
}

/* Lend a first child's entire reserve from a live parent's previously
 * charged chain. The parent's own allocated tasks/frames remain reserved.
 * No new aggregate charge and no admission wait: if the verified split
 * cannot fit, the caller's chain proof is invalid. An additional sibling
 * must use an independent fc_task_reserve instead.
 * One first child per live token, no reparenting or copying. The caller
 * separately lends the runnable permit and enforces generation/depth.
 */
static inline FcAdmission fc_task_lend(FcReservation *parent,
                                         FcTaskCost own, FcTaskCost cost,
                                         FcReservation *child) {
    if (!parent || !child || parent == child || !parent->root ||
        !parent->worker || parent->child || child->root || child->worker ||
        child->parent || child->child || !own.tasks || !cost.tasks ||
        !fc_task_cost_fits(own, parent->cost) ||
        cost.tasks > parent->cost.tasks - own.tasks ||
        cost.bytes > parent->cost.bytes - own.bytes)
        return FC_ADMIT_IMPOSSIBLE;
    *child = (FcReservation){ .root = parent->root, .worker = parent->worker,
                              .cost = cost, .parent = parent };
    parent->child = child;
    return FC_ADMIT_OK;
}

/* Reject duplicate release or an inconsistent ledger without changing
 * either ledger. A successful release consumes this slot's token.
 * The scheduler separately validates task generations before release. */
static inline bool fc_task_release(FcReservation *token) {
    FcTaskBudget *root = token->root, *worker = token->worker;
    FcTaskCost cost = token->cost;
    if (!root || !worker || root == worker || !cost.tasks || token->child ||
        !fc_task_cost_fits(cost, root->used) ||
        !fc_task_cost_fits(cost, worker->used))
        return false;
    if (token->parent) {
        FcReservation *parent = token->parent;
        if (parent == token || parent->child != token ||
            parent->root != root || parent->worker != worker ||
            !fc_task_cost_fits(cost, parent->cost))
            return false;
        parent->child = NULL;
        *token = (FcReservation){0};
        return true;
    }
    root->used.tasks -= cost.tasks;
    root->used.bytes -= cost.bytes;
    worker->used.tasks -= cost.tasks;
    worker->used.bytes -= cost.bytes;
    *token = (FcReservation){0};
    return true;
}
#endif
