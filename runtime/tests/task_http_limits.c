/* Exercise the request table used by std.http, independently of the
 * experimental C listener. One worker owns the fixtures and counters. */
#include "fastc/rt.h"
#define FC_HTTP_FRAME_BUDGET 1
#include "fastc/task.h"
#include <assert.h>

enum { ROUNDS = 100, CHILD = 17 };
typedef struct {
    size_t tag;
    void *child;
    unsigned pc;
    bool released;
} Frame;

static size_t completed, cancelled, released;

static int step(void *p) {
    Frame *f = p;
    assert(!f->released);
    if (f->child) {
        fc_frame_free(f->child, CHILD);
        f->child = NULL;
    }
    if (fc_task_cancelled()) {
        ++cancelled;
        return FC_UNWOUND;
    }
    if (++f->pc <= 3) {
        /* Successive siblings use the same reserved bytes. */
        f->child = fc_frame_alloc(CHILD);
        fc_task_sleep(1);
        return FC_WAIT;
    }
    ++completed;
    return FC_DONE;
}

static void unparam(void *p) {
    Frame *f = p;
    assert(!f->released && !f->child);
    f->released = true;
    ++released;
}

static void drop(void *p) {
    Frame *f = p;
    assert(f->released);
    fc_frame_free(f, sizeof *f);
}

static void take(void *p, void *out) {
    Frame *f = p;
    assert(f->pc == 4);
    *(size_t *)out = f->tag;
    drop(p);
}

static size_t park(size_t cost, size_t tag, int64_t deadline) {
    FcTask t;
    FcAlloc allocator = fc_rt_al;
    assert(fc_http_reserve(cost, FC_TASK_MAX, cost, FC_TASK_MAX * cost));
    FcTask *outer = fc_task_begin(&t);
    t.reserve = cost;
    t.deadline = deadline;
    Frame *f = fc_frame_alloc(sizeof *f);
    *f = (Frame){.tag = tag};
    assert(step(f) == FC_WAIT && t.charged == cost);
    int64_t id = fc_task_park(&t, outer, f, step, take, unparam, drop, allocator);
    assert(id >= 0 && id < FC_TASK_MAX);
    return (size_t)id;
}

static void empty(void) {
    assert(!fc_tasks.timers.len && !fc_task_state.live && !fc_tasks.reserved);
    assert(!fc_tasks.count && fc_tasks.nfree == FC_TASK_MAX && !fc_tasks.task);
    assert(fc_task_wait_us() == -1 && fc_task_due() == -1);
}

static void boundaries(size_t cost) {
    assert(fc_http_deadline(20, INT64_MAX) == INT64_MAX);
    assert(fc_http_deadline(111, 23) == 23000111);
    assert(fc_http_deadline(INT64_MAX - 1000001, 1) == INT64_MAX - 1);
    assert(fc_http_deadline(INT64_MAX - 999999, 1) == INT64_MAX);
    assert(fc_http_chain_add(SIZE_MAX, 0) == SIZE_MAX);
    assert(fc_http_chain_add(16, SIZE_MAX - 15) == SIZE_MAX);
    assert(!fc_http_reserve(SIZE_MAX, 1, INT64_MAX, INT64_MAX));
    assert(!fc_http_reserve(cost, 1, cost - 1, cost));
    assert(!fc_http_reserve(cost, 1, cost, cost - 1));
    assert(!fc_http_reserve(cost, 0, cost, cost));
    assert(!fc_tasks.reserved);

    /* A deadline earlier than the sleep wins, even after rearming. */
    size_t id = park(cost, 1, 1);
    assert(fc_tasks.slots[id].due == 1);
    assert(!fc_http_reserve(cost, 1, cost, cost * 2));
    assert(!fc_http_reserve(cost, 2, cost, cost * 2 - 1));
    assert(fc_tasks.reserved == cost);
    assert(fc_task_due() == (int64_t)id && fc_task_expired((int64_t)id));
    fc_task_cancel((int64_t)id);
    empty();

    id = park(cost, 2, INT64_MAX);
    FcTask *t = fc_task_at((int64_t)id);
    assert(!fc_task_expired((int64_t)id));
    int64_t due;
    do {
        due = fc_task_due();
    } while (due < 0);
    assert(due == (int64_t)id);
    t->deadline = 2;
    size_t output = 0;
    assert(fc_task_resume((int64_t)id, &output) == FC_WAIT);
    assert(fc_tasks.slots[id].due == 2 && !output);
    fc_task_cancel((int64_t)id);
    empty();
    assert(cancelled == 2 && released == 2);
    cancelled = released = 0;
}

int main(void) {
    fc_out_init();
    fc_rt_init(false);
    size_t values[FC_TASK_MAX];
    size_t cost = fc_http_chain_add(sizeof(Frame), fc_http_chain_add(CHILD, 0));
    assert(cost == ((sizeof(Frame) + 15) / 16) * 16 + 32);
    boundaries(cost);
    for (size_t round = 0; round < ROUNDS; ++round) {
        for (size_t i = 0; i < FC_TASK_MAX; ++i) {
            size_t tag = round * FC_TASK_MAX + i + 1;
            size_t id = park(cost, tag, INT64_MAX);
            values[id] = tag;
        }
        assert(!fc_task_room() && fc_tasks.timers.len == FC_TASK_MAX);
        assert(fc_tasks.reserved == FC_TASK_MAX * cost);
        for (size_t i = 0; i < FC_TASK_MAX; ++i) {
            if ((i + round) % 4 == 0) {
                fc_task_cancel((int64_t)i);
                values[i] = 0;
            }
        }
        while (fc_tasks.count) {
            int64_t id = fc_task_due();
            if (id < 0) {
                assert(fc_task_wait_us() >= 0);
                continue;
            }
            assert(id < FC_TASK_MAX && values[id]);
            size_t result = 0;
            int code = fc_task_resume(id, &result);
            if (code == FC_DONE) {
                assert(result == values[id]);
                values[id] = 0;
            } else {
                assert(code == FC_WAIT && !result);
            }
            assert(fc_tasks.reserved == fc_tasks.count * cost);
        }
        empty();
    }
    assert(released == ROUNDS * FC_TASK_MAX && completed + cancelled == released);
    assert(cancelled == released / 4);
    printf("HTTP limits: %zu completed, %zu cancelled, %zu released, no outstanding reservations\n",
           completed, cancelled, released);
    return fc_rt_finish(0);
}
