#define _POSIX_C_SOURCE 200809L
#include "fastc/task_loop.h"
#include <assert.h>
#include <stdio.h>
#include <sys/socket.h>
#include <time.h>

#define CAP 4

typedef struct {
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root;
    FcPollSlot poll_slots[CAP];
    FcPoller poll;
    struct epoll_event events[CAP];
} Fixture;

static void setup(Fixture *f) {
    *f = (Fixture){ .root = { .limit = {CAP, 64} } };
    fc_life_init(&f->life, f->slots, f->ready, f->timers, f->heap, CAP,
                 (FcTaskCost){CAP, 64});
    assert(fc_poll_init(&f->poll, &f->life, f->poll_slots) == 0);
}

static void dispose(void *ptr) {
    unsigned *drops = ptr;
    assert(*drops == 0);
    ++*drops;
}

static FcTaskId admit(Fixture *f, unsigned *drops) {
    FcTaskId id;
    assert(fc_life_admit(&f->life, &f->root, (FcTaskCost){1, 16},
                         drops, dispose, &id) == FC_ADMIT_OK);
    return id;
}

static void dispatch(Fixture *f, FcTaskId id, bool cancelled) {
    FcLifeRun run;
    assert(fc_life_dispatch(&f->life, &run));
    assert(run.id.slot == id.slot && run.id.generation == id.generation);
    assert(run.cancelled == cancelled);
}

static bool fixed_clock(void *ctx, int64_t *now) {
    *now = *(int64_t *)ctx;
    return true;
}

static FcTurn turn(Fixture *f, int64_t now) {
    return fc_loop_turn(&f->poll, fixed_clock, &now, f->events, CAP);
}

static void teardown(Fixture *f) {
    assert(!f->life.live && !f->poll.active);
    assert(!f->root.used.tasks && !f->root.used.bytes);
    assert(fc_poll_close(&f->poll) == 0);
}

static void timeout_edges(void) {
    assert(fc_loop_timeout_ms(0, 0) == 0);
    assert(fc_loop_timeout_ms(1, 0) == 0);
    assert(fc_loop_timeout_ms(0, 1) == 1);
    assert(fc_loop_timeout_ms(0, 999999) == 1);
    assert(fc_loop_timeout_ms(0, 1000000) == 1);
    assert(fc_loop_timeout_ms(0, 1000001) == 2);
    assert(fc_loop_timeout_ms(-1, 0) == 1);
    assert(fc_loop_timeout_ms(INT64_MIN, INT64_MAX) == INT_MAX);
    assert(fc_loop_timeout_ms(INT64_MAX, INT64_MIN) == 0);
}

static void readiness_with_busy_fifo(void) {
    Fixture f;
    setup(&f);
    assert(turn(&f, 0) == FC_TURN_IDLE);
    unsigned a = 0, b = 0, c = 0, d = 0;
    FcTaskId sleeper = admit(&f, &a), reader = admit(&f, &b);
    FcTaskId worker = admit(&f, &c), reader2 = admit(&f, &d);
    int fd[2], fd2[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, fd) == 0);
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, fd2) == 0);
    dispatch(&f, sleeper, false);
    assert(fc_life_sleep(&f.life, sleeper, 10));
    dispatch(&f, reader, false);
    assert(fc_poll_arm(&f.poll, reader, fd[0], EPOLLIN) == 0);
    dispatch(&f, worker, false);
    assert(turn(&f, 0) == FC_TURN_ERROR); /* no poll during a dispatch */
    assert(fc_life_yield(&f.life, worker));
    dispatch(&f, reader2, false);
    assert(fc_poll_arm(&f.poll, reader2, fd2[0], EPOLLIN) == 0);

    /* Ready work already exists, but timers and sockets must be serviced
     * before its next dispatch. Kernel order of the two fds is unspecified. */
    assert(write(fd[1], "x", 1) == 1);
    assert(write(fd2[1], "y", 1) == 1);
    assert(turn(&f, 10) == FC_TURN_READY);
    assert(f.life.ready.len == CAP && !f.poll.active && !f.life.timers.len);
    dispatch(&f, worker, false);
    assert(fc_life_finish(&f.life, worker));
    dispatch(&f, sleeper, false);
    assert(fc_life_finish(&f.life, sleeper));
    for (int i = 0; i < 2; ++i) {
        FcLifeRun run;
        assert(fc_life_dispatch(&f.life, &run) && !run.cancelled);
        assert(run.id.slot == reader.slot || run.id.slot == reader2.slot);
        char ch;
        int selected = run.id.slot == reader.slot ? fd[0] : fd2[0];
        assert(read(selected, &ch, 1) == 1);
        assert(ch == (selected == fd[0] ? 'x' : 'y'));
        assert(fc_life_finish(&f.life, run.id));
    }
    assert(a == 1 && b == 1 && c == 1 && d == 1);
    assert(turn(&f, 10) == FC_TURN_IDLE);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    assert(close(fd2[0]) == 0 && close(fd2[1]) == 0);
    teardown(&f);
}

static void stalled_and_cancelled(void) {
    Fixture f;
    setup(&f);
    unsigned drops = 0;
    FcTaskId task = admit(&f, &drops);
    assert(turn(&f, 0) == FC_TURN_READY);
    dispatch(&f, task, false);
    FcWaitId wait;
    assert(fc_life_wait(&f.life, task, &wait)); /* deliberately no poller */
    assert(turn(&f, 0) == FC_TURN_STALLED);
    assert(fc_poll_cancel(&f.poll, task) == 1);
    assert(!fc_life_wake(&f.life, wait));
    assert(turn(&f, 0) == FC_TURN_READY);
    dispatch(&f, task, true);
    assert(fc_life_finish(&f.life, task) && drops == 1);
    teardown(&f);
}

static bool real_clock(void *ctx, int64_t *now) {
    (void)ctx;
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) != 0) return false;
    *now = (int64_t)t.tv_sec * INT64_C(1000000000) + t.tv_nsec;
    return true;
}

static void timer_only(void) {
    Fixture f;
    setup(&f);
    unsigned drops = 0;
    FcTaskId task = admit(&f, &drops);
    dispatch(&f, task, false);
    int64_t now;
    assert(real_clock(NULL, &now));
    int64_t due = now + INT64_C(2000000);
    assert(fc_life_sleep(&f.life, task, due));
    FcTurn rc = FC_TURN_WAITING;
    for (unsigned i = 0; i < 32 && (rc == FC_TURN_WAITING || rc == FC_TURN_INTERRUPTED); ++i)
        rc = fc_loop_turn(&f.poll, real_clock, NULL, f.events, CAP);
    assert(rc == FC_TURN_READY);
    assert(real_clock(NULL, &now) && now >= due);
    dispatch(&f, task, false);
    assert(fc_life_finish(&f.life, task) && drops == 1);
    teardown(&f);
}

static bool backwards(void *ctx, int64_t *now) {
    unsigned *n = ctx;
    *now = (*n)++ ? 0 : 1;
    return true;
}

static void invalid_clock(void) {
    Fixture f;
    setup(&f);
    unsigned a = 0, b = 0, calls = 0;
    FcTaskId reader = admit(&f, &a), ready = admit(&f, &b);
    int fd[2];
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, fd) == 0);
    dispatch(&f, reader, false);
    assert(fc_poll_arm(&f.poll, reader, fd[0], EPOLLIN) == 0);
    /* Ready task ensures nonblocking poll. Clock reversal poisons poller. */
    assert(fc_loop_turn(&f.poll, backwards, &calls, f.events, CAP) == FC_TURN_ERROR);
    assert(f.poll.poisoned && calls == 2);
    assert(fc_poll_close(&f.poll) == 0);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    /* Only after destroying poller, simulate worker teardown. */
    assert(fc_life_cancel(&f.life, reader) && fc_life_cancel(&f.life, ready));
    dispatch(&f, ready, true);
    assert(fc_life_finish(&f.life, ready));
    dispatch(&f, reader, true);
    assert(fc_life_finish(&f.life, reader));
    assert(a == 1 && b == 1 && !f.life.live && !f.root.used.tasks);
}

static void deadline_reuse(void) {
    Fixture f;
    setup(&f);
    FcTimerSlot deadlines[CAP];
    size_t heap[CAP];
    assert(fc_life_init_deadlines(&f.life,deadlines,heap));
    for (int64_t round=0;round<1000;++round) {
        unsigned drops=0;
        FcTaskId id=admit(&f,&drops);
        dispatch(&f,id,false);
        int64_t due=round*10+5;
        assert(fc_life_deadline(&f.life,id,due+1));
        assert(fc_life_deadline(&f.life,id,due));
        assert(!fc_life_deadline(&f.life,id,due+1));
        assert(fc_life_sleep(&f.life,id,due));
        assert(turn(&f,due)==FC_TURN_READY);
        assert(!f.life.deadlines.len && !f.life.timers.len);
        dispatch(&f,id,true);
        assert(fc_life_finish(&f.life,id) && drops==1);
    }
    teardown(&f);
}

static void deadline_socket(void) {
    Fixture f;
    setup(&f);
    FcTimerSlot deadlines[CAP];
    size_t heap[CAP];
    assert(fc_life_init_deadlines(&f.life,deadlines,heap));
    unsigned drops=0;
    FcTaskId id=admit(&f,&drops);
    dispatch(&f,id,false);
    int fd[2];
    assert(socketpair(AF_UNIX,SOCK_STREAM|SOCK_NONBLOCK|SOCK_CLOEXEC,0,fd)==0);
    assert(fc_life_deadline(&f.life,id,10));
    assert(fc_poll_arm(&f.poll,id,fd[0],EPOLLIN)==0);
    assert(write(fd[1],"x",1)==1);
    assert(turn(&f,10)==FC_TURN_READY);
    assert(!f.poll.active && !f.life.deadlines.len);
    dispatch(&f,id,true);
    assert(fc_life_finish(&f.life,id) && drops==1);
    assert(close(fd[0])==0 && close(fd[1])==0);
    teardown(&f);
}

int main(void) {
    deadline_reuse();
    deadline_socket();
    timeout_edges();
    readiness_with_busy_fifo();
    stalled_and_cancelled();
    timer_only();
    invalid_clock();
    puts("poll turns: timer boundaries, readiness fairness, idle/stalled states and clock failure passed");
    return 0;
}
