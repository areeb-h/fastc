/* Experimental single-worker HTTP admission boundary.
 * Caller owns stable request descriptors, root ledgers and arguments.
 * No allocation or socket ownership transfer on rejection.
 * Count roots independently of descendant task reservations.
 * Reap only after driver cleanup and lifecycle reservation release.
 */
#ifndef FASTC_TASK_HTTP_ADMISSION_H
#define FASTC_TASK_HTTP_ADMISSION_H
#include "task_driver.h"

typedef struct {
    size_t limit, active;
} FcHttpAdmission;

typedef struct {
    FcDrivenTask task;
    FcTaskId id;
    FcHttpAdmission *owner;
    FcLife *life;
} FcHttpRequest;

static inline FcAdmission fc_http_admit(FcHttpAdmission *gate, FcLife *life,
    FcTaskBudget *root, FcPermitBudget *lanes, FcTaskCost cost,
    size_t frame_size, FcHttpRequest *request, void *args,
    FcDriverStart start, FcDriverStep step, FcDriverTerminal terminal) {
    if (!gate || !life || !root || !request || request->owner ||
        request->task.active || !gate->limit ||
        gate->active>gate->limit) return FC_ADMIT_IMPOSSIBLE;
    if (gate->active==gate->limit) return FC_ADMIT_WAIT;
    FcTaskId id;
    FcAdmission rc=fc_driver_admit_lanes(life,root,lanes,cost,frame_size,
        &request->task,args,start,step,terminal,&id);
    if (rc==FC_ADMIT_OK) {
        request->id=id;
        request->owner=gate;
        request->life=life;
        ++gate->active;
    }
    return rc;
}

/* A WAIT is a temporary overload (HTTP 503); IMPOSSIBLE is a
 * configuration/adapter failure, not a retryable admission outcome.
 * Actual response serialization belongs to the HTTP transport. */
static inline bool fc_http_reap(FcHttpRequest *request) {
    if (!request || !request->owner || !request->life ||
        request->task.active || fc_life_valid(request->life,request->id) ||
        !request->owner->active) return false;
    --request->owner->active;
    request->owner=NULL;
    request->life=NULL;
    return true;
}
#endif
