/* Structured task trees: real poller, reserved physical slots and
 * completion ordering. Frames here are caller-owned test descriptors. */
#include "fastc/task_epoll.h"
#include <assert.h>
#include <stdio.h>
#include <sys/socket.h>

enum { CAP = 12 };
typedef struct Frame {
    struct Frame *parent;
    unsigned drops, remaining;
} Frame;

typedef struct {
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root, other;
    FcPollSlot poll_slots[CAP];
    FcPoller poll;
} Fixture;

static void dispose(void *ptr) {
    Frame *f = ptr;
    assert(!f->drops && !f->remaining);
    ++f->drops;
    if (f->parent) {
        assert(!f->parent->drops && f->parent->remaining);
        --f->parent->remaining;
    }
}

static void init(Fixture *f, size_t cap, size_t bytes) {
    *f = (Fixture){ .root = {.limit = {CAP, bytes}},
                    .other = {.limit = {CAP, bytes}} };
    fc_life_init(&f->life, f->slots, f->ready, f->timers, f->heap,
                 cap, (FcTaskCost){CAP,bytes});
    assert(f->life.worker.limit.tasks == cap);
    assert(fc_poll_init(&f->poll, &f->life, f->poll_slots) == 0);
}

static FcTaskId admit(Fixture *f, FcTaskBudget *root, Frame *frame, FcTaskCost cost) {
    FcTaskId id;
    assert(fc_life_admit(&f->life, root, cost, frame, dispose, &id) == FC_ADMIT_OK);
    return id;
}

static FcTaskId first(Fixture *f, FcTaskId parent, Frame *frame,
                      size_t own, FcTaskCost cost) {
    FcTaskId id;
    assert(fc_life_join_first(&f->life, parent, own, cost, frame, dispose, &id)
           == FC_ADMIT_OK);
    frame->parent = f->slots[parent.slot].frame;
    ++frame->parent->remaining;
    return id;
}

static FcTaskId extra(Fixture *f, FcTaskId parent, Frame *frame, FcTaskCost cost) {
    FcTaskId id;
    assert(fc_life_join_extra(&f->life, parent, cost, frame, dispose, &id)
           == FC_ADMIT_OK);
    frame->parent = f->slots[parent.slot].frame;
    ++frame->parent->remaining;
    return id;
}

static void dispatch(Fixture *f, FcTaskId id, bool cancelled) {
    FcLifeRun run;
    assert(fc_life_dispatch(&f->life, &run));
    assert(run.id.slot == id.slot && run.id.generation == id.generation);
    assert(run.cancelled == cancelled);
}

static void finish(Fixture *f, FcTaskId id) {
    assert(fc_life_finish(&f->life, id));
    assert(!fc_life_finish(&f->life, id));
}

static void empty(Fixture *f) {
    assert(!f->life.live && !f->life.ready.len && !f->life.timers.len);
    assert(!f->life.worker.used.tasks && !f->life.worker.used.bytes);
    assert(!f->root.used.tasks && !f->root.used.bytes);
    assert(!f->other.used.tasks && !f->other.used.bytes);
    assert(!f->poll.active && fc_poll_close(&f->poll) == 0);
}

static void full_chain(void) {
    Fixture f;
    init(&f, 4, 100);
    Frame a = {0}, b = {0}, c = {0}, d = {0}, e = {0};
    FcTaskId ai = admit(&f, &f.root, &a, (FcTaskCost){3,60});
    FcTaskId di = admit(&f, &f.other, &d, (FcTaskCost){1,40});
    FcTaskId rejected;
    assert(fc_life_admit(&f.life,&f.root,(FcTaskCost){1,0},&e,dispose,&rejected)
           == FC_ADMIT_WAIT); /* free physical slots are already reserved */
    dispatch(&f, ai, false);
    assert(fc_life_join_first(&f.life, ai, 40,(FcTaskCost){3,20},&e,dispose,&rejected)
           == FC_ADMIT_IMPOSSIBLE);
    assert(fc_life_running(&f.life, ai));
    FcTaskId bi = first(&f, ai, &b, 40, (FcTaskCost){2,20});
    assert(f.slots[ai.slot].state == FC_LIFE_JOIN);
    assert(!fc_life_finish(&f.life, ai));
    assert(fc_life_join_extra(&f.life, ai,(FcTaskCost){1,1},&e,dispose,&rejected)
           == FC_ADMIT_WAIT);
    dispatch(&f, di, false);
    assert(fc_life_sleep(&f.life,di,1));
    dispatch(&f, bi, false);
    FcTaskId ci = first(&f, bi, &c, 10, (FcTaskCost){1,10});
    assert(f.life.live == 4 && f.life.worker.used.tasks == 4);
    dispatch(&f, ci, false);
    finish(&f, ci);
    assert(!c.parent->drops && !a.drops);
    dispatch(&f, bi, false);
    finish(&f, bi);
    dispatch(&f, ai, false);
    finish(&f, ai);
    assert(a.drops && b.drops && c.drops && !d.drops && !e.drops);
    assert(fc_life_expire_one(&f.life,1));
    dispatch(&f,di,false);
    finish(&f,di);
    empty(&f);
}

static void cancel_tree(void) {
    Fixture f;
    init(&f, 6, 120);
    Frame a = {0}, b = {0}, c = {0}, d = {0}, other = {0}, unused = {0};
    FcTaskId ai = admit(&f,&f.root,&a,(FcTaskCost){3,60});
    FcTaskId oi = admit(&f,&f.other,&other,(FcTaskCost){1,10});
    dispatch(&f,ai,false);
    FcTaskId bi = first(&f,ai,&b,20,(FcTaskCost){2,40});
    FcTaskId di = extra(&f,ai,&d,(FcTaskCost){1,10});
    dispatch(&f,oi,false);
    assert(fc_life_sleep(&f.life,oi,5));
    dispatch(&f,bi,false);
    FcTaskId ci = first(&f,bi,&c,20,(FcTaskCost){1,20});
    dispatch(&f,di,false);
    int fd[2];
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_NONBLOCK|SOCK_CLOEXEC,0,fd)==0);
    assert(fc_poll_arm(&f.poll,di,fd[0],EPOLLIN)==0);
    uint64_t stale = fc_poll_token(&f.poll,di.slot);
    dispatch(&f,ci,false);
    assert(fc_life_sleep(&f.life,ci,100));
    assert(write(fd[1],"x",1)==1);
    assert(fc_poll_cancel(&f.poll,ai)==1);
    assert(fc_poll_cancel(&f.poll,ai)==1);
    assert(!f.poll.active && f.life.ready.len==2);
    assert(f.slots[ai.slot].state==FC_LIFE_JOIN && f.slots[bi.slot].state==FC_LIFE_JOIN);
    assert(!f.slots[oi.slot].cancelled && f.life.timers.len==1);
    assert(fc_poll_deliver(&f.poll,stale,EPOLLIN)==0);
    FcTaskId id;
    assert(fc_life_join_extra(&f.life,ai,(FcTaskCost){1,1},&unused,dispose,&id)
           == FC_ADMIT_IMPOSSIBLE);
    /* Source-order preorder marks b/c then d; the parent joins only
     * after both independently charged and lent children return. */
    dispatch(&f,ci,true); finish(&f,ci);
    dispatch(&f,di,true); finish(&f,di);
    dispatch(&f,bi,true); finish(&f,bi);
    dispatch(&f,ai,true); finish(&f,ai);
    assert(!fc_life_cancel(&f.life,ci));
    assert(fc_life_expire_one(&f.life,5));
    dispatch(&f,oi,false); finish(&f,oi);
    assert(close(fd[0])==0 && close(fd[1])==0);
    assert(!unused.drops);
    empty(&f);
}

/* Retirement failure during a subtree walk is not a successful
 * cancellation. Once the poller is destroyed the owner may drain the
 * partially marked tree; no parent is released before its descendants. */
static void failed_retirement(void) {
    Fixture f;
    init(&f, 3, 60);
    Frame a={0}, b={0}, c={0};
    FcTaskId ai=admit(&f,&f.root,&a,(FcTaskCost){2,40});
    dispatch(&f,ai,false);
    FcTaskId bi=first(&f,ai,&b,20,(FcTaskCost){1,20});
    FcTaskId ci=extra(&f,ai,&c,(FcTaskCost){1,20});
    dispatch(&f,bi,false);
    assert(fc_life_sleep(&f.life,bi,100));
    dispatch(&f,ci,false);
    int fd[2];
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_NONBLOCK|SOCK_CLOEXEC,0,fd)==0);
    assert(fc_poll_arm(&f.poll,ci,fd[0],EPOLLIN)==0);
    assert(close(fd[0])==0);
    assert(fc_poll_cancel(&f.poll,ai)==-1 && f.poll.poisoned);
    assert(f.slots[ai.slot].state==FC_LIFE_JOIN && f.slots[ai.slot].cancelled);
    assert(f.slots[bi.slot].state==FC_LIFE_READY && f.slots[bi.slot].cancelled);
    assert(f.slots[ci.slot].state==FC_LIFE_EVENT && !f.slots[ci.slot].cancelled);
    assert(!a.drops && !b.drops && !c.drops);
    assert(fc_poll_close(&f.poll)==0);
    assert(close(fd[1])==0);
    /* The closed poller can no longer deliver registrations. */
    assert(fc_life_cancel(&f.life,ai));
    dispatch(&f,bi,true); finish(&f,bi);
    dispatch(&f,ci,true); finish(&f,ci);
    dispatch(&f,ai,true); finish(&f,ai);
    assert(a.drops==1 && b.drops==1 && c.drops==1);
    assert(!f.life.live && !f.root.used.bytes && !f.life.worker.used.tasks);
}

/* Reuse all slots repeatedly; cancellation may target only a child,
 * or the entire parent tree. Parent is released after the last sibling
 * regardless of which child returns its loan first. */
static void repeated(void) {
    Fixture f;
    init(&f, CAP, 1000);
    FcTaskId old = {0};
    for (unsigned round=0; round<1000; ++round) {
        Frame a={0}, b={0}, c={0};
        FcTaskId ai=admit(&f,&f.root,&a,(FcTaskCost){2,40});
        assert(!fc_life_valid(&f.life,old));
        dispatch(&f,ai,false);
        f.life.max_depth=0;
        FcTaskId reject;
        assert(fc_life_join_first(&f.life,ai,20,(FcTaskCost){1,20},&b,dispose,&reject)
               == FC_ADMIT_IMPOSSIBLE);
        f.life.max_depth=16;
        FcTaskId bi=first(&f,ai,&b,20,(FcTaskCost){1,20});
        FcTaskId ci=extra(&f,ai,&c,(FcTaskCost){1,20});
        bool all=(round%2)==0;
        assert(fc_life_cancel(&f.life,all?ai:bi));
        dispatch(&f,bi,true); finish(&f,bi);
        assert(f.slots[ai.slot].state==FC_LIFE_JOIN && !a.drops);
        dispatch(&f,ci,all); finish(&f,ci);
        dispatch(&f,ai,all); finish(&f,ai);
        assert(a.drops==1 && b.drops==1 && c.drops==1);
        assert(!f.life.live && !f.life.worker.used.tasks && !f.life.worker.used.bytes);
        old=ai;
    }
    empty(&f);
}

static void limited_lanes(void) {
    Fixture f;
    init(&f, 6, 120);
    FcPermitBudget lanes={.limit=2}, other={.limit=1};
    assert(fc_life_limit_lanes(&f.life,2));
    Frame a={0}, b={0}, c={0}, d={0};
    FcTaskId ai, di, rejected;
    assert(fc_life_admit_lanes(&f.life,&f.root,&lanes,(FcTaskCost){2,40},&a,dispose,&ai)==FC_ADMIT_OK);
    assert(fc_life_admit_lanes(&f.life,&f.other,&other,(FcTaskCost){1,20},&d,dispose,&di)==FC_ADMIT_OK);
    assert(!fc_life_limit_lanes(&f.life,3));
    dispatch(&f,ai,false);
    FcTaskId bi=first(&f,ai,&b,20,(FcTaskCost){1,20});
    assert(f.life.lanes.used==2 && lanes.used==1);
    assert(fc_life_join_extra(&f.life,ai,(FcTaskCost){1,20},&c,dispose,&rejected)==FC_ADMIT_WAIT);
    assert(f.life.worker.used.tasks==3 && f.life.worker.used.bytes==60);
    dispatch(&f,di,false); finish(&f,di);
    FcTaskId ci=extra(&f,ai,&c,(FcTaskCost){1,20});
    assert(f.life.lanes.used==2 && lanes.used==2 && !other.used);
    assert(fc_life_cancel(&f.life,ai));
    dispatch(&f,bi,true); finish(&f,bi);
    assert(f.life.lanes.used==2);
    dispatch(&f,ci,true); finish(&f,ci);
    assert(f.life.lanes.used==1);
    dispatch(&f,ai,true); finish(&f,ai);
    assert(!f.life.lanes.used && !lanes.used);
    empty(&f);
}

static void deadline_tree(bool indexed) {
    Fixture f;
    init(&f,4,100);
    FcTimerSlot deadlines[CAP];
    size_t heap[CAP];
    if (indexed) assert(fc_life_init_deadlines(&f.life,deadlines,heap));
    for (unsigned round=0;round<1000;++round) {
        Frame a={0}, b={0}, c={0};
        FcTaskId ai=admit(&f,&f.root,&a,(FcTaskCost){2,40});
        dispatch(&f,ai,false);
        assert(fc_life_deadline(&f.life,ai,100));
        FcTaskId bi=first(&f,ai,&b,20,(FcTaskCost){1,20});
        FcTaskId ci=extra(&f,ai,&c,(FcTaskCost){1,20});
        assert(f.slots[bi.slot].deadline==100 && f.slots[ci.slot].deadline==100);
        assert(!f.slots[bi.slot].owns_deadline && !f.slots[ci.slot].owns_deadline);
        if (indexed) assert(f.life.deadlines.len==1);
        dispatch(&f,bi,false);
        assert(fc_life_deadline(&f.life,bi,100));
        if (indexed) assert(f.life.deadlines.len==1);
        assert(fc_life_deadline(&f.life,bi,50));
        assert(f.slots[bi.slot].owns_deadline);
        if (indexed) assert(f.life.deadlines.len==2);
        assert(fc_life_sleep(&f.life,bi,200));
        dispatch(&f,ci,false);
        assert(fc_life_sleep(&f.life,ci,200));
        assert(fc_life_expire_deadlines(&f.life,49,NULL,NULL));
        assert(!f.life.ready.len);
        assert(fc_life_expire_deadlines(&f.life,50,NULL,NULL));
        dispatch(&f,bi,true); finish(&f,bi);
        if (indexed) assert(f.life.deadlines.len==1);
        assert(!f.slots[ai.slot].cancelled && !f.slots[ci.slot].cancelled);
        assert(fc_life_expire_deadlines(&f.life,100,NULL,NULL));
        dispatch(&f,ci,true); finish(&f,ci);
        dispatch(&f,ai,true); finish(&f,ai);
        assert(!f.life.deadlines.len && !f.life.timers.len && !f.life.live);
        assert(a.drops==1 && b.drops==1 && c.drops==1);
    }
    empty(&f);
}

/* Independent flat deadline oracle: vary due times and explicit
 * cancellation, then compare every live task before draining. */
static void deadline_random(void) {
    Fixture f;
    init(&f,CAP,1000);
    FcTimerSlot deadlines[CAP];
    size_t heap[CAP];
    assert(fc_life_init_deadlines(&f.life,deadlines,heap));
    uint32_t rng=UINT32_C(0x8f314ca7);
    for (unsigned round=0;round<10000;++round) {
        Frame frames[CAP]={0};
        FcTaskId ids[CAP];
        int64_t due[CAP];
        bool cancelled[CAP]={0};
        for (size_t i=0;i<CAP;++i) {
            rng^=rng<<13; rng^=rng>>17; rng^=rng<<5;
            due[i]=(int64_t)(rng%32);
            ids[i]=admit(&f,&f.root,&frames[i],(FcTaskCost){1,16});
            dispatch(&f,ids[i],false);
            assert(fc_life_deadline(&f.life,ids[i],due[i]));
            assert(fc_life_sleep(&f.life,ids[i],100));
            if (rng&128) {
                assert(fc_life_cancel(&f.life,ids[i]));
                cancelled[i]=true;
            }
            /* Drain explicitly cancelled tasks before admitting another. */
            if (cancelled[i]) {
                dispatch(&f,ids[i],true);
                finish(&f,ids[i]);
            }
        }
        for (int64_t now=0;now<32;++now) {
            assert(fc_life_expire_deadlines(&f.life,now,NULL,NULL));
            size_t expected=0;
            for (size_t i=0;i<CAP;++i)
                if (!cancelled[i] && due[i]<=now) ++expected;
            assert(f.life.ready.len==expected);
            while (f.life.ready.len) {
                FcLifeRun run;
                assert(fc_life_dispatch(&f.life,&run) && run.cancelled);
                size_t i=0;
                while (i<CAP && (ids[i].slot!=run.id.slot ||
                       ids[i].generation!=run.id.generation)) ++i;
                assert(i<CAP && !cancelled[i] && due[i]<=now);
                cancelled[i]=true;
                finish(&f,run.id);
            }
        }
        assert(!f.life.live && !f.life.deadlines.len && !f.life.timers.len);
        for (size_t i=0;i<CAP;++i) assert(frames[i].drops==1);
    }
    empty(&f);
}

int main(void) {
    deadline_random();
    deadline_tree(false);
    deadline_tree(true);
    limited_lanes();
    full_chain();
    cancel_tree();
    failed_retirement();
    repeated();
    puts("task hierarchy: reserved slots, nested joins, subtree epoll cancellation and 1000 reuse rounds passed");
    return 0;
}
