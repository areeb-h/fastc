/* C2a ready-queue oracle. Model uses a simple array, not linked slots. */
#include "fastc/task_ready.h"
#include <assert.h>
#include <stdio.h>

#define CAP 64

static uint64_t next_random(uint64_t *seed) {
    uint64_t x = *seed;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    return *seed = x;
}

static void verify(const FcReady *q, const FcReadyEvent *model, size_t count) {
    assert(q->len == count && count <= CAP);
    assert(q->head == (count ? model[0].slot : SIZE_MAX));
    assert(q->tail == (count ? model[count - 1].slot : SIZE_MAX));
    bool seen[CAP] = { false };
    size_t current = q->head;
    for (size_t i = 0; i < count; ++i) {
        assert(current < CAP && !seen[current]);
        seen[current] = true;
        assert(current == model[i].slot);
        assert(q->slots[current].ticket == model[i].ticket);
        assert(q->slots[current].prev == (i ? model[i - 1].slot : SIZE_MAX));
        current = q->slots[current].next;
    }
    assert(current == SIZE_MAX);
    for (size_t i = 0; i < CAP; ++i)
        if (!seen[i]) {
            assert(q->slots[i].ticket == 0);
            assert(q->slots[i].prev == SIZE_MAX && q->slots[i].next == SIZE_MAX);
        }
}

static void edges(void) {
    FcReady q;
    FcReadySlot slots[CAP];
    FcReadyEvent event;
    fc_ready_init(&q, NULL, 0);
    assert(!fc_ready_push(&q, 0, 1));
    assert(!fc_ready_cancel(&q, 0, 1));
    assert(!fc_ready_pop(&q, &event));
    fc_ready_init(&q, slots, CAP);
    assert(!fc_ready_push(&q, CAP, 1));
    assert(!fc_ready_push(&q, 0, 0));
    assert(!fc_ready_cancel(&q, 0, 0));
    for (size_t i = 0; i < CAP; ++i)
        assert(fc_ready_push(&q, i, i + 1));
    assert(!fc_ready_push(&q, 0, 123));
    assert(!fc_ready_cancel(&q, 0, 2));
    assert(fc_ready_cancel(&q, 0, 1));
    assert(fc_ready_cancel(&q, CAP / 2, CAP / 2 + 1));
    assert(fc_ready_cancel(&q, CAP - 1, CAP));
    assert(fc_ready_push(&q, 0, UINT64_MAX));
    assert(!fc_ready_cancel(&q, 0, 1));
    for (size_t i = 1; i < CAP - 1; ++i) {
        if (i == CAP / 2) continue;
        assert(fc_ready_pop(&q, &event));
        assert(event.slot == i && event.ticket == i + 1);
    }
    assert(fc_ready_pop(&q, &event));
    assert(event.slot == 0 && event.ticket == UINT64_MAX);
    assert(!fc_ready_pop(&q, &event));
    verify(&q, NULL, 0);
}

static void differential(uint64_t seed) {
    FcReady q;
    FcReadySlot slots[CAP];
    FcReadyEvent model[CAP], event;
    size_t count = 0;
    uint64_t ticket = 0;
    fc_ready_init(&q, slots, CAP);
    for (size_t step = 0; step < 2000; ++step) {
        uint64_t r = next_random(&seed);
        size_t slot = (size_t)(r % CAP);
        size_t at = 0;
        while (at < count && model[at].slot != slot) ++at;
        switch ((r >> 8) % 4) {
        case 0: {
            bool ok = fc_ready_push(&q, slot, ++ticket);
            assert(ok == (at == count));
            if (ok) model[count++] = (FcReadyEvent){ slot, ticket };
            break;
        }
        case 1: {
            bool ok = fc_ready_cancel(&q, slot, at == count ? 0 : model[at].ticket);
            assert(ok == (at < count));
            if (ok) {
                for (size_t j = at + 1; j < count; ++j)
                    model[j - 1] = model[j];
                --count;
            }
            break;
        }
        case 2:
            assert(!fc_ready_cancel(&q, slot, 0));
            assert(!fc_ready_cancel(&q, slot, ticket + 1));
            break;
        default: {
            bool ok = fc_ready_pop(&q, &event);
            assert(ok == (count != 0));
            if (ok) {
                assert(event.slot == model[0].slot && event.ticket == model[0].ticket);
                for (size_t j = 1; j < count; ++j) model[j - 1] = model[j];
                --count;
            }
            break;
        }
        }
        verify(&q, model, count);
    }
    for (size_t i = 0; i < count; ++i) {
        assert(fc_ready_pop(&q, &event));
        assert(event.slot == model[i].slot && event.ticket == model[i].ticket);
    }
    verify(&q, NULL, 0);
}

int main(void) {
    edges();
    for (uint64_t seed = 1; seed <= 200; ++seed)
        differential(seed);
    puts("ready queue: edge cases and 400000 differential operations passed");
    return 0;
}
