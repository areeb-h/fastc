/* Real Linux readiness tests plus deterministic delivery of stale events.
 * No network, wall-clock assumptions, sleeping or external services.
 */
#include "fastc/task_epoll.h"
#include <assert.h>
#include <fcntl.h>
#include <stdio.h>
#include <sys/socket.h>

#define CAP 3

typedef struct {
    unsigned disposed;
} Frame;

typedef struct {
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root;
    FcPollSlot poll_slots[CAP];
    FcPoller poll;
} Fixture;

static void dispose(void *ptr) {
    Frame *f = ptr;
    assert(f->disposed == 0);
    ++f->disposed;
}

static void setup(Fixture *f) {
    *f = (Fixture){ .root = { .limit = {CAP, 100} } };
    fc_life_init(&f->life, f->slots, f->ready, f->timers, f->heap, CAP,
                 (FcTaskCost){CAP, 100});
    assert(fc_poll_init(&f->poll, &f->life, f->poll_slots) == 0);
    assert(fcntl(f->poll.fd, F_GETFD) & FD_CLOEXEC);
}

static FcTaskId admit(Fixture *f, Frame *frame) {
    FcTaskId id;
    assert(fc_life_admit(&f->life, &f->root, (FcTaskCost){1, 10},
                         frame, dispose, &id) == FC_ADMIT_OK);
    return id;
}

static FcLifeRun dispatch(Fixture *f, FcTaskId id, bool cancelled) {
    FcLifeRun run;
    assert(fc_life_dispatch(&f->life, &run));
    assert(run.id.slot == id.slot && run.id.generation == id.generation);
    assert(run.cancelled == cancelled);
    return run;
}

static int collect(Fixture *f) {
    struct epoll_event events[CAP];
    return fc_poll_collect(&f->poll, events, CAP, 0);
}

static void finish(Fixture *f, FcTaskId id) {
    assert(fc_life_finish(&f->life, id));
    assert(!fc_life_finish(&f->life, id));
}

static void teardown(Fixture *f) {
    assert(!f->poll.active && !f->poll.poisoned);
    assert(!f->life.live && !f->life.worker.used.tasks && !f->life.worker.used.bytes);
    assert(!f->root.used.tasks && !f->root.used.bytes);
    assert(fc_poll_close(&f->poll) == 0);
}

static void pair(int fd[2]) {
    assert(socketpair(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0, fd) == 0);
}

static void readable_rearm(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame frame = {0};
    FcTaskId id = admit(&f, &frame);
    dispatch(&f, id, false);

    /* Bad flags, invalid fd, and serial exhaustion leave dispatch running. */
    assert(fc_poll_arm(&f.poll, id, fd[0], 0) == -1 && errno == EINVAL);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLET) == -1 && errno == EINVAL);
    assert(fc_poll_arm(&f.poll, id, INT_MAX, EPOLLIN) == -1);
    f.poll_slots[id.slot].serial = UINT64_MAX >> f.poll.shift;
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLIN) == -1 && errno == EOVERFLOW);
    f.poll_slots[id.slot].serial = 0; /* no registration has ever succeeded */
    assert(fc_life_running(&f.life, id) && f.poll.active == 0);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLIN) == 0);
    uint64_t first = fc_poll_token(&f.poll, id.slot);
    assert(fc_poll_close(&f.poll) == -1 && errno == EBUSY);
    assert(collect(&f) == 0);
    assert(write(fd[1], "ab", 2) == 2);
    assert(collect(&f) == 1);
    assert(!f.poll.active && collect(&f) == 0);
    assert(f.poll_slots[id.slot].events & EPOLLIN);
    dispatch(&f, id, false);

    /* Read one byte, then rearm the still-readable fd. A stale event from
     * the preceding registration cannot retire or wake the new one. */
    char c;
    assert(read(fd[0], &c, 1) == 1 && c == 'a');
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLIN) == 0);
    uint64_t second = fc_poll_token(&f.poll, id.slot);
    assert(second != first);
    assert(fc_poll_deliver(&f.poll, first, EPOLLIN) == 0);
    assert(f.poll.active == 1 && f.life.slots[id.slot].state == FC_LIFE_EVENT);
    assert(collect(&f) == 1);
    assert(fc_poll_deliver(&f.poll, second, EPOLLIN) == 0);
    dispatch(&f, id, false);
    assert(read(fd[0], &c, 1) == 1 && c == 'b');
    assert(read(fd[0], &c, 1) == -1 && (errno == EAGAIN || errno == EWOULDBLOCK));
    finish(&f, id);
    assert(frame.disposed == 1);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    teardown(&f);
}

static void cancel_and_reuse(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame first = {0}, second = {0}, third = {0};
    FcTaskId a = admit(&f, &first), b = admit(&f, &second);
    dispatch(&f, a, false);
    assert(fc_poll_arm(&f.poll, a, fd[0], EPOLLIN) == 0);
    uint64_t old = fc_poll_token(&f.poll, a.slot);
    dispatch(&f, b, false);

    /* A second ADD of the same fd fails without disturbing the first. */
    assert(fc_poll_arm(&f.poll, b, fd[0], EPOLLIN) == -1 && errno == EEXIST);
    assert(fc_life_running(&f.life, b) && f.poll.active == 1);
    assert(fc_life_yield(&f.life, b));
    assert(write(fd[1], "x", 1) == 1);
    assert(fc_poll_cancel(&f.poll, a) == 1);
    assert(fc_poll_cancel(&f.poll, a) == 1);
    assert(collect(&f) == 0);
    assert(fc_poll_deliver(&f.poll, old, EPOLLIN) == 0);
    dispatch(&f, b, false);
    finish(&f, b);
    dispatch(&f, a, true);
    finish(&f, a);
    assert(first.disposed == 1 && second.disposed == 1);

    FcTaskId c = admit(&f, &third);
    assert(c.slot == a.slot && c.generation != a.generation);
    dispatch(&f, c, false);
    assert(fc_poll_arm(&f.poll, c, fd[0], EPOLLIN) == 0);
    assert(fc_poll_cancel(&f.poll, a) == 0);
    assert(fc_poll_deliver(&f.poll, old, EPOLLIN) == 0);
    assert(f.poll.active == 1 && collect(&f) == 1);
    dispatch(&f, c, false);
    char byte;
    assert(read(fd[0], &byte, 1) == 1 && byte == 'x');
    finish(&f, c);
    assert(third.disposed == 1);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    teardown(&f);
}

static void write_and_hangup(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame frame = {0};
    FcTaskId id = admit(&f, &frame);
    dispatch(&f, id, false);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLOUT) == 0);
    assert(collect(&f) == 1);
    assert(f.poll_slots[id.slot].events & EPOLLOUT);
    dispatch(&f, id, false);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLIN) == 0);
    assert(shutdown(fd[1], SHUT_WR) == 0);
    assert(collect(&f) == 1);
    assert(f.poll_slots[id.slot].events & EPOLLRDHUP);
    dispatch(&f, id, false);
    char c;
    assert(read(fd[0], &c, 1) == 0);
    finish(&f, id);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    teardown(&f);
}

/* A sleep owns the timer. A disconnect watch must not replace it, wake
 * it on a request half-close, or outlive cancellation or reuse. */
static void watch_during_sleep(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame frame = {0}, next = {0};
    FcTaskId id = admit(&f, &frame);
    dispatch(&f, id, false);
    assert(fc_poll_watch_close(&f.poll, id, fd[0]) == -1 && errno == EINVAL);
    assert(fc_life_sleep(&f.life, id, 100));
    assert(fc_poll_watch_close(&f.poll, id, fd[0]) == 0);
    uint64_t old = fc_poll_token(&f.poll, id.slot);
    assert(shutdown(fd[1], SHUT_WR) == 0);
    assert(collect(&f) == 0 && f.life.timers.len == 1);
    assert(fc_poll_deliver(&f.poll, old, EPOLLRDHUP) == 0);
    assert(close(fd[1]) == 0);
    assert(collect(&f) == 1 && !f.poll.active && !f.life.timers.len);
    assert(fc_poll_deliver(&f.poll, old, EPOLLHUP) == 0);
    dispatch(&f, id, true);
    finish(&f, id);
    assert(close(fd[0]) == 0);
    pair(fd);
    FcTaskId second = admit(&f, &next);
    assert(second.slot == id.slot && second.generation != id.generation);
    assert(fc_poll_watch_close(&f.poll, second, fd[0]) == 0);
    assert(fc_poll_deliver(&f.poll, old, EPOLLERR) == 0);
    assert(fc_poll_cancel(&f.poll, id) == 0 && f.poll.active == 1);
    assert(fc_poll_cancel(&f.poll, second) == 1 && !f.poll.active);
    dispatch(&f, second, true);
    finish(&f, second);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    teardown(&f);
}

static void blocked_writer_half_close(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame frame = {0};
    FcTaskId id = admit(&f, &frame);
    dispatch(&f, id, false);
    char buf[4096] = {0};
    while (write(fd[0], buf, sizeof buf) > 0) {}
    assert(errno == EAGAIN || errno == EWOULDBLOCK);
    assert(shutdown(fd[1], SHUT_WR) == 0);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLOUT) == 0);
    assert(collect(&f) == 0 && f.poll.active == 1 && !f.life.ready.len);
    while (read(fd[1], buf, sizeof buf) > 0) {}
    assert(errno == EAGAIN || errno == EWOULDBLOCK);
    assert(collect(&f) == 1 && (f.poll_slots[id.slot].events & EPOLLOUT));
    dispatch(&f, id, false);
    finish(&f, id);
    assert(close(fd[0]) == 0 && close(fd[1]) == 0);
    teardown(&f);
}

static void poisoned_retirement(void) {
    Fixture f;
    setup(&f);
    int fd[2];
    pair(fd);
    Frame frame = {0};
    FcTaskId id = admit(&f, &frame);
    dispatch(&f, id, false);
    assert(fc_poll_arm(&f.poll, id, fd[0], EPOLLIN) == 0);
    /* Simulate a broken ownership contract: a registered fd disappears.
     * DEL must fail closed, without publishing a runnable frame. */
    assert(close(fd[0]) == 0);
    assert(fc_poll_cancel(&f.poll, id) == -1);
    assert(f.poll.poisoned && f.poll.active == 1);
    assert(f.life.slots[id.slot].state == FC_LIFE_EVENT);
    assert(!f.life.ready.len && frame.disposed == 0);
    assert(collect(&f) == -1);
    assert(fc_poll_close(&f.poll) == 0);
    assert(close(fd[1]) == 0);
    /* Simulate worker teardown after the entire poller is destroyed:
     * no kernel registration can survive. The frame can then unwind. */
    assert(fc_life_cancel(&f.life, id));
    dispatch(&f, id, true);
    finish(&f, id);
    assert(frame.disposed == 1 && !f.life.live && !f.root.used.tasks);
}

int main(void) {
    readable_rearm();
    cancel_and_reuse();
    write_and_hangup();
    watch_during_sleep();
    blocked_writer_half_close();
    poisoned_retirement();
    puts("epoll: readiness, rearm, cancellation, stale tokens, half-close, disconnect watches and fail-closed retirement passed");
    return 0;
}
