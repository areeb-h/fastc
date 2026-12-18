/* Appended to real C emitted by fastc explain-c. The runner binds
 * PROBE to the compiler's generated function name (not a hand-written
 * replacement). Both optimized and FC_DEBUG configurations are tested. */
#include "fastc/task_driver.h"
#include "fastc/task_epoll.h"
#include "fastc/task_http_admission.h"
#include "fastc/task_http_io.h"
#include <sys/socket.h>
#include <assert.h>

#define FC_CAT_IMPL(a, b) a##b
#define FC_CAT(a, b) FC_CAT_IMPL(a, b)
#define PROBE_START FC_CAT(PROBE, __start)
#define PROBE_STEP FC_CAT(PROBE, __step)
#define PROBE_TAKE FC_CAT(PROBE, __take)
#define PROBE_FREE FC_CAT(PROBE, __free)
#define PROBE_FRAME FC_CAT(PROBE, __frame)
#define NAP_FRAME FC_CAT(NAP, __frame)
#define PROBE_INDEX FC_CAT(PROBE, __chain_index)
#define NAP_INDEX FC_CAT(NAP, __chain_index)

typedef struct {
    i64 input, result;
    unsigned starts, terminals;
    int status;
} ProbeArgs;

static void *probe_start(void *ptr) {
    ProbeArgs *a = ptr;
    assert(a->starts == 0);
    ++a->starts;
    return PROBE_START(a->input);
}

static void probe_terminal(void *ptr, void *frame, int status) {
    ProbeArgs *a = ptr;
    assert(a->starts == 1 && a->terminals == 0);
    ++a->terminals;
    a->status = status;
    if (status == FC_DONE) a->result = PROBE_TAKE(frame);
    else {
        assert(status == FC_UNWOUND);
        PROBE_FREE(frame);
    }
}

static size_t bounds[FC_CHAIN_COUNT];

static size_t fixture_chain_bytes(void) {
    size_t root, child;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root));
    assert(fc_frame_rounded(sizeof(NAP_FRAME), &child));
#ifdef SLEEP_FRAME
    size_t sleep;
    assert(fc_frame_rounded(sizeof(SLEEP_FRAME), &sleep));
    child += sleep;
#endif
    return root + child;
}

static size_t chain_bytes(void) {
    assert(bounds[PROBE_INDEX] != SIZE_MAX);
    return bounds[PROBE_INDEX];
}

#include "http_exchange_cases.h"
#include "http_exchange_bench.h"
#include "http_listener_cases.h"
#include "http_worker_bench.h"

static FcAdmission admit_probe(FcLife *life, FcTaskBudget *root, FcPermitBudget *lanes,
                                FcDrivenTask *task, ProbeArgs *args, FcTaskId *id) {
    /* Compiler-produced bound; the fixture independently checks it
     * against the exact layouts and live allocations. */
    return fc_driver_admit_lanes(life, root, lanes, (FcTaskCost){1, chain_bytes()}, sizeof(PROBE_FRAME), task, args,
                           probe_start, PROBE_STEP, probe_terminal, id);
}

static void probe_round(bool limited) {
    enum { CAP = 3 };
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root = { .limit = {CAP, CAP * chain_bytes()} };
    fc_life_init(&life, slots, ready, timers, heap, CAP, root.limit);
    FcPermitBudget lanes = {.limit=CAP};
    if (limited) assert(fc_life_limit_lanes(&life,CAP));
    FcDrivenTask tasks[4] = {0};
    ProbeArgs args[4] = {{.input=7}, {.input=11}, {.input=13}, {.input=17}};
    FcTaskId ids[4];
    for (size_t i = 0; i < CAP; ++i)
        assert(admit_probe(&life, &root, &lanes, &tasks[i], &args[i], &ids[i]) == FC_ADMIT_OK);
    assert(admit_probe(&life, &root, &lanes, &tasks[3], &args[3], &ids[3]) == FC_ADMIT_WAIT);
    assert(!tasks[3].active && !args[3].starts && !args[3].terminals);
    for (size_t i = 0; i < CAP; ++i)
        assert(!args[i].starts && !tasks[i].frame && !tasks[i].context.live);

    /* Cancel before any generated step, then cancel another while its
     * owned Block and nested frame survive a real sleep suspension. */
    assert(fc_life_cancel(&life, ids[2]));
    assert(fc_driver_dispatch(&life));
    assert(fc_driver_dispatch(&life));
#ifdef SLEEP_FRAME
    assert(tasks[0].context.live == 3 && tasks[1].context.live == 3);
#else
    assert(tasks[0].context.live == 2 && tasks[1].context.live == 2);
#endif
    assert(tasks[0].context.frame_bytes == chain_bytes());
    assert(tasks[1].context.frame_bytes == chain_bytes());
    assert(tasks[0].context.frame_peak == chain_bytes());
    assert(life.worker.used.bytes == CAP * chain_bytes());
    assert(fc_driver_dispatch(&life));
    assert(args[2].status == FC_UNWOUND && args[2].terminals == 1);
    assert(!tasks[2].active && !tasks[2].context.initialized);
    size_t root_bytes;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root_bytes));
    assert(tasks[2].peak_frame_bytes == root_bytes);
    assert(fc_life_cancel(&life, ids[0]));
    assert(admit_probe(&life, &root, &lanes, &tasks[3], &args[3], &ids[3]) == FC_ADMIT_OK);
    assert(ids[3].slot == ids[2].slot && ids[3].generation != ids[2].generation);
    assert(!fc_life_cancel(&life, ids[2]));

    /* Deterministic timer delivery: no timing assumption or wall-clock
     * benchmark. Each loop makes progress or fails within 32 turns. */
    for (unsigned turn = 0; life.live && turn < 32; ++turn) {
        while (fc_life_expire_one(&life, INT64_MAX)) {}
        while (fc_driver_dispatch(&life)) {}
    }
    assert(!life.live && !life.ready.len && !life.timers.len);
    assert(!root.used.tasks && !root.used.bytes);
    assert(!life.worker.used.tasks && !life.worker.used.bytes);
    assert(!lanes.used && !life.lanes.used);
    assert(args[0].status == FC_UNWOUND);
    assert(tasks[0].peak_frame_bytes == chain_bytes());
    assert(tasks[1].peak_frame_bytes == chain_bytes());
    assert(tasks[3].peak_frame_bytes == chain_bytes());
    assert(args[1].status == FC_DONE && args[1].result == 6 * args[1].input + 6);
    assert(args[3].status == FC_DONE && args[3].result == 6 * args[3].input + 6);
    for (size_t i = 0; i < 4; ++i) {
        assert(args[i].starts == 1 && args[i].terminals == 1);
        assert(!tasks[i].active && !tasks[i].frame && !tasks[i].context.initialized);
    }
    assert(!fc_task_state.live && !fc_task_state.depth && !fc_context_active);
    assert(!fc_task_state.cancelled && !fc_task_state.timer && !fc_scratch_depth());
}

/* A manual parent adapter issues a structured join at a C1 suspension
 * boundary. Its children are actual generated PROBE frames. This is
 * integration coverage, not a claim that Fastc emits parallel syntax. */
typedef struct {
    FcDrivenTask child[2];
    ProbeArgs args[2];
    FcTaskId ids[2];
    unsigned terminals;
    int status;
    i64 result;
    bool impossible;
    bool waves;
    size_t cursor;
} JoinArgs;

typedef struct {
    uint32_t pc;
    JoinArgs *args;
} JoinFrame;

static void *join_start(void *ptr) {
    JoinFrame *f = fc_frame_alloc(sizeof *f);
    *f = (JoinFrame){ .args = ptr };
    return f;
}

static int join_step(void *ptr) {
    JoinFrame *f = ptr;
    JoinArgs *a = f->args;
    if (fc_task_cancelled()) {
        if (f->pc && !a->impossible)
            assert(a->args[0].terminals && ((a->waves && a->cursor==1) || a->args[1].terminals));
        return FC_UNWOUND;
    }
    if (!f->pc) {
        f->pc = 1;
        return FC_WAIT;
    }
    if (a->impossible) {
        assert(!a->args[0].starts && !a->args[1].starts);
        return FC_DONE;
    }
    if (a->waves && a->cursor<2) return FC_WAIT;
    assert(a->args[0].terminals == 1 && a->args[1].terminals == 1);
    assert(a->args[0].status == FC_DONE && a->args[1].status == FC_DONE);
    a->result = a->args[0].result + a->args[1].result;
    return FC_DONE;
}

static void join_terminal(void *ptr, void *frame, int status) {
    JoinArgs *a = ptr;
    assert(!a->terminals);
    a->terminals++;
    a->status = status;
    fc_frame_free(frame, sizeof(JoinFrame));
}

static bool join_hook(FcLife *life, FcTaskId id, FcDrivenTask *t, void *context) {
    (void)context;
    assert(t->step == join_step);
    JoinArgs *a = t->args;
    if (a->waves) {
        FcDriverChild children[2];
        for (size_t i=0;i<2;++i)
            children[i]=(FcDriverChild){ {1,chain_bytes()},sizeof(PROBE_FRAME),
                &a->child[i],&a->args[i],probe_start,PROBE_STEP,probe_terminal };
        FcAdmission rc=fc_driver_join_wave(life,id,children,2,&a->cursor);
        assert(rc==FC_ADMIT_OK || rc==FC_ADMIT_WAIT);
        return true;
    }
    assert(!a->child[0].active);
    FcAdmission rc = fc_driver_join(life, id, true,
        (FcTaskCost){1, chain_bytes()}, sizeof(PROBE_FRAME), &a->child[0],
        &a->args[0], probe_start, PROBE_STEP, probe_terminal, &a->ids[0]);
    if (rc == FC_ADMIT_IMPOSSIBLE) {
        assert(!a->child[0].active && !a->args[0].starts);
        a->impossible = true;
        return false; /* deliver the admission outcome to the next step */
    }
    assert(rc == FC_ADMIT_OK);
    assert(fc_driver_join(life, id, false, (FcTaskCost){1, chain_bytes()},
        sizeof(PROBE_FRAME), &a->child[1], &a->args[1], probe_start,
        PROBE_STEP, probe_terminal, &a->ids[1]) == FC_ADMIT_OK);
    return true;
}

static void join_round(unsigned mode, bool limited) {
    enum { CAP = 3 };
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP], own;
    assert(fc_frame_rounded(sizeof(JoinFrame), &own));
    FcTaskBudget root = {.limit = {CAP, own + 2 * chain_bytes()}};
    fc_life_init(&life, slots, ready, timers, heap, CAP, root.limit);
    FcPermitBudget lanes = {.limit=2};
    if (limited) assert(fc_life_limit_lanes(&life,2));
    FcDrivenTask parent = {0};
    JoinArgs a = {.args = {{.input=11},{.input=17}}};
    FcTaskId id;
    FcTaskCost cost = mode == 2 ? (FcTaskCost){1, own}
                                 : (FcTaskCost){2, own + chain_bytes()};
    assert(fc_driver_admit_lanes(&life, &root, &lanes, cost, sizeof(JoinFrame),
        &parent, &a, join_start, join_step, join_terminal, &id) == FC_ADMIT_OK);
    assert(fc_driver_dispatch_with_join(&life, join_hook, NULL));
    if (mode == 2) {
        assert(a.impossible && life.live == 1 && life.ready.len == 1);
        assert(fc_driver_dispatch_with_join(&life, join_hook, NULL));
    } else {
        assert(!a.impossible && life.live == CAP);
        assert(life.lanes.used == (limited ? 2u : 0u));
        assert(life.worker.used.bytes == own + 2 * chain_bytes());
        assert(slots[id.slot].state == FC_LIFE_JOIN && parent.context.frame_bytes == own);
        assert(fc_driver_dispatch_with_join(&life, join_hook, NULL));
        assert(fc_driver_dispatch_with_join(&life, join_hook, NULL));
        assert(a.child[0].context.frame_bytes == chain_bytes());
        assert(a.child[1].context.frame_bytes == chain_bytes());
        if (mode == 1) {
            assert(fc_life_cancel(&life, id));
            assert(fc_life_cancel(&life, id));
            assert(slots[id.slot].state == FC_LIFE_JOIN);
        }
        for (unsigned turn = 0; life.live && turn < 32; ++turn) {
            while (fc_life_expire_one(&life, INT64_MAX)) {}
            while (fc_driver_dispatch_with_join(&life, join_hook, NULL)) {}
        }
        assert(a.args[0].terminals == 1 && a.args[1].terminals == 1);
        assert(a.args[0].status == (mode == 1 ? FC_UNWOUND : FC_DONE));
        assert(a.args[1].status == (mode == 1 ? FC_UNWOUND : FC_DONE));
        assert(a.child[0].peak_frame_bytes == chain_bytes());
        assert(a.child[1].peak_frame_bytes == chain_bytes());
        if (mode == 0) assert(a.result == 180);
    }
    assert(a.terminals == 1 && a.status == (mode == 1 ? FC_UNWOUND : FC_DONE));
    assert(!parent.active && parent.peak_frame_bytes == own);
    assert(!lanes.used && !life.lanes.used);
    assert(!life.live && !life.worker.used.tasks && !life.worker.used.bytes);
    assert(!root.used.tasks && !root.used.bytes);
}

static void wave_round(bool cancel) {
    FcLife life;
    FcLifeSlot slots[2];
    FcReadySlot ready[2];
    FcTimerSlot timers[2];
    size_t heap[2], own;
    assert(fc_frame_rounded(sizeof(JoinFrame),&own));
    FcTaskBudget root={.limit={2,own+chain_bytes()}};
    FcPermitBudget lanes={.limit=1};
    fc_life_init(&life,slots,ready,timers,heap,2,root.limit);
    assert(fc_life_limit_lanes(&life,1));
    FcDrivenTask parent={0};
    JoinArgs a={.args={{.input=11},{.input=17}},.waves=true};
    FcTaskId id;
    assert(fc_driver_admit_lanes(&life,&root,&lanes,root.limit,sizeof(JoinFrame),
        &parent,&a,join_start,join_step,join_terminal,&id)==FC_ADMIT_OK);
    assert(fc_driver_dispatch_with_join(&life,join_hook,NULL));
    assert(a.cursor==1 && life.live==2 && !a.child[1].active);
    if (cancel) assert(fc_life_cancel(&life,id));
    for (unsigned turn=0;life.live && turn<32;++turn) {
        while (fc_life_expire_one(&life,INT64_MAX)) {}
        while (fc_driver_dispatch_with_join(&life,join_hook,NULL)) {}
    }
    assert(!life.live && !root.used.bytes && !root.used.tasks && !lanes.used);
    assert(a.terminals==1 && a.args[0].terminals==1);
    assert(a.status==(cancel?FC_UNWOUND:FC_DONE));
    if (cancel) assert(a.cursor==1 && !a.args[1].starts);
    else assert(a.cursor==2 && a.args[1].terminals==1 && a.result==180);
}

/* Manual socket frame adapter exercises the real driver and epoll.
 * No generated socket lowering is implied. */
typedef struct {
    int fd, error, status;
    unsigned terminals, steps;
    char value;
    FcPoller *poll;
    bool deadline;
} IoArgs;
typedef struct { IoArgs *args; } IoFrame;
static void *io_start(void *ptr) {
    IoFrame *f=fc_frame_alloc(sizeof *f);
    f->args=ptr;
    return f;
}
static int io_step(void *ptr) {
    IoArgs *a=((IoFrame *)ptr)->args;
    ++a->steps;
    if (fc_task_cancelled()) return FC_UNWOUND;
    if (a->error) return FC_DONE;
    ssize_t n=read(a->fd,&a->value,1);
    if (n==1 || n==0) return FC_DONE;
    if (errno==EAGAIN || errno==EWOULDBLOCK) return FC_WAIT;
    a->error=errno;
    return FC_DONE;
}
static void io_terminal(void *ptr,void *frame,int status) {
    IoArgs *a=ptr;
    assert(!a->terminals && !a->poll->active);
    ++a->terminals;
    a->status=status;
    fc_frame_free(frame,sizeof(IoFrame));
}
static bool io_hook(FcLife *life,FcTaskId id,FcDrivenTask *t,void *context) {
    FcPoller *p=context;
    IoArgs *a=t->args;
    assert(p->life==life && t->step==io_step);
    if (a->deadline) assert(fc_life_deadline(life,id,100));
    if (fc_poll_arm(p,id,a->fd,EPOLLIN)==0) return true;
    a->error=errno;
    return false;
}
static void io_round(unsigned mode) {
    FcLife life;
    FcLifeSlot slots[1];
    FcReadySlot ready[1];
    FcTimerSlot timers[1];
    size_t heap[1],bytes,deadline_heap[1];
    FcTimerSlot deadlines[1];
    assert(fc_frame_rounded(sizeof(IoFrame),&bytes));
    FcTaskBudget root={.limit={1,bytes}};
    fc_life_init(&life,slots,ready,timers,heap,1,root.limit);
    assert(fc_life_init_deadlines(&life,deadlines,deadline_heap));
    FcPoller p;
    FcPollSlot pollslots[1];
    assert(fc_poll_init(&p,&life,pollslots)==0);
    int fd[2];
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_NONBLOCK|SOCK_CLOEXEC,0,fd)==0);
    IoArgs a={.fd=fd[0],.poll=&p,.deadline=mode==3};
    FcDrivenTask task={0};
    FcTaskId id;
    assert(fc_driver_admit(&life,&root,root.limit,sizeof(IoFrame),
        &task,&a,io_start,io_step,io_terminal,&id)==FC_ADMIT_OK);
    if (mode==4) {
        /* Force ADD failure without invalidating the frame's socket. */
        assert(close(p.fd)==0);
        p.fd=-1;
    }
    assert(fc_driver_dispatch_hooks(&life,NULL,io_hook,&p));
    if (mode==4) {
        assert(!p.active && a.error==EINVAL && life.ready.len==1);
        assert(fc_driver_dispatch_hooks(&life,NULL,io_hook,&p));
        assert(a.terminals==1 && a.status==FC_DONE && !life.live && !root.used.bytes);
        assert(close(fd[0])==0 && close(fd[1])==0);
        return;
    }
    assert(p.active==1 && slots[id.slot].state==FC_LIFE_EVENT && a.steps==1);
    assert(!fc_driver_dispatch_hooks(&life,NULL,io_hook,&p));
    if (mode==1) assert(fc_poll_cancel(&p,id)==1);
    else if (mode==3) {
        assert(fc_life_expire_deadlines(&life,INT64_MAX,fc_poll_before_cancel,&p));
        /* Deadline is installed by the I/O hook before parking. */
        assert(!p.active);
    } else {
        if (mode==2) assert(shutdown(fd[1],SHUT_WR)==0);
        else assert(write(fd[1],"x",1)==1);
        struct epoll_event event;
        assert(fc_poll_collect(&p,&event,1,1000)==1);
    }
    assert(!p.active);
    assert(fc_driver_dispatch_hooks(&life,NULL,io_hook,&p));
    assert(a.terminals==1 && a.steps==2 && !a.error);
    assert(a.status==((mode==1 || mode==3)?FC_UNWOUND:FC_DONE));
    if (mode==0) assert(a.value=='x');
    if (mode==2) assert(a.value==0);
    assert(!life.deadlines.len);
    assert(!life.live && !root.used.bytes && !root.used.tasks && !task.active);
    assert(fc_poll_close(&p)==0);
    assert(close(fd[0])==0 && close(fd[1])==0);
}

static void http_admission_round(void) {
    FcLife life;
    FcLifeSlot slots[3];
    FcReadySlot ready[3];
    FcTimerSlot timers[3];
    size_t heap[3],bytes=chain_bytes();
    fc_life_init(&life,slots,ready,timers,heap,3,(FcTaskCost){3,3*bytes});
    FcHttpAdmission gate={.limit=2};
    FcHttpRequest req[3]={0};
    FcTaskBudget roots[3]={0};
    ProbeArgs args[3]={{.input=7},{.input=11},{.input=13}};
    for (size_t i=0;i<3;++i) roots[i].limit=(FcTaskCost){1,bytes};
    for (size_t i=0;i<3;++i) {
        FcAdmission rc=fc_http_admit(&gate,&life,&roots[i],NULL,roots[i].limit,
            sizeof(PROBE_FRAME),&req[i],&args[i],probe_start,PROBE_STEP,probe_terminal);
        assert(rc==(i<2?FC_ADMIT_OK:FC_ADMIT_WAIT));
        assert(!args[i].starts);
    }
    assert(gate.active==2 && life.live==2 && !roots[2].used.bytes);
    assert(!fc_http_reap(&req[0]));
    assert(fc_life_cancel(&life,req[0].id));
    assert(fc_driver_dispatch(&life));
    assert(args[0].status==FC_UNWOUND && gate.active==2);
    assert(fc_http_reap(&req[0]) && !fc_http_reap(&req[0]));
    assert(gate.active==1);
    assert(fc_http_admit(&gate,&life,&roots[2],NULL,roots[2].limit,
        sizeof(PROBE_FRAME),&req[2],&args[2],probe_start,PROBE_STEP,probe_terminal)==FC_ADMIT_OK);
    for (unsigned turn=0;life.live && turn<32;++turn) {
        while (fc_life_expire_one(&life,INT64_MAX)) {}
        while (fc_driver_dispatch(&life)) {}
    }
    for (size_t i=1;i<3;++i) {
        assert(args[i].terminals==1 && args[i].result==6*args[i].input+6);
        assert(fc_http_reap(&req[i]));
    }
    assert(!gate.active && !life.live && !life.worker.used.bytes);
    for (size_t i=0;i<3;++i) assert(!roots[i].used.bytes && !roots[i].used.tasks);
}

static void http_io_round(void) {
    int fd[2],small=4096;
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_NONBLOCK|SOCK_CLOEXEC,0,fd)==0);
    assert(setsockopt(fd[0],SOL_SOCKET,SO_SNDBUF,&small,sizeof small)==0);
    unsigned char source[131072],dest[131072];
    for (size_t i=0;i<sizeof source;++i) source[i]=(unsigned char)(i*37u);
    FcHttpCursor tx={0},rx={0};
    assert(fc_http_recv(fd[1],dest,sizeof dest,&rx)==FC_HTTP_IO_WAIT);
    bool blocked=false;
    for (unsigned i=0;i<1000 && tx.offset<sizeof source;++i) {
        FcHttpIo rc=fc_http_send(fd[0],source,sizeof source,&tx);
        if (rc==FC_HTTP_IO_WAIT) { blocked=true; break; }
        assert(rc==FC_HTTP_IO_PROGRESS || rc==FC_HTTP_IO_DONE);
    }
    assert(blocked && tx.offset>0 && tx.offset<sizeof source);
    for (unsigned i=0;i<1000 && rx.offset<sizeof dest;++i) {
        FcHttpIo a=fc_http_recv(fd[1],dest,sizeof dest,&rx);
        FcHttpIo b=fc_http_send(fd[0],source,sizeof source,&tx);
        assert(a!=FC_HTTP_IO_ERROR && a!=FC_HTTP_IO_EOF && b!=FC_HTTP_IO_ERROR);
    }
    assert(tx.offset==sizeof source && rx.offset==sizeof dest);
    assert(!memcmp(source,dest,sizeof source));
    tx=(FcHttpCursor){0}; rx=(FcHttpCursor){0};
    static const char expected[]="HTTP/1.1 503 Service Unavailable\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    assert(fc_http_send_overload(fd[0],&tx)==FC_HTTP_IO_DONE);
    assert(fc_http_recv(fd[1],dest,sizeof expected-1,&rx)==FC_HTTP_IO_DONE);
    assert(!memcmp(dest,expected,sizeof expected-1));
    assert(shutdown(fd[0],SHUT_WR)==0);
    rx=(FcHttpCursor){0};
    assert(fc_http_recv(fd[1],dest,sizeof dest,&rx)==FC_HTTP_IO_EOF);
    tx=(FcHttpCursor){0};
    assert(fc_http_send_overload(fd[0],&tx)==FC_HTTP_IO_ERROR && tx.error==EPIPE);
    assert(close(fd[0])==0 && close(fd[1])==0);
}

/* Negative control: root fits exactly but the generated nested start
 * cannot fit. It must panic before allocating the child, never return
 * a successful result. Run in a separate process. */
static void underreserve(void) {
    FcLife life;
    FcLifeSlot slots[1];
    FcReadySlot ready[1];
    FcTimerSlot timers[1];
    size_t heap[1], root_bytes;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root_bytes));
    FcTaskBudget root = { .limit = {1, root_bytes} };
    fc_life_init(&life, slots, ready, timers, heap, 1, root.limit);
    FcDrivenTask task = {0};
    ProbeArgs args = {.input = 5};
    FcTaskId id;
    assert(fc_driver_admit(&life, &root, (FcTaskCost){1, root_bytes - 1},
                           sizeof(PROBE_FRAME), &task, &args,
                           probe_start, PROBE_STEP, probe_terminal, &id) == FC_ADMIT_IMPOSSIBLE);
    assert(!task.active && !args.starts && !life.live && !root.used.bytes);
    assert(fc_driver_admit(&life, &root, (FcTaskCost){1, SIZE_MAX},
                           sizeof(PROBE_FRAME), &task, &args,
                           probe_start, PROBE_STEP, probe_terminal, &id) == FC_ADMIT_IMPOSSIBLE);
    assert(!task.active && !args.starts && !life.live && !root.used.bytes);
    assert(fc_driver_admit(&life, &root, root.limit, sizeof(PROBE_FRAME),
                           &task, &args, probe_start, PROBE_STEP,
                           probe_terminal, &id) == FC_ADMIT_OK);
    fc_driver_dispatch(&life);
    abort(); /* unexpected: allocation must fail before child start */
}

int main(int argc, char **argv) {
    fc_out_init();
    if (argc == 4 && !strcmp(argv[1], "http-worker")) {
        fc_rt_init(false);
        assert(fc_chain_bounds(bounds, FC_CHAIN_COUNT));
        return bench_shared_worker(bench_descriptor(argv[2]), bench_descriptor(argv[3]));
    }
    if (argc == 2 && !strcmp(argv[1], "http-bench")) {
        fc_rt_init(false);
        assert(fc_chain_bounds(bounds, FC_CHAIN_COUNT));
        assert(chain_bytes() == fixture_chain_bytes());
        puts("Compiler-emitted Fastc handler, three sleeps totalling 100 ms");
        http_benchmark();
        return fc_rt_finish(0);
    }
    fc_rt_init(true);
    if (argc == 2 && strcmp(argv[1], "underreserve") == 0) {
        underreserve();
        return 99;
    }
    assert(argc == 1);
    assert(!fc_chain_bounds(NULL, FC_CHAIN_COUNT));
    assert(!fc_chain_bounds(bounds, FC_CHAIN_COUNT - 1));
    assert(fc_chain_bounds(bounds, FC_CHAIN_COUNT));
    assert(chain_bytes() == fixture_chain_bytes());
    size_t bytes;
    assert(fc_frame_rounded(0, &bytes) && bytes == 16);
    assert(fc_frame_rounded(17, &bytes) && bytes == 32);
    assert(!fc_frame_rounded(SIZE_MAX, &bytes));
    assert(fc_frame_can_charge(1, SIZE_MAX - 1, SIZE_MAX));
    assert(!fc_frame_can_charge(2, SIZE_MAX - 1, SIZE_MAX));
    assert(!fc_frame_can_charge(0, 2, 1));
    /* Existing synchronous entry and independent arithmetic oracle. */
    assert(PROBE(11) == 72);
    assert(PROBE(17) == 108);
    http_exchange_cases();
    http_listener_cases();
    http_bench_batch(4, 4);
    for (unsigned i = 0; i < 32; ++i) probe_round(i % 2 != 0);
    for (unsigned i = 0; i < 24; ++i) join_round(i % 3, i % 2 != 0);
    for (unsigned i=0;i<32;++i) wave_round(i%2!=0);
    for (unsigned i=0;i<100;++i) io_round(i%5);
    for (unsigned i=0;i<128;++i) http_admission_round();
    for (unsigned i=0;i<32;++i) http_io_round();
    puts("HTTP transport: 32 partial transfer, backpressure, 503 and EOF rounds passed");
    puts("HTTP admission: 128 bounded root admission and reuse rounds passed");
    puts("driver socket waits: 100 readiness, cancellation, EOF, deadline and registration failure rounds passed");
    puts("generated joins: 24 successful, cancelled and impossible-admission scopes passed");
    FcScratchState scratch = {0};
    fc_scratch_exchange(&scratch);
    fc_scratch_dispose(&scratch);
    puts("generated frames: 128 roots, admission, nested suspension, cancellation, compiler-derived exact frame budgets, slot reuse and results passed");
    return fc_rt_finish(0);
}
