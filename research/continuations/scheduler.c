#define _POSIX_C_SOURCE 200809L
#include "scheduler.h"
#include <errno.h>
#include <time.h>

void fc_task_init(fc_task *t, void *frame, fc_step step, fc_drop drop) {
    *t = (fc_task){ .state = FC_READY, .frame = frame, .step = step, .drop = drop };
}
bool fc_task_suspend(fc_task *t, uint32_t pc, uint64_t deadline) {
    if (t->state != FC_RUNNING) return false;
    t->pc = pc;
    t->deadline = deadline;
    t->state = FC_WAITING;
    return true;
}
static void release_frame(fc_task *t, fc_task_state state) {
    void *frame = t->frame;
    t->frame = NULL;
    t->state = state;
    if (t->drop) t->drop(frame);
}
bool fc_task_finish(fc_task *t) {
    if (t->state != FC_RUNNING) return false;
    release_frame(t, FC_DONE);
    return true;
}
bool fc_task_fail(fc_task *t) {
    if (t->state != FC_RUNNING) return false;
    release_frame(t, FC_FAILED);
    return true;
}
bool fc_task_cancel(fc_task *t) {
    if (t->state != FC_READY && t->state != FC_WAITING) return false;
    release_frame(t, FC_CANCELLED);
    return true;
}
static bool monotonic_now(uint64_t *out) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0 || ts.tv_sec < 0) return false;
    if ((uint64_t)ts.tv_sec > (UINT64_MAX - (uint64_t)ts.tv_nsec) / UINT64_C(1000000000)) return false;
    *out = (uint64_t)ts.tv_sec * UINT64_C(1000000000) + (uint64_t)ts.tv_nsec;
    return true;
}
bool fc_scheduler_run(fc_task *tasks, size_t count) {
    for (;;) {
        bool waiting = false, dispatched = false;
        uint64_t earliest = UINT64_MAX;
        for (size_t i = 0; i < count; ++i) {
            fc_task *t = &tasks[i];
            if (t->state == FC_DONE || t->state == FC_CANCELLED || t->state == FC_FAILED) continue;
            uint64_t now;
            if (!monotonic_now(&now)) return false;
            if (t->state == FC_WAITING && now >= t->deadline) t->state = FC_READY;
            if (t->state == FC_READY) {
                if (!t->step) return false;
                t->state = FC_RUNNING;
                t->step(t, now);
                dispatched = true;
            }
            if (t->state == FC_WAITING) {
                waiting = true;
                if (t->deadline < earliest) earliest = t->deadline;
            } else if (t->state != FC_DONE && t->state != FC_CANCELLED && t->state != FC_FAILED) return false;
        }
        if (dispatched) continue;
        if (!waiting) return true;
        uint64_t now;
        if (!monotonic_now(&now)) return false;
        if (earliest <= now) continue;
        uint64_t delta = earliest - now;
        /* Bound each wait to avoid time_t overflow on narrow targets. */
        if (delta > UINT64_C(1000000000)) delta = UINT64_C(1000000000);
        struct timespec delay = { .tv_sec = (time_t)(delta / UINT64_C(1000000000)),
                                  .tv_nsec = (long)(delta % UINT64_C(1000000000)) };
        if (nanosleep(&delay, NULL) != 0 && errno != EINTR) return false;
    }
}
