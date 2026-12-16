/* Appended to real C emitted by fastc explain-c. The runner binds
 * PROBE to the compiler's generated function name (not a hand-written
 * replacement). Both optimized and FC_DEBUG configurations are tested. */
#include "fastc/task_driver.h"
#include <assert.h>

#define FC_CAT_IMPL(a, b) a##b
#define FC_CAT(a, b) FC_CAT_IMPL(a, b)
#define PROBE_START FC_CAT(PROBE, __start)
#define PROBE_STEP FC_CAT(PROBE, __step)
#define PROBE_TAKE FC_CAT(PROBE, __take)
#define PROBE_FREE FC_CAT(PROBE, __free)
#define PROBE_FRAME FC_CAT(PROBE, __frame)
#define NAP_FRAME FC_CAT(NAP, __frame)
#define PROBE_INDEX FC_CAT(PROBE, __chain_index)
#define NAP_INDEX FC_CAT(NAP, __chain_index)

typedef struct {
    i64 input, result;
    unsigned starts, terminals;
    int status;
} ProbeArgs;

static void *probe_start(void *ptr) {
    ProbeArgs *a = ptr;
    assert(a->starts == 0);
    ++a->starts;
    return PROBE_START(a->input);
}

static void probe_terminal(void *ptr, void *frame, int status) {
    ProbeArgs *a = ptr;
    assert(a->starts == 1 && a->terminals == 0);
    ++a->terminals;
    a->status = status;
    if (status == FC_DONE) a->result = PROBE_TAKE(frame);
    else {
        assert(status == FC_UNWOUND);
        PROBE_FREE(frame);
    }
}

static size_t bounds[FC_CHAIN_COUNT];

static size_t fixture_chain_bytes(void) {
    size_t root, child;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root));
    assert(fc_frame_rounded(sizeof(NAP_FRAME), &child));
#ifdef SLEEP_FRAME
    size_t sleep;
    assert(fc_frame_rounded(sizeof(SLEEP_FRAME), &sleep));
    child += sleep;
#endif
    return root + child;
}

static size_t chain_bytes(void) {
    assert(bounds[PROBE_INDEX] != SIZE_MAX);
    return bounds[PROBE_INDEX];
}

static FcAdmission admit_probe(FcLife *life, FcTaskBudget *root,
                                FcDrivenTask *task, ProbeArgs *args, FcTaskId *id) {
    /* Compiler-produced bound; the fixture independently checks it
     * against the exact layouts and live allocations. */
    return fc_driver_admit(life, root, (FcTaskCost){1, chain_bytes()}, sizeof(PROBE_FRAME), task, args,
                           probe_start, PROBE_STEP, probe_terminal, id);
}

static void probe_round(void) {
    enum { CAP = 3 };
    FcLife life;
    FcLifeSlot slots[CAP];
    FcReadySlot ready[CAP];
    FcTimerSlot timers[CAP];
    size_t heap[CAP];
    FcTaskBudget root = { .limit = {CAP, CAP * chain_bytes()} };
    fc_life_init(&life, slots, ready, timers, heap, CAP, root.limit);
    FcDrivenTask tasks[4] = {0};
    ProbeArgs args[4] = {{.input=7}, {.input=11}, {.input=13}, {.input=17}};
    FcTaskId ids[4];
    for (size_t i = 0; i < CAP; ++i)
        assert(admit_probe(&life, &root, &tasks[i], &args[i], &ids[i]) == FC_ADMIT_OK);
    assert(admit_probe(&life, &root, &tasks[3], &args[3], &ids[3]) == FC_ADMIT_WAIT);
    assert(!tasks[3].active && !args[3].starts && !args[3].terminals);
    for (size_t i = 0; i < CAP; ++i)
        assert(!args[i].starts && !tasks[i].frame && !tasks[i].context.live);

    /* Cancel before any generated step, then cancel another while its
     * owned Block and nested frame survive a real sleep suspension. */
    assert(fc_life_cancel(&life, ids[2]));
    assert(fc_driver_dispatch(&life));
    assert(fc_driver_dispatch(&life));
#ifdef SLEEP_FRAME
    assert(tasks[0].context.live == 3 && tasks[1].context.live == 3);
#else
    assert(tasks[0].context.live == 2 && tasks[1].context.live == 2);
#endif
    assert(tasks[0].context.frame_bytes == chain_bytes());
    assert(tasks[1].context.frame_bytes == chain_bytes());
    assert(tasks[0].context.frame_peak == chain_bytes());
    assert(life.worker.used.bytes == CAP * chain_bytes());
    assert(fc_driver_dispatch(&life));
    assert(args[2].status == FC_UNWOUND && args[2].terminals == 1);
    assert(!tasks[2].active && !tasks[2].context.initialized);
    size_t root_bytes;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root_bytes));
    assert(tasks[2].peak_frame_bytes == root_bytes);
    assert(fc_life_cancel(&life, ids[0]));
    assert(admit_probe(&life, &root, &tasks[3], &args[3], &ids[3]) == FC_ADMIT_OK);
    assert(ids[3].slot == ids[2].slot && ids[3].generation != ids[2].generation);
    assert(!fc_life_cancel(&life, ids[2]));

    /* Deterministic timer delivery: no timing assumption or wall-clock
     * benchmark. Each loop makes progress or fails within 32 turns. */
    for (unsigned turn = 0; life.live && turn < 32; ++turn) {
        while (fc_life_expire_one(&life, INT64_MAX)) {}
        while (fc_driver_dispatch(&life)) {}
    }
    assert(!life.live && !life.ready.len && !life.timers.len);
    assert(!root.used.tasks && !root.used.bytes);
    assert(!life.worker.used.tasks && !life.worker.used.bytes);
    assert(args[0].status == FC_UNWOUND);
    assert(tasks[0].peak_frame_bytes == chain_bytes());
    assert(tasks[1].peak_frame_bytes == chain_bytes());
    assert(tasks[3].peak_frame_bytes == chain_bytes());
    assert(args[1].status == FC_DONE && args[1].result == 6 * args[1].input + 6);
    assert(args[3].status == FC_DONE && args[3].result == 6 * args[3].input + 6);
    for (size_t i = 0; i < 4; ++i) {
        assert(args[i].starts == 1 && args[i].terminals == 1);
        assert(!tasks[i].active && !tasks[i].frame && !tasks[i].context.initialized);
    }
    assert(!fc_task_state.live && !fc_task_state.depth && !fc_context_active);
    assert(!fc_task_state.cancelled && !fc_task_state.timer && !fc_scratch_depth());
}

/* Negative control: root fits exactly but the generated nested start
 * cannot fit. It must panic before allocating the child, never return
 * a successful result. Run in a separate process. */
static void underreserve(void) {
    FcLife life;
    FcLifeSlot slots[1];
    FcReadySlot ready[1];
    FcTimerSlot timers[1];
    size_t heap[1], root_bytes;
    assert(fc_frame_rounded(sizeof(PROBE_FRAME), &root_bytes));
    FcTaskBudget root = { .limit = {1, root_bytes} };
    fc_life_init(&life, slots, ready, timers, heap, 1, root.limit);
    FcDrivenTask task = {0};
    ProbeArgs args = {.input = 5};
    FcTaskId id;
    assert(fc_driver_admit(&life, &root, (FcTaskCost){1, root_bytes - 1},
                           sizeof(PROBE_FRAME), &task, &args,
                           probe_start, PROBE_STEP, probe_terminal, &id) == FC_ADMIT_IMPOSSIBLE);
    assert(!task.active && !args.starts && !life.live && !root.used.bytes);
    assert(fc_driver_admit(&life, &root, (FcTaskCost){1, SIZE_MAX},
                           sizeof(PROBE_FRAME), &task, &args,
                           probe_start, PROBE_STEP, probe_terminal, &id) == FC_ADMIT_IMPOSSIBLE);
    assert(!task.active && !args.starts && !life.live && !root.used.bytes);
    assert(fc_driver_admit(&life, &root, root.limit, sizeof(PROBE_FRAME),
                           &task, &args, probe_start, PROBE_STEP,
                           probe_terminal, &id) == FC_ADMIT_OK);
    fc_driver_dispatch(&life);
    abort(); /* unexpected: allocation must fail before child start */
}

int main(int argc, char **argv) {
    fc_out_init();
    fc_rt_init(true);
    if (argc == 2 && strcmp(argv[1], "underreserve") == 0) {
        underreserve();
        return 99;
    }
    assert(argc == 1);
    assert(!fc_chain_bounds(NULL, FC_CHAIN_COUNT));
    assert(!fc_chain_bounds(bounds, FC_CHAIN_COUNT - 1));
    assert(fc_chain_bounds(bounds, FC_CHAIN_COUNT));
    assert(chain_bytes() == fixture_chain_bytes());
    size_t bytes;
    assert(fc_frame_rounded(0, &bytes) && bytes == 16);
    assert(fc_frame_rounded(17, &bytes) && bytes == 32);
    assert(!fc_frame_rounded(SIZE_MAX, &bytes));
    assert(fc_frame_can_charge(1, SIZE_MAX - 1, SIZE_MAX));
    assert(!fc_frame_can_charge(2, SIZE_MAX - 1, SIZE_MAX));
    assert(!fc_frame_can_charge(0, 2, 1));
    /* Existing synchronous entry and independent arithmetic oracle. */
    assert(PROBE(11) == 72);
    assert(PROBE(17) == 108);
    for (unsigned i = 0; i < 32; ++i) probe_round();
    FcScratchState scratch = {0};
    fc_scratch_exchange(&scratch);
    fc_scratch_dispose(&scratch);
    puts("generated frames: 128 roots, admission, nested suspension, cancellation, compiler-derived exact frame budgets, slot reuse and results passed");
    return fc_rt_finish(0);
}
