/* Admission oracle: independent per-slot model recomputes all sums. */
#include "fastc/task_budget.h"
#include <assert.h>
#include <stdio.h>
#define ROOTS 4
#define SLOTS 64

typedef struct {
    bool active;
    size_t root;
    FcTaskCost cost;
} Model;

static uint64_t rng(uint64_t *s) {
    uint64_t x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    return *s = x;
}

static void edges(void) {
    FcTaskBudget worker = { .limit = { 2, SIZE_MAX } };
    FcTaskBudget root = { .limit = { 2, SIZE_MAX } };
    FcReservation a = {0}, b = {0};
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){1, SIZE_MAX}, &a) == FC_ADMIT_OK);
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){1, 1}, &b) == FC_ADMIT_WAIT);
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){1, 0}, &a) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){3, 0}, &b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_reserve(&root, &root, (FcTaskCost){1, 0}, &b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){0, 1}, &b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_reserve(&root, &worker, (FcTaskCost){1, 0}, &b) == FC_ADMIT_OK);
    assert(root.used.tasks == 2 && worker.used.bytes == SIZE_MAX);
    assert(fc_task_release(&a));
    assert(!fc_task_release(&a));
    assert(worker.used.tasks == 1 && root.used.bytes == 0);
    assert(fc_task_release(&b));
    assert(worker.used.tasks == 0 && worker.used.bytes == 0);
}

static void differential(uint64_t seed) {
    FcTaskBudget roots[ROOTS] = {0};
    FcTaskBudget worker = { .limit = {24, 12000} };
    FcReservation tokens[SLOTS] = {0};
    Model model[SLOTS] = {0};
    for (size_t i = 0; i < ROOTS; ++i)
        roots[i].limit = (FcTaskCost){8, 5000};
    for (size_t step = 0; step < 2000; ++step) {
        size_t slot = rng(&seed) % SLOTS;
        size_t root = rng(&seed) % ROOTS;
        FcTaskCost cost = {rng(&seed) % 12, rng(&seed) % 7000};
        if (rng(&seed) & 1) {
            size_t tasks = 0, bytes = 0, wt = 0, wb = 0;
            for (size_t j = 0; j < SLOTS; ++j) {
                if (!model[j].active) continue;
                wt += model[j].cost.tasks;
                wb += model[j].cost.bytes;
                if (model[j].root == root) {
                    tasks += model[j].cost.tasks;
                    bytes += model[j].cost.bytes;
                }
            }
            FcAdmission expected;
            if (model[slot].active || !cost.tasks || cost.tasks > 8 || cost.bytes > 5000)
                expected = FC_ADMIT_IMPOSSIBLE;
            else if (tasks + cost.tasks > 8 || bytes + cost.bytes > 5000 ||
                     wt + cost.tasks > 24 || wb + cost.bytes > 12000)
                expected = FC_ADMIT_WAIT;
            else expected = FC_ADMIT_OK;
            assert(fc_task_reserve(&roots[root], &worker, cost, &tokens[slot]) == expected);
            if (expected == FC_ADMIT_OK)
                model[slot] = (Model){ true, root, cost };
        } else {
            assert(fc_task_release(&tokens[slot]) == model[slot].active);
            model[slot].active = false;
        }
        FcTaskCost sums[ROOTS] = {0}, all = {0};
        for (size_t j = 0; j < SLOTS; ++j) {
            if (!model[j].active) {
                assert(!tokens[j].root && !tokens[j].worker);
                continue;
            }
            size_t r = model[j].root;
            assert(tokens[j].root == &roots[r] && tokens[j].worker == &worker);
            assert(tokens[j].cost.tasks == model[j].cost.tasks);
            assert(tokens[j].cost.bytes == model[j].cost.bytes);
            sums[r].tasks += model[j].cost.tasks;
            sums[r].bytes += model[j].cost.bytes;
            all.tasks += model[j].cost.tasks;
            all.bytes += model[j].cost.bytes;
        }
        assert(all.tasks == worker.used.tasks && all.bytes == worker.used.bytes);
        for (size_t j = 0; j < ROOTS; ++j) {
            assert(sums[j].tasks == roots[j].used.tasks);
            assert(sums[j].bytes == roots[j].used.bytes);
        }
    }
    for (size_t j = 0; j < SLOTS; ++j)
        assert(fc_task_release(&tokens[j]) == model[j].active);
    assert(!worker.used.tasks && !worker.used.bytes);
    for (size_t j = 0; j < ROOTS; ++j)
        assert(!roots[j].used.tasks && !roots[j].used.bytes);
}

int main(void) {
    edges();
    for (uint64_t seed = 1; seed <= 200; ++seed)
        differential(seed);
    puts("budget: edge cases and 400000 differential operations passed");
    return 0;
}
