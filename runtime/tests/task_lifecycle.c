/* C2b: state machine and ownership oracle. The reference uses a flat
 * table and an array FIFO; timer selection scans all slots. No OS timing. */
#include "fastc/task_lifecycle.h"
#include <assert.h>
#include <stdio.h>

#define CAP 8
#define ROOTS 2
#define STEPS 2000

typedef struct {
    FcTaskBudget *root, *worker;
    FcTaskCost cost;
    unsigned drops;
} Frame;

static void dispose(void *p) {
    Frame *f = p;
    assert(f->drops == 0);
    /* Reservations remain live until disposal returns. */
    assert(fc_task_cost_fits(f->cost, f->root->used));
    assert(fc_task_cost_fits(f->cost, f->worker->used));
    ++f->drops;
}

typedef struct {
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget roots[ROOTS];
} Fixture;

static void init(Fixture *f, size_t capacity, FcTaskCost limit) {
    *f = (Fixture){0};
    for (size_t i = 0; i < ROOTS; ++i)
        f->roots[i].limit = (FcTaskCost){4, 20};
    fc_life_init(&f->life, f->slots, f->ready, f->timers, f->heap, capacity, limit);
}

static void edges(void) {
    Fixture f;
    FcLife *s = &f.life;
    FcTaskId a, b, c;
    FcLifeRun run;
    FcWaitId w1, w2;
    init(&f, 0, (FcTaskCost){6, 32});
    Frame fa = { &f.roots[0], &s->worker, {1, 5}, 0 };
    assert(fc_life_admit(s, fa.root, fa.cost, &fa, dispose, &a) == FC_ADMIT_IMPOSSIBLE);
    assert(!fc_life_dispatch(s, &run));
    assert(!fc_life_expire_one(s, INT64_MAX));
    init(&f, 2, (FcTaskCost){6, 32});
    Frame fb = { &f.roots[1], &s->worker, {1, 5}, 0 };
    Frame fc = { &f.roots[0], &s->worker, {1, 5}, 0 };
    assert(fc_life_admit(s, fa.root, fa.cost, &fa, dispose, &a) == FC_ADMIT_OK);
    assert(fc_life_admit(s, fb.root, fb.cost, &fb, dispose, &b) == FC_ADMIT_OK);
    assert(fc_life_admit(s, fc.root, fc.cost, &fc, dispose, &c) == FC_ADMIT_WAIT);
    assert(fc_life_cancel(s, b)); /* cancel before first step */
    assert(fc_life_cancel(s, b));
    assert(!fc_life_finish(s, b));
    assert(fc_life_dispatch(s, &run) && run.id.slot == a.slot && !run.cancelled);
    assert(!fc_life_dispatch(s, &run));
    assert(fc_life_wait(s, a, &w1));
    assert(fc_life_wake(s, w1));
    assert(!fc_life_wake(s, w1));
    assert(fc_life_dispatch(s, &run) && run.id.slot == b.slot && run.cancelled);
    assert(!fc_life_sleep(s, b, 0));
    assert(!fc_life_wait(s, b, &w2));
    assert(!fc_life_yield(s, b));
    assert(fc_life_finish(s, b) && fb.drops == 1);
    assert(!fc_life_finish(s, b));
    assert(fc_life_admit(s, fc.root, fc.cost, &fc, dispose, &c) == FC_ADMIT_OK);
    assert(c.slot == b.slot && c.generation != b.generation);
    assert(!fc_life_cancel(s, b));
    assert(fc_life_dispatch(s, &run) && run.id.slot == a.slot);
    assert(fc_life_wait(s, a, &w2));
    assert(w1.ticket != w2.ticket && !fc_life_wake(s, w1));
    assert(fc_life_cancel(s, a));
    assert(!fc_life_wake(s, w2));
    assert(fc_life_dispatch(s, &run) && run.id.slot == c.slot);
    assert(fc_life_sleep(s, c, INT64_MAX));
    assert(!fc_life_expire_one(s, INT64_MAX - 1));
    assert(fc_life_expire_one(s, INT64_MAX));
    assert(!fc_life_expire_one(s, INT64_MAX));
    assert(fc_life_dispatch(s, &run) && run.id.slot == a.slot && run.cancelled);
    assert(fc_life_finish(s, a) && fa.drops == 1);
    assert(fc_life_dispatch(s, &run) && run.id.slot == c.slot);
    assert(fc_life_cancel(s, c)); /* cancel during dispatch */
    assert(!fc_life_yield(s, c));
    assert(fc_life_finish(s, c) && fc.drops == 1);
    assert(!s->live && !s->worker.used.tasks && !s->worker.used.bytes);
    assert(!fc_life_dispatch(s, &run));

    /* Ticket exhaustion while a frame is live must not lose its ownership. */
    init(&f, 1, (FcTaskCost){1, 5});
    fa.drops = 0;
    s->sequence = UINT64_MAX - 1;
    assert(fc_life_admit(s, fa.root, fa.cost, &fa, dispose, &a) == FC_ADMIT_OK);
    assert(a.generation == UINT64_MAX);
    assert(fc_life_dispatch(s, &run));
    assert(!fc_life_wait(s, a, &w1));
    assert(!fc_life_sleep(s, a, 1));
    assert(fc_life_running(s, a) && fa.drops == 0);
    assert(fc_life_finish(s, a) && fa.drops == 1);
    assert(fc_life_admit(s, fb.root, fb.cost, &fb, dispose, &b) == FC_ADMIT_IMPOSSIBLE);
    assert(!s->live && !s->worker.used.tasks);
}

/* The model's state names intentionally differ from the implementation. */
typedef enum { EMPTY, QUEUED, EXECUTING, SLEEPING, LISTENING } State;
typedef struct {
    State state;
    bool cancelled;
    FcTaskId id;
    FcWaitId wait;
    int64_t due;
    Frame *frame;
    size_t root;
} Model;
typedef struct {
    Model slots[CAP];
    size_t fifo[CAP], count, running;
    uint64_t highest;
} Oracle;

static uint64_t rng(uint64_t *seed) {
    uint64_t x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    return *seed = x;
}

static void enqueue(Oracle *o, size_t i) {
    assert(o->count < CAP);
    o->fifo[o->count++] = i;
    o->slots[i].state = QUEUED;
    o->slots[i].wait = (FcWaitId){0};
}

static void verify(const Fixture *f, const Oracle *o) {
    const FcLife *s = &f->life;
    size_t count = 0, sleeping = 0, free_count = 0;
    FcTaskCost sums[ROOTS] = {0}, all = {0};
    bool free_seen[CAP] = {false};
    for (size_t i = s->free_head; i != SIZE_MAX; i = s->slots[i].free_next) {
        assert(i < CAP && !free_seen[i]);
        free_seen[i] = true;
        ++free_count;
    }
    for (size_t i = 0; i < CAP; ++i) {
        const Model *m = &o->slots[i];
        const FcLifeSlot *slot = &s->slots[i];
        FcLifeState states[] = { FC_LIFE_FREE, FC_LIFE_READY, FC_LIFE_RUNNING,
                                 FC_LIFE_TIMER, FC_LIFE_EVENT };
        assert(slot->state == states[m->state]);
        assert(free_seen[i] == (m->state == EMPTY));
        assert((s->ready.slots[i].ticket != 0) == (m->state == QUEUED));
        assert((s->timers.slots[i].pos != SIZE_MAX) == (m->state == SLEEPING));
        if (m->state == EMPTY) {
            assert(!slot->reservation.root && !slot->frame && !slot->dispose);
            continue;
        }
        ++count;
        assert(fc_life_valid(s, m->id) && slot->cancelled == m->cancelled);
        assert(slot->frame == m->frame && m->frame->drops == 0);
        assert(slot->reservation.root == &f->roots[m->root]);
        if (m->state == SLEEPING) {
            ++sleeping;
            assert(s->timers.slots[i].due == m->due);
            assert(s->timers.slots[i].ticket == slot->wait_ticket);
        } else if (m->state == LISTENING) {
            assert(slot->wait_ticket == m->wait.ticket);
        } else assert(!slot->wait_ticket);
        sums[m->root].tasks += m->frame->cost.tasks;
        sums[m->root].bytes += m->frame->cost.bytes;
        all.tasks += m->frame->cost.tasks;
        all.bytes += m->frame->cost.bytes;
    }
    assert(count == s->live && free_count + count == CAP);
    assert(s->running == o->running);
    assert(s->ready.len == o->count && s->timers.len == sleeping);
    size_t i = s->ready.head;
    for (size_t j = 0; j < o->count; ++j) {
        assert(i == o->fifo[j]);
        i = s->ready.slots[i].next;
    }
    assert(i == SIZE_MAX);
    assert(s->worker.used.tasks == all.tasks && s->worker.used.bytes == all.bytes);
    for (size_t r = 0; r < ROOTS; ++r)
        assert(f->roots[r].used.tasks == sums[r].tasks && f->roots[r].used.bytes == sums[r].bytes);
}

static size_t minimum(const Oracle *o, int64_t now) {
    size_t best = CAP;
    for (size_t i = 0; i < CAP; ++i) {
        const Model *m = &o->slots[i];
        if (m->state == SLEEPING && m->due <= now &&
            (best == CAP || m->due < o->slots[best].due)) best = i;
    }
    return best;
}

static void differential(uint64_t seed) {
    Fixture f;
    init(&f, CAP, (FcTaskCost){6, 32});
    FcLife *s = &f.life;
    Oracle o = { .running = SIZE_MAX };
    Frame frames[STEPS] = {0};
    bool admitted[STEPS] = {false};
    FcTaskId old[CAP] = {0};
    FcWaitId old_wait[CAP] = {0};
    for (size_t n = 0; n < STEPS; ++n) {
        uint64_t r = rng(&seed);
        size_t i = (size_t)(r % CAP), root = (size_t)((r >> 8) % ROOTS);
        Model *m = &o.slots[i];
        FcTaskId id = m->state == EMPTY ? old[i] : m->id;
        int64_t now = (int64_t)(rng(&seed) % 21) - 10;
        FcLifeRun run;
        switch ((r >> 16) % 10) {
        case 0: {
            FcTaskCost cost = {1, (size_t)(r >> 24) % 24};
            Frame *frame = &frames[n];
            *frame = (Frame){ &f.roots[root], &s->worker, cost, 0 };
            size_t wt = 0, wb = 0, rt = 0, rb = 0;
            for (size_t j = 0; j < CAP; ++j) {
                Model *x = &o.slots[j];
                if (x->state == EMPTY) continue;
                wt += x->frame->cost.tasks;
                wb += x->frame->cost.bytes;
                if (x->root == root) { rt += x->frame->cost.tasks; rb += x->frame->cost.bytes; }
            }
            FcAdmission want = cost.bytes > 20 ? FC_ADMIT_IMPOSSIBLE :
                (wt + 1 > 6 || wb + cost.bytes > 32 || rt + 1 > 4 || rb + cost.bytes > 20)
                ? FC_ADMIT_WAIT : FC_ADMIT_OK;
            FcTaskId new_id;
            assert(fc_life_admit(s, frame->root, cost, frame, dispose, &new_id) == want);
            if (want == FC_ADMIT_OK) {
                assert(new_id.slot < CAP && o.slots[new_id.slot].state == EMPTY);
                assert(new_id.generation > o.highest);
                o.highest = new_id.generation;
                o.slots[new_id.slot] = (Model){ .id = new_id, .frame = frame, .root = root };
                admitted[n] = true;
                enqueue(&o, new_id.slot);
            }
            break;
        }
        case 1: {
            bool ok = o.running == SIZE_MAX && o.count != 0;
            assert(fc_life_dispatch(s, &run) == ok);
            if (ok) {
                size_t j = o.fifo[0];
                assert(run.id.slot == j && run.id.generation == o.slots[j].id.generation);
                assert(run.frame == o.slots[j].frame && run.cancelled == o.slots[j].cancelled);
                for (size_t k = 1; k < o.count; ++k) o.fifo[k - 1] = o.fifo[k];
                --o.count;
                o.running = j;
                o.slots[j].state = EXECUTING;
            }
            break;
        }
        case 2: {
            bool ok = m->state == EXECUTING && !m->cancelled;
            assert(fc_life_yield(s, id) == ok);
            if (ok) { o.running = SIZE_MAX; enqueue(&o, i); }
            break;
        }
        case 3: {
            bool ok = m->state == EXECUTING && !m->cancelled;
            assert(fc_life_sleep(s, id, now) == ok);
            if (ok) { o.running = SIZE_MAX; m->state = SLEEPING; m->due = now; }
            break;
        }
        case 4: {
            bool ok = m->state == EXECUTING && !m->cancelled;
            FcWaitId wait;
            assert(fc_life_wait(s, id, &wait) == ok);
            if (ok) {
                assert(wait.slot == i && wait.ticket > o.highest);
                o.highest = wait.ticket;
                o.running = SIZE_MAX;
                m->state = LISTENING;
                m->wait = wait;
            }
            break;
        }
        case 5: {
            bool ok = m->state == LISTENING;
            assert(fc_life_wake(s, ok ? m->wait : old_wait[i]) == ok);
            if (ok) { old_wait[i] = m->wait; enqueue(&o, i); }
            break;
        }
        case 6: {
            bool ok = m->state != EMPTY;
            assert(fc_life_cancel(s, id) == ok);
            if (ok) {
                m->cancelled = true;
                if (m->state == LISTENING) old_wait[i] = m->wait;
                if (m->state == LISTENING || m->state == SLEEPING) enqueue(&o, i);
            }
            break;
        }
        case 7: {
            size_t best = minimum(&o, now);
            assert(fc_life_expire_one(s, now) == (best != CAP));
            if (best != CAP) enqueue(&o, best);
            break;
        }
        case 8: {
            bool ok = m->state == EXECUTING;
            assert(fc_life_finish(s, id) == ok);
            if (ok) {
                assert(m->frame->drops == 1);
                old[i] = m->id;
                *m = (Model){0};
                o.running = SIZE_MAX;
            }
            break;
        }
        default:
            assert(!fc_life_cancel(s, old[i]));
            assert(!fc_life_wake(s, old_wait[i]));
            break;
        }
        verify(&f, &o);
    }
    /* Every live frame must be runnable after cancellation and reclaimed. */
    for (size_t i = 0; i < CAP; ++i)
        if (o.slots[i].state != EMPTY) assert(fc_life_cancel(s, o.slots[i].id));
    if (o.running != SIZE_MAX) assert(fc_life_finish(s, o.slots[o.running].id));
    FcLifeRun run;
    while (fc_life_dispatch(s, &run)) {
        assert(run.cancelled);
        assert(fc_life_finish(s, run.id));
    }
    assert(!s->live && !s->worker.used.tasks && !s->worker.used.bytes);
    assert(!s->ready.len && !s->timers.len);
    for (size_t n = 0; n < STEPS; ++n)
        assert(frames[n].drops == (unsigned)admitted[n]);
}

int main(void) {
    edges();
    for (uint64_t seed = 1; seed <= 200; ++seed) differential(seed);
    puts("lifecycle: edge cases and 400000 differential operations passed");
    return 0;
}
