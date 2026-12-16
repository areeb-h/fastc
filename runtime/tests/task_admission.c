#include "fastc/task_admission.h"
#include <assert.h>
#include <stdio.h>

static void drop(void *p) { ++*(unsigned *)p; }

static void lane_queue(void) {
    FcLife life;
    FcLifeSlot slots[3];
    FcReadySlot ready[3];
    FcTimerSlot timers[3];
    size_t heap[3];
    FcTaskBudget root={.limit={3,100}};
    FcPermitBudget lanes={.limit=1};
    FcPendingAdmission items[2], out;
    FcAdmissionQueue q;
    fc_life_init(&life,slots,ready,timers,heap,3,root.limit);
    assert(fc_life_limit_lanes(&life,1));
    fc_admission_init(&q,items,2);
    for(unsigned round=0;round<1000;++round) {
        unsigned a=0,b=0;
        uint64_t ticket;
        FcTaskId id;
        FcLifeRun run;
        assert(fc_life_admit_lanes(&life,&root,&lanes,(FcTaskCost){1,10},&a,drop,&id)==FC_ADMIT_OK);
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,10},&b,drop,&ticket)==FC_ADMIT_IMPOSSIBLE);
        assert(fc_admission_push_lanes(&q,&life,&root,&lanes,(FcTaskCost){1,10},&b,drop,&ticket)==FC_ADMIT_OK);
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_WAIT);
        assert(q.len==1 && root.used.tasks==1 && root.used.bytes==10 && lanes.used==1);
        assert(fc_life_dispatch(&life,&run) && fc_life_finish(&life,run.id));
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_OK && out.ticket==ticket);
        assert(fc_life_dispatch(&life,&run) && fc_life_finish(&life,run.id));
        assert(a==1 && b==1 && !q.len && !life.live && !lanes.used && !life.lanes.used);
        assert(!root.used.tasks && !root.used.bytes);
    }
}

int main(void) {
    lane_queue();
    FcLife life;
    FcLifeSlot slots[2];
    FcReadySlot ready[2];
    FcTimerSlot timers[2];
    size_t heap[2];
    FcTaskBudget root = {.limit={2,100}};
    FcPendingAdmission items[3], out;
    FcAdmissionQueue q;
    fc_life_init(&life,slots,ready,timers,heap,2,root.limit);
    fc_admission_init(&q,items,3);
    uint64_t stale=0;
    for (unsigned round=0;round<10000;++round) {
        unsigned frames[5]={0};
        uint64_t a,b,c,d;
        FcTaskId id;
        FcLifeRun run;
        assert(fc_life_admit(&life,&root,(FcTaskCost){1,60},&frames[0],drop,&id)==FC_ADMIT_OK);
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,60},&frames[1],drop,&a)==FC_ADMIT_OK);
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frames[2],drop,&b)==FC_ADMIT_OK);
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frames[3],drop,&c)==FC_ADMIT_OK);
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frames[4],drop,&d)==FC_ADMIT_WAIT);
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_WAIT);
        assert(q.len==3 && life.live==1);
        assert(!fc_admission_cancel(&q,stale,&out));
        assert(fc_admission_cancel(&q,b,&out) && out.frame==&frames[2]);
        assert(!fc_admission_cancel(&q,b,&out));
        assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frames[4],drop,&d)==FC_ADMIT_OK);
        assert(fc_life_dispatch(&life,&run) && fc_life_finish(&life,run.id));
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_OK && out.ticket==a);
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_OK && out.ticket==c);
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_WAIT);
        assert(fc_life_dispatch(&life,&run) && run.frame==&frames[1] && fc_life_finish(&life,run.id));
        assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_OK && out.ticket==d);
        assert(fc_life_dispatch(&life,&run) && run.frame==&frames[3] && fc_life_finish(&life,run.id));
        assert(fc_life_dispatch(&life,&run) && run.frame==&frames[4] && fc_life_finish(&life,run.id));
        assert(!q.len && !life.live && !root.used.tasks && !root.used.bytes);
        assert(frames[0]==1 && frames[1]==1 && frames[2]==0 && frames[3]==1 && frames[4]==1);
        stale=d;
    }
    unsigned frame=0;
    uint64_t ticket;
    FcTaskId id;
    assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,101},&frame,drop,&ticket)==FC_ADMIT_IMPOSSIBLE);
    assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,100},&frame,drop,&ticket)==FC_ADMIT_OK);
    root.limit.bytes=99;
    assert(fc_admission_pump(&q,&life,&id,&out)==FC_ADMIT_IMPOSSIBLE && out.frame==&frame);
    assert(!q.len && !frame);
    q.sequence=UINT64_MAX;
    assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frame,drop,&ticket)==FC_ADMIT_IMPOSSIBLE);
    fc_admission_init(&q,NULL,0);
    assert(fc_admission_push(&q,&life,&root,(FcTaskCost){1,1},&frame,drop,&ticket)==FC_ADMIT_WAIT);
    puts("admission queue: FIFO overload, cancellation, wraparound and 10000 reuse rounds passed");
}
