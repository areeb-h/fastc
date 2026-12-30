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

static size_t park_limited(size_t cost, size_t tag, int64_t deadline, size_t worker) {
    FcTask t;
    FcAlloc allocator = fc_rt_al;
    assert(fc_http_reserve(cost, FC_TASK_MAX, cost, worker));
    FcTask *outer = fc_task_begin(&t);
    t.reserve = cost;
    t.deadline = deadline;
    Frame *f = fc_frame_alloc(sizeof *f);
    *f = (Frame){.tag = tag};
    assert(step(f) == FC_WAIT);
    assert(t.charged == fc_http_chain_add(sizeof *f, fc_http_chain_add(CHILD, 0)));
    assert(t.charged <= cost);
    int64_t id = fc_task_park(&t, outer, f, step, take, unparam, drop, allocator);
    assert(id >= 0 && id < FC_TASK_MAX);
    return (size_t)id;
}

static size_t park(size_t cost, size_t tag, int64_t deadline) {
    return park_limited(cost, tag, deadline, FC_TASK_MAX * cost);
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

/* Model unequal conservative chain bounds, not just equal live charges.
 * A synchronous first-step completion must also return its entire reserve,
 * even when a different request remains parked. */
static void mixed_reservations(size_t base) {
    enum { MIXED_ROUNDS = 128 };
    const size_t small = base + 16, large = base + 48, worker = small + large;
    for (size_t round = 0; round < MIXED_ROUNDS; ++round) {
        const size_t a = park_limited(small, 1, INT64_MAX, worker);
        const size_t b = park_limited(large, 2, INT64_MAX, worker);
        assert(fc_tasks.count == 2 && fc_tasks.reserved == worker);
        assert(!fc_http_reserve(base, FC_TASK_MAX, base, worker));
        assert(fc_tasks.reserved == worker);

        fc_task_cancel((int64_t)a);
        assert(fc_tasks.count == 1 && fc_tasks.reserved == large);
        assert(!fc_http_reserve(small + 16, FC_TASK_MAX, small + 16, worker));
        const size_t c = park_limited(small, 3, INT64_MAX, worker);
        assert(c != b && fc_tasks.reserved == worker);

        while (fc_tasks.count) {
            int64_t id = fc_task_due();
            if (id < 0) continue;
            assert((size_t)id == b || (size_t)id == c);
            const size_t cost = (size_t)id == b ? large : small;
            const size_t before = fc_tasks.reserved;
            size_t result = 0;
            int code = fc_task_resume(id, &result);
            if (code == FC_WAIT) {
                assert(!result && fc_tasks.reserved == before);
                continue;
            }
            assert(code == FC_DONE && result == ((size_t)id == b ? 2u : 3u));
            assert(fc_tasks.reserved == before - cost);

            /* Fill the exact gap with a task that finishes synchronously
             * (the generated first-step FC_DONE branch). */
            const size_t spare = worker - fc_tasks.reserved;
            assert(!fc_http_reserve(spare + 16, FC_TASK_MAX, spare + 16, worker));
            assert(fc_http_reserve(spare, FC_TASK_MAX, spare, worker));
            assert(fc_tasks.reserved == worker);
            FcTask immediate;
            FcTask *outer = fc_task_begin(&immediate);
            immediate.reserve = spare;
            void *frame = fc_frame_alloc(sizeof(Frame));
            fc_frame_free(frame, sizeof(Frame));
            fc_http_release(&immediate);
            fc_task_end(&immediate, outer);
            assert(fc_tasks.reserved == worker - spare);
        }
        empty();
    }
    assert(cancelled == MIXED_ROUNDS && completed == 2 * MIXED_ROUNDS && released == 3 * MIXED_ROUNDS);
    printf("HTTP mixed frame limits: %d cancellation, %d parked completion and %d immediate completion/refill rounds passed\n",
           MIXED_ROUNDS, 2 * MIXED_ROUNDS, 2 * MIXED_ROUNDS);
    completed = cancelled = released = 0;
}

int main(void) {
    fc_out_init();
    fc_rt_init(false);
    size_t values[FC_TASK_MAX];
    size_t cost = fc_http_chain_add(sizeof(Frame), fc_http_chain_add(CHILD, 0));
    assert(cost == ((sizeof(Frame) + 15) / 16) * 16 + 32);
    boundaries(cost);
    mixed_reservations(cost);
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
