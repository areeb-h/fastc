/* C2a timer queue tests. No wall clock, threads, or scheduler required.
 * Compare every operation to a linear scan of an independent model. */
#include "fastc/task_timers.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

#define CAP 64

typedef struct {
    bool active;
    uint64_t ticket;
    int64_t due;
} Model;

static uint64_t random_next(uint64_t *state) {
    uint64_t x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    return *state = x;
}

static size_t minimum(const Model *m) {
    size_t best = CAP;
    for (size_t i = 0; i < CAP; ++i) {
        if (m[i].active && (best == CAP || m[i].due < m[best].due))
            best = i;
    }
    return best;
}

static void verify(const FcTimers *q, const Model *m) {
    size_t count = 0;
    for (size_t i = 0; i < CAP; ++i) {
        if (m[i].active) {
            ++count;
            assert(q->slots[i].pos < q->len);
            assert(q->heap[q->slots[i].pos] == i);
            assert(q->slots[i].ticket == m[i].ticket);
            assert(q->slots[i].due == m[i].due);
        } else {
            assert(q->slots[i].pos == SIZE_MAX);
            assert(q->slots[i].ticket == 0);
        }
    }
    assert(count == q->len && q->len <= CAP);
    for (size_t i = 0; i < q->len; ++i) {
        assert(q->heap[i] < CAP);
        assert(q->slots[q->heap[i]].pos == i);
        if (i) {
            size_t parent = q->heap[(i - 1) / FC_TIMER_ARITY];
            size_t child = q->heap[i];
            assert(m[parent].due < m[child].due ||
                   (m[parent].due == m[child].due && parent < child));
        }
    }
    size_t best = minimum(m);
    int64_t due = 0;
    assert(fc_timers_next(q, &due) == (best != CAP));
    if (best != CAP) assert(due == m[best].due);
}

static void edges(void) {
    FcTimers q;
    FcTimerSlot slots[CAP];
    size_t heap[CAP];
    FcTimerEvent event;
    int64_t due;
    fc_timers_init(&q, NULL, NULL, 0);
    assert(!fc_timers_arm(&q, 0, 1, 0));
    assert(!fc_timers_cancel(&q, 0, 1));
    assert(!fc_timers_next(&q, &due));
    assert(!fc_timers_pop(&q, INT64_MAX, &event));

    fc_timers_init(&q, slots, heap, CAP);
    assert(!fc_timers_arm(&q, CAP, 1, 0));
    assert(!fc_timers_arm(&q, 0, 0, 0));
    assert(fc_timers_arm(&q, 0, 1, INT64_MAX));
    assert(!fc_timers_arm(&q, 0, 2, INT64_MIN));
    assert(fc_timers_next(&q, &due) && due == INT64_MAX);
    assert(!fc_timers_pop(&q, INT64_MAX - 1, &event));
    assert(fc_timers_cancel(&q, 0, 1));
    assert(fc_timers_arm(&q, 0, 2, INT64_MIN));
    assert(!fc_timers_cancel(&q, 0, 1));
    assert(fc_timers_pop(&q, INT64_MIN, &event));
    assert(event.slot == 0 && event.ticket == 2 && event.due == INT64_MIN);
    assert(!fc_timers_cancel(&q, 0, 2));
    assert(fc_timers_arm(&q, 0, 3, INT64_MAX));
    assert(fc_timers_pop(&q, INT64_MAX, &event));
    assert(event.ticket == 3 && event.due == INT64_MAX);

    /* Full queue, equal deadlines, stable slot ordering. */
    for (size_t i = CAP; i > 0; --i)
        assert(fc_timers_arm(&q, i - 1, 4, 7));
    assert(!fc_timers_arm(&q, CAP, 5, 7));
    assert(!fc_timers_arm(&q, 0, 5, 7));
    for (size_t i = 0; i < CAP; ++i) {
        assert(fc_timers_pop(&q, 7, &event));
        assert(event.slot == i && event.ticket == 4 && event.due == 7);
    }
    assert(q.len == 0);
}

static void differential(uint64_t seed) {
    FcTimers q;
    FcTimerSlot slots[CAP];
    size_t heap[CAP];
    Model m[CAP] = {0};
    FcTimerEvent event;
    uint64_t ticket = 0;
    fc_timers_init(&q, slots, heap, CAP);
    for (size_t step = 0; step < 2000; ++step) {
        uint64_t r = random_next(&seed);
        size_t slot = (size_t)(r % CAP);
        int64_t due = (int64_t)(random_next(&seed) % 101) - 50;
        switch ((r >> 8) % 5) {
        case 0: {
            bool ok = fc_timers_arm(&q, slot, ++ticket, due);
            assert(ok == !m[slot].active);
            if (ok) m[slot] = (Model){ true, ticket, due };
            break;
        }
        case 1: {
            bool active = m[slot].active;
            assert(fc_timers_cancel(&q, slot, m[slot].ticket) == active);
            m[slot].active = false;
            break;
        }
        case 2:
            assert(!fc_timers_cancel(&q, slot, 0));
            assert(!fc_timers_cancel(&q, slot, ticket + 1));
            break;
        case 3: {
            bool ok=m[slot].active && due<=m[slot].due;
            assert(!fc_timers_tighten(&q,slot,ticket+1,due));
            assert(fc_timers_tighten(&q,slot,m[slot].ticket,due)==ok);
            if (ok) m[slot].due=due;
            break;
        }
        default: {
            size_t best = minimum(m);
            bool ready = best != CAP && m[best].due <= due;
            assert(fc_timers_pop(&q, due, &event) == ready);
            if (ready) {
                assert(event.slot == best && event.ticket == m[best].ticket &&
                       event.due == m[best].due);
                m[best].active = false;
            }
            break;
        }
        }
        verify(&q, m);
    }
    for (size_t best; (best = minimum(m)) != CAP;) {
        assert(fc_timers_pop(&q, INT64_MAX, &event));
        assert(event.slot == best && event.ticket == m[best].ticket);
        m[best].active = false;
        verify(&q, m);
    }
    assert(!fc_timers_pop(&q, INT64_MAX, &event));
}

/* High occupancy, mixed deadlines, arbitrary removal and tightening.
 * Independent sorted oracle checks the complete remaining expiry order. */
static int compare_event(const void *a, const void *b) {
    const FcTimerEvent *x=a, *y=b;
    if (x->due != y->due) return x->due < y->due ? -1 : 1;
    return (x->slot > y->slot) - (x->slot < y->slot);
}

static void dense(void) {
    enum { N=50000 };
    FcTimerSlot *slots=calloc(N,sizeof(*slots));
    size_t *heap=calloc(N,sizeof(*heap));
    FcTimerEvent *expected=calloc(N,sizeof(*expected));
    assert(slots && heap && expected);
    FcTimers q;
    uint64_t seed=UINT64_C(0x91acb324);
    for (unsigned round=0;round<8;++round) {
        fc_timers_init(&q,slots,heap,N);
        for (size_t i=0;i<N;++i) {
            int64_t due=(int64_t)(random_next(&seed)%100000);
            expected[i]=(FcTimerEvent){i,i+1,due};
            assert(fc_timers_arm(&q,i,i+1,due));
        }
        size_t count=0;
        for (size_t i=0;i<N;++i) {
            uint64_t choice=random_next(&seed)%4;
            FcTimerEvent e=expected[i];
            if (choice==0) {
                assert(fc_timers_cancel(&q,i,i+1));
                continue;
            }
            if (choice==1) {
                e.due-=100000;
                assert(fc_timers_tighten(&q,i,i+1,e.due));
            }
            expected[count++]=e;
        }
        qsort(expected,count,sizeof(*expected),compare_event);
        assert(q.len==count);
        for (size_t i=0;i<count;++i) {
            FcTimerEvent e;
            assert(fc_timers_pop(&q,INT64_MAX,&e));
            assert(e.slot==expected[i].slot && e.ticket==expected[i].ticket &&
                   e.due==expected[i].due);
        }
        assert(!q.len);
    }
    free(expected); free(heap); free(slots);
}

int main(void) {
    dense();
    edges();
    for (uint64_t seed = 1; seed <= 200; ++seed)
        differential(seed);
    puts("timer queue: edge cases, 400000 dense admissions and 400000 differential operations passed");
    return 0;
}
