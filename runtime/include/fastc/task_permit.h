/* Single-owner execution permits, independent of frame/slot accounting.
 * A permit represents one admitted execution lane, not a CPU thread.
 * A joining parent lends its lane to its first child; extra siblings
 * need another lane. Sleeping leaves retain their lanes. Stable tokens
 * and ledgers are mandatory; no copying or concurrent mutation.
 */
#ifndef FASTC_TASK_PERMIT_H
#define FASTC_TASK_PERMIT_H
#include "task_budget.h"

typedef struct { size_t limit, used; } FcPermitBudget;
typedef struct FcPermit {
    FcPermitBudget *root, *worker;
    struct FcPermit *parent, *child;
} FcPermit;

static inline bool fc_permit_empty(const FcPermit *p) {
    return p && !p->root && !p->worker && !p->parent && !p->child;
}

static inline FcAdmission fc_permit_take(FcPermitBudget *root,
                                         FcPermitBudget *worker, FcPermit *p) {
    if (!root || !worker || root == worker || !fc_permit_empty(p) ||
        !root->limit || !worker->limit) return FC_ADMIT_IMPOSSIBLE;
    if (root->used >= root->limit || worker->used >= worker->limit)
        return FC_ADMIT_WAIT;
    ++root->used;
    ++worker->used;
    *p = (FcPermit){.root=root,.worker=worker};
    return FC_ADMIT_OK;
}

static inline FcAdmission fc_permit_lend(FcPermit *parent, FcPermit *child) {
    if (!parent || !parent->root || !parent->worker ||
        parent->root == parent->worker || parent->child ||
        !parent->root->used || !parent->worker->used ||
        !fc_permit_empty(child)) return FC_ADMIT_IMPOSSIBLE;
    *child = (FcPermit){.root=parent->root,.worker=parent->worker,.parent=parent};
    parent->child=child;
    return FC_ADMIT_OK;
}

static inline bool fc_permit_return(FcPermit *p) {
    if (!p || !p->root || !p->worker || p->root == p->worker ||
        p->child || !p->root->used || !p->worker->used) return false;
    if (p->parent) {
        if (p->parent == p || p->parent->child != p ||
            p->parent->root != p->root || p->parent->worker != p->worker)
            return false;
        p->parent->child=NULL;
    } else {
        --p->root->used;
        --p->worker->used;
    }
    *p=(FcPermit){0};
    return true;
}
#endif
