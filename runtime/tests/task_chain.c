/* First-child chain reservations: charge a root once, retain every
 * ancestor's own space, lend the rest, and return in leaf-first order. */
#include "fastc/task_budget.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

static void regression(void) {
    FcTaskBudget worker = {{8,100},{0,0}};
    FcTaskBudget root = {{8,100},{0,0}};
    FcReservation a = {0}, b = {0}, c = {0}, d = {0};
    assert(fc_task_reserve(&root,&worker,(FcTaskCost){3,60},&a) == FC_ADMIT_OK);
    assert(fc_task_reserve(&root,&worker,(FcTaskCost){3,60},&b) == FC_ADMIT_WAIT);
    assert(fc_task_lend(&a,(FcTaskCost){1,40},(FcTaskCost){2,20},&c) == FC_ADMIT_OK);
    assert(fc_task_lend(&c,(FcTaskCost){1,10},(FcTaskCost){1,10},&d) == FC_ADMIT_OK);
    assert(root.used.tasks == 3 && root.used.bytes == 60);
    assert(worker.used.tasks == 3 && worker.used.bytes == 60);
    assert(!fc_task_release(&a) && !fc_task_release(&c));
    assert(fc_task_lend(&a,(FcTaskCost){1,40},(FcTaskCost){1,1},&b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_lend(&d,(FcTaskCost){1,10},(FcTaskCost){1,1},&b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_release(&d) && !fc_task_release(&d));
    assert(fc_task_release(&c) && !fc_task_release(&c));
    assert(fc_task_lend(&a,(FcTaskCost){1,40},(FcTaskCost){1,21},&b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_lend(&a,(FcTaskCost){1,40},(FcTaskCost){3,0},&b) == FC_ADMIT_IMPOSSIBLE);
    assert(fc_task_release(&a));
    assert(root.used.tasks == 0 && root.used.bytes == 0);
    assert(worker.used.tasks == 0 && worker.used.bytes == 0);
    assert(fc_task_reserve(&root,&worker,(FcTaskCost){3,60},&b) == FC_ADMIT_OK);
    assert(fc_task_release(&b));
}

enum { N = 16, ROOTS = 3 };
typedef struct {
    int parent, child, root;
    FcTaskCost cost;
    bool active;
} Model;
static uint32_t random_next(uint32_t *s) {
    *s ^= *s << 13; *s ^= *s >> 17; *s ^= *s << 5;
    return *s;
}

static void check(FcTaskBudget *roots, FcTaskBudget *worker, FcReservation *t, Model *m) {
    size_t tasks[ROOTS] = {0}, bytes[ROOTS] = {0};
    for (int i = 0; i < N; ++i) {
        if (!m[i].active) {
            assert(!t[i].root && !t[i].worker && !t[i].parent && !t[i].child);
            continue;
        }
        assert(t[i].root == &roots[m[i].root] && t[i].worker == worker);
        assert(t[i].cost.tasks == m[i].cost.tasks && t[i].cost.bytes == m[i].cost.bytes);
        assert(t[i].parent == (m[i].parent < 0 ? NULL : &t[m[i].parent]));
        assert(t[i].child == (m[i].child < 0 ? NULL : &t[m[i].child]));
        if (m[i].parent < 0) {
            tasks[m[i].root] += m[i].cost.tasks;
            bytes[m[i].root] += m[i].cost.bytes;
        }
        int at = i, depth = 0;
        while (m[at].parent >= 0) {
            int p = m[at].parent;
            assert(m[p].active && m[p].child == at && m[p].root == m[i].root);
            assert(m[at].cost.tasks < m[p].cost.tasks);
            assert(m[at].cost.bytes <= m[p].cost.bytes);
            at = p;
            assert(++depth < N);
        }
    }
    size_t wt = 0, wb = 0;
    for (int r = 0; r < ROOTS; ++r) {
        assert(roots[r].used.tasks == tasks[r] && roots[r].used.bytes == bytes[r]);
        assert(tasks[r] <= roots[r].limit.tasks && bytes[r] <= roots[r].limit.bytes);
        wt += tasks[r]; wb += bytes[r];
    }
    assert(worker->used.tasks == wt && worker->used.bytes == wb);
    assert(wt <= worker->limit.tasks && wb <= worker->limit.bytes);
}

static void model(void) {
    uint32_t seed = 0xd51234a1;
    FcTaskBudget worker = {{24,400},{0,0}}, roots[ROOTS] = {0};
    FcReservation t[N] = {0};
    Model m[N] = {0};
    for (int r = 0; r < ROOTS; ++r) roots[r].limit = (FcTaskCost){12,180};
    for (unsigned step = 0; step < 200000; ++step) {
        int i = (int)(random_next(&seed)%N);
        int p = (int)(random_next(&seed)%N);
        int r = (int)(random_next(&seed)%ROOTS);
        FcTaskCost c = {1+random_next(&seed)%6,random_next(&seed)%80};
        FcTaskCost own = {1+random_next(&seed)%3,random_next(&seed)%30};
        switch (random_next(&seed)%3) {
        case 0: {
            FcAdmission expected = FC_ADMIT_OK;
            if (m[i].active) expected = FC_ADMIT_IMPOSSIBLE;
            else if (roots[r].used.tasks+c.tasks>roots[r].limit.tasks ||
                     roots[r].used.bytes+c.bytes>roots[r].limit.bytes ||
                     worker.used.tasks+c.tasks>worker.limit.tasks ||
                     worker.used.bytes+c.bytes>worker.limit.bytes) expected = FC_ADMIT_WAIT;
            assert(fc_task_reserve(&roots[r],&worker,c,&t[i]) == expected);
            if (expected == FC_ADMIT_OK) m[i]=(Model){-1,-1,r,c,true};
            break;
        }
        case 1: {
            bool ok = i!=p && !m[i].active && m[p].active && m[p].child<0 &&
                own.tasks+c.tasks<=m[p].cost.tasks && own.bytes+c.bytes<=m[p].cost.bytes;
            assert(fc_task_lend(&t[p],own,c,&t[i]) == (ok?FC_ADMIT_OK:FC_ADMIT_IMPOSSIBLE));
            if (ok) { m[i]=(Model){p,-1,m[p].root,c,true}; m[p].child=i; }
            break;
        }
        default: {
            bool ok = m[i].active && m[i].child<0;
            assert(fc_task_release(&t[i]) == ok);
            if (ok) {
                if (m[i].parent>=0) m[m[i].parent].child=-1;
                m[i]=(Model){0};
            }
            break;
        }
        }
        check(roots,&worker,t,m);
    }
    for (int pass=0; pass<N; ++pass)
        for (int i=0; i<N; ++i)
            if (m[i].active && m[i].child<0) {
                assert(fc_task_release(&t[i]));
                if (m[i].parent>=0) m[m[i].parent].child=-1;
                m[i]=(Model){0};
            }
    check(roots,&worker,t,m);
    assert(worker.used.tasks==0 && worker.used.bytes==0);
}
int main(void) {
    regression();
    model();
    puts("chain lending: nested progress, invalid splits, leaf-first return and 200000 differential operations passed");
    return 0;
}
