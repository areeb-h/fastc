/* Tasks that suspend (ADR 0107, slice C1).
 *
 * A function that can reach a suspension point is lowered to a stackless
 * frame and a step function (crates/emit_c/src/frame.rs). A step runs until
 * the function finishes (FC_DONE), suspends (FC_WAIT, with its resume point
 * saved in its frame) or has unwound after cancellation (FC_UNWOUND, every
 * owned value released). A resumable caller steps its callee's frame and
 * suspends with it; a direct caller runs the callee as a task to completion
 * with fc_task_run.
 *
 * C1 has one root task per thread and one suspension point that waits,
 * std.time's sleep: when the root waits, nothing else can run, so the run
 * loop sleeps until the timer is due. In std.http (C2) each parked
 * request instead shares its worker's timer queue and event loop.
 *
 * This header is included only by programs that contain a function that can
 * suspend, so a program that can't links none of it. Everything here is
 * static: the state belongs to the one translation unit of the program.
 */
#ifndef FASTC_TASK_H
#define FASTC_TASK_H

#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "fastc/task_timers.h"

enum { FC_DONE = 0, FC_WAIT = 1, FC_UNWOUND = 2 };

/* Frames up to this many 16-byte units are kept on a free list for reuse
 * (release builds only: debug builds free each one, so AddressSanitizer
 * sees any use after the frame is gone). */
#define FC_FRAME_CLASSES 64

static struct {
    /* Nested run loops: 1 is the root task. A direct function that calls
     * one that can suspend runs it to completion in a loop of its own. */
    unsigned depth;
    /* Set when the root task is cancelled: each frame unwinds at its
     * resume point. */
    bool cancelled;
    /* The monotonic time a sleeping task is due, if one is. */
    bool timer;
    int64_t wake;
    /* Frames allocated and not yet freed: debug builds check each run
     * loop gives back every frame it took. */
    size_t live;
    void *free_frames[FC_FRAME_CLASSES];
#ifdef FC_TASK_FRAME_BUDGET
    /* Opt-in C2 only. Charge rounded live heap-frame bytes against the
     * admitted reservation. Budgeted frames bypass the C1 cache. */
    bool budgeted;
    size_t frame_bytes, frame_limit, frame_peak;
#endif
#ifdef FC_DEBUG
    /* Debug builds only, so tests can check cleanup at every suspension
     * point: FASTC_CANCEL_AT=N cancels the root task at its Nth
     * suspension, FASTC_CANCEL_SITE=N at the Nth suspension whose chain of
     * resume points (one per frame, from the one that waits to the root)
     * includes one no earlier suspension did. Cancelling at N = 1, 2, ...
     * until the program ends uncancelled unwinds every resume point it
     * reaches at least once. */
    uint64_t waits, cancel_at, cancel_site;
    bool cancel_read;
    /* The resume points of the frames that suspended since the last
     * wait, innermost first, and every one seen so far (an open-addressed
     * set: a function's name and a resume point). */
    struct FcSite { const char *fn; uint32_t pc; } chain[64], seen[8192];
    size_t nchain, nseen;
    uint64_t sites;
#endif
} fc_task_state;

#if defined(FC_TASK_FRAME_BUDGET) || defined(FC_HTTP_FRAME_BUDGET)
/* Exactly the allocation size used by C1: at least 16 bytes, rounded
 * upwards to 16. Do not allow overflow even for hostile size inputs. */
static inline bool fc_frame_rounded(size_t size, size_t *bytes) {
    if (size > SIZE_MAX - 15) return false;
    *bytes = size ? (size + 15) & ~(size_t)15 : 16;
    return true;
}

static inline bool fc_frame_can_charge(size_t bytes, size_t used, size_t limit) {
    return used <= limit && bytes <= limit - used;
}
#endif

#ifdef FC_HTTP_FRAME_BUDGET
static inline void fc_http_frame_account(size_t size, bool allocate);
#endif

/* Frames: one allocation per call that can suspend, with the frame's exact
 * layout known at compile time. */
static inline __attribute__((unused)) void *fc_frame_alloc(size_t size) {
#ifdef FC_HTTP_FRAME_BUDGET
    fc_http_frame_account(size, true);
#endif
#ifdef FC_TASK_FRAME_BUDGET
    if (fc_task_state.budgeted) {
        size_t bytes;
        if (!fc_frame_rounded(size, &bytes) ||
            !fc_frame_can_charge(bytes, fc_task_state.frame_bytes, fc_task_state.frame_limit))
            fc_panic(__FILE__, __LINE__, "task frame reservation exceeded");
        if (fc_task_state.live == SIZE_MAX)
            fc_panic(__FILE__, __LINE__, "task frame count overflow");
        void *p = malloc(bytes);
        if (!p) fc_panic(__FILE__, __LINE__, "out of memory for a task frame of %zu bytes", size);
        fc_task_state.live++;
        fc_task_state.frame_bytes += bytes;
        if (fc_task_state.frame_bytes > fc_task_state.frame_peak)
            fc_task_state.frame_peak = fc_task_state.frame_bytes;
        return p;
    }
#endif
    size_t units = (size + 15) / 16;
    fc_task_state.live++;
#ifndef FC_DEBUG
    if (units < FC_FRAME_CLASSES && fc_task_state.free_frames[units]) {
        void *p = fc_task_state.free_frames[units];
        fc_task_state.free_frames[units] = *(void **)p;
        return p;
    }
#endif
    void *p = malloc(units ? units * 16 : 16);
    if (!p) fc_panic(__FILE__, __LINE__, "out of memory for a task frame of %zu bytes", size);
    return p;
}

static inline __attribute__((unused)) void fc_frame_free(void *p, size_t size) {
#ifdef FC_HTTP_FRAME_BUDGET
    fc_http_frame_account(size, false);
#endif
#ifdef FC_TASK_FRAME_BUDGET
    if (fc_task_state.budgeted) {
        size_t bytes;
        if (!p || !fc_frame_rounded(size, &bytes) ||
            !fc_task_state.live || bytes > fc_task_state.frame_bytes)
            fc_panic(__FILE__, __LINE__, "task frame accounting underflow");
        fc_task_state.live--;
        fc_task_state.frame_bytes -= bytes;
        free(p);
        return;
    }
#endif
    size_t units = (size + 15) / 16;
    fc_task_state.live--;
#ifndef FC_DEBUG
    if (units < FC_FRAME_CLASSES) {
        *(void **)p = fc_task_state.free_frames[units];
        fc_task_state.free_frames[units] = p;
        return;
    }
#endif
    (void)units;
    free(p);
}

/* Request tasks (ADR 0107, slice C2): a call std.http starts with
 * `task_call` runs as a task of its own. Its first step runs at once, on
 * a record on the caller's stack, with nothing else done: a handler that
 * finishes there costs a few stores. One that suspends is parked in the
 * task table, with its timer, the allocator it was using (a region it
 * entered) and std.log's request context; the server loop resumes it
 * when its timer is due, or cancels it. The table is bounded (FC_TASK_MAX,
 * std.http's `max_in_flight`): a call that finds it full isn't started.
 * One thread owns the table. */
#ifndef FC_TASK_MAX
#define FC_TASK_MAX 1024
#endif

typedef struct FcTask {
    void *frame;
    int (*step)(void *);
    void (*take)(void *, void *);   /* moves the result out, frees the frame */
    void (*unparam)(void *);        /* releases the parameters the task owns */
    void (*free)(void *);           /* frees an unwound frame */
    int64_t due;                    /* when its sleep ends, if `timed` */
#ifdef FC_HTTP_FRAME_BUDGET
    size_t reserve, charged;        /* rounded live suspension frames */
    int64_t deadline;               /* absolute monotonic nanoseconds */
#endif
    uint64_t ticket;                /* of the task's armed timer, 0 when none */
    unsigned depth;                 /* of the fc_task_run that parked it */
    bool used, cancelled, timed;
    FcAlloc al;
    FcScratchState scratch;         /* std.json's open arrays (fc_scratch_enter) */
#ifdef FASTC_LOG_CONTEXT
    __typeof__(fastc_ctx) log;
    void (*panic_hook)(const char *, int, const char *);
#endif
} FcTask;

static struct {
    FcTask *task;                   /* the task running, NULL for the root */
    FcTask *tasks;
    FcTimerSlot *slots;
    size_t *heap;
    FcTimers timers;
    size_t *free_ids, nfree, count;
    uint64_t tickets;
#ifdef FC_HTTP_FRAME_BUDGET
    size_t reserved;                /* sum of request reservations on this worker */
#endif
    int64_t last;                   /* the id the last task_call parked, or -1 */
} fc_tasks;

static inline __attribute__((unused)) bool fc_task_cancelled(void) {
    return fc_tasks.task ? fc_tasks.task->cancelled : fc_task_state.cancelled;
}

static inline int64_t fc_task_now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t) != 0) fc_panic(__FILE__, __LINE__, "the monotonic clock failed");
    return (int64_t)t.tv_sec * 1000000000 + (int64_t)t.tv_nsec;
}

/* std.time's sleep inside a task: due `ns` (> 0) nanoseconds from now. The
 * caller suspends next. */
static inline __attribute__((unused)) void fc_task_sleep(int64_t ns) {
    int64_t now = fc_task_now();
    int64_t due = ns > INT64_MAX - now ? INT64_MAX : now + ns;
    if (fc_tasks.task) {
        /* A request task waits on the server loop's timers. */
        fc_tasks.task->due = due;
        fc_tasks.task->timed = true;
        return;
    }
    fc_task_state.wake = due;
    fc_task_state.timer = true;
}

/* The root task, or a task run by a direct caller, is suspended: wait until
 * it can run again. With one task that is when its timer is due. */
static void fc_task_wait(void) {
    if (fc_task_state.timer) {
        fc_task_state.timer = false;
        for (;;) {
            int64_t left = fc_task_state.wake - fc_task_now();
            if (left <= 0) break;
            struct timespec t = { .tv_sec = (time_t)(left / 1000000000), .tv_nsec = (long)(left % 1000000000) };
            nanosleep(&t, NULL);
        }
    }
#ifdef FC_DEBUG
    size_t nchain = fc_task_state.nchain;
    fc_task_state.nchain = 0;
    if (fc_task_state.depth == 1) {
        if (!fc_task_state.cancel_read) {
            fc_task_state.cancel_read = true;
            const char *at = getenv("FASTC_CANCEL_AT");
            fc_task_state.cancel_at = at ? strtoull(at, NULL, 10) : 0;
            const char *site = getenv("FASTC_CANCEL_SITE");
            fc_task_state.cancel_site = site ? strtoull(site, NULL, 10) : 0;
        }
        ++fc_task_state.waits;
        bool cancel = fc_task_state.cancel_at && fc_task_state.waits == fc_task_state.cancel_at;
        if (fc_task_state.cancel_site) {
            bool fresh = false;
            const size_t slots = sizeof fc_task_state.seen / sizeof fc_task_state.seen[0];
            for (size_t c = 0; c < nchain; c++) {
                struct FcSite s = fc_task_state.chain[c];
                size_t i = (size_t)((((uint64_t)(uintptr_t)s.fn >> 4) ^ ((uint64_t)s.pc * 0x9e3779b97f4a7c15ull)) % slots);
                while (fc_task_state.seen[i].fn && !(fc_task_state.seen[i].fn == s.fn && fc_task_state.seen[i].pc == s.pc))
                    i = (i + 1) % slots;
                /* A full set (more resume points than slots) stops counting. */
                if (!fc_task_state.seen[i].fn && fc_task_state.nseen + 1 < slots) {
                    fc_task_state.seen[i] = s;
                    fc_task_state.nseen++;
                    fresh = true;
                }
            }
            if (fresh && ++fc_task_state.sites == fc_task_state.cancel_site) cancel = true;
        }
        if (cancel) {
            fc_out_flush();
            fprintf(stderr, "fastc: cancelled the root task at suspension %llu (%s, resume point %u)\n",
                (unsigned long long)fc_task_state.waits, nchain ? fc_task_state.chain[0].fn : "?",
                nchain ? (unsigned)fc_task_state.chain[0].pc : 0u);
            fc_task_state.cancelled = true;
        }
    }
#endif
}

static void fc_task_cancel_parked(unsigned depth);

/* Runs a frame to its end: what a direct caller does with a function that
 * can suspend. Returns FC_DONE, or FC_UNWOUND if the root task was
 * cancelled; then the tasks it parked and left are cancelled too. */
static __attribute__((unused)) int fc_task_run(int (*step)(void *), void *frame) {
    size_t live = fc_task_state.live;
    /* A direct caller runs the frame to its end, outside any request task:
     * its sleeps block, as they did before C1. */
    FcTask *outer = fc_tasks.task;
    fc_tasks.task = NULL;
    fc_task_state.depth++;
    int rc;
    while ((rc = step(frame)) == FC_WAIT) fc_task_wait();
    if (rc == FC_UNWOUND && fc_tasks.count) fc_task_cancel_parked(fc_task_state.depth);
    fc_task_state.depth--;
    fc_tasks.task = outer;
#ifdef FC_DEBUG
    if (fc_task_state.live != live)
        fc_panic(__FILE__, __LINE__, "a task kept %zu frames after it ended (this is a compiler bug)", fc_task_state.live - live);
#else
    (void)live;
#endif
    return rc;
}

static __attribute__((unused)) void fc_task_table(void) {
    fc_tasks.tasks = calloc(FC_TASK_MAX, sizeof *fc_tasks.tasks);
    fc_tasks.slots = calloc(FC_TASK_MAX, sizeof *fc_tasks.slots);
    fc_tasks.heap = calloc(FC_TASK_MAX, sizeof *fc_tasks.heap);
    fc_tasks.free_ids = calloc(FC_TASK_MAX, sizeof *fc_tasks.free_ids);
    if (!fc_tasks.tasks || !fc_tasks.slots || !fc_tasks.heap || !fc_tasks.free_ids)
        fc_panic(__FILE__, __LINE__, "out of memory for the task table");
    fc_timers_init(&fc_tasks.timers, fc_tasks.slots, fc_tasks.heap, FC_TASK_MAX);
    for (size_t i = 0; i < FC_TASK_MAX; i++) fc_tasks.free_ids[i] = FC_TASK_MAX - 1 - i;
    fc_tasks.nfree = FC_TASK_MAX;
}

/* Whether a task_call may start: a suspended task needs a free slot. */
static inline __attribute__((unused)) bool fc_task_room(void) {
    return fc_tasks.count < FC_TASK_MAX;
}

#ifdef FC_HTTP_FRAME_BUDGET
/* A worker owns this ledger on its event loop thread. Reserve the full
 * sequential chain before __start, including requests that finish on
 * their first step. The compiler emits no ledger for direct-only servers. */
static inline size_t fc_http_chain_add(size_t frame, size_t child) {
    size_t own;
    if (!fc_frame_rounded(frame, &own) || child > SIZE_MAX - own) return SIZE_MAX;
    return own + child;
}

static inline bool fc_http_reserve(size_t chain, int64_t slots, int64_t request, int64_t worker) {
    if (!fc_task_room() || slots <= 0 || fc_tasks.count >= (uint64_t)slots ||
        !chain || chain == SIZE_MAX || request <= 0 || worker <= 0 ||
        chain > (uint64_t)request || chain > SIZE_MAX - fc_tasks.reserved ||
        fc_tasks.reserved + chain > (uint64_t)worker) return false;
    fc_tasks.reserved += chain;
    return true;
}

static inline void fc_http_release(FcTask *t) {
    if (!t->reserve || t->charged || t->reserve > fc_tasks.reserved)
        fc_panic(__FILE__, __LINE__, "request frame ledger mismatch");
    fc_tasks.reserved -= t->reserve;
    t->reserve = 0;
}

static inline void fc_http_frame_account(size_t size, bool allocate) {
    FcTask *t = fc_tasks.task;
    if (!t) return;
    size_t bytes;
    if (!fc_frame_rounded(size, &bytes) ||
        (allocate ? !fc_frame_can_charge(bytes, t->charged, t->reserve) : bytes > t->charged))
        fc_panic(__FILE__, __LINE__, "request frame reservation mismatch");
    t->charged = allocate ? t->charged + bytes : t->charged - bytes;
}

/* Measure each admitted task on the sleep clock, independently of
 * time spent in earlier handlers in the same batch of socket events. */
static inline int64_t fc_http_deadline(int64_t start_ns, int64_t timeout_ms) {
    const int64_t scale = INT64_C(1000000);
    if (start_ns < 0 || timeout_ms <= 0) fc_panic(__FILE__, __LINE__, "invalid request timer");
    if (timeout_ms > (INT64_MAX - start_ns) / scale) return INT64_MAX;
    return start_ns + timeout_ms * scale;
}
#endif

/* A task's first step runs on `t`, on the caller's stack. */
static inline __attribute__((unused)) FcTask *fc_task_begin(FcTask *t) {
    FcTask *outer = fc_tasks.task;
    *t = (FcTask){ .used = true };
    fc_scratch_enter(&t->scratch);
    fc_tasks.task = t;
    return outer;
}

/* The task begun on `t` finished in its first step. */
static inline __attribute__((unused)) void fc_task_end(FcTask *t, FcTask *outer) {
    fc_scratch_leave(&t->scratch);
    fc_tasks.task = outer;
}

static inline __attribute__((unused)) FcTask *fc_task_at(int64_t id) {
    if (id < 0 || id >= FC_TASK_MAX || !fc_tasks.tasks || !fc_tasks.tasks[id].used)
        fc_panic(__FILE__, __LINE__, "no task %lld (this is a runtime bug)", (long long)id);
    return &fc_tasks.tasks[id];
}

/* Checked immediately before resuming a popped task. The timer may
 * have been due first but the loop may have been busy until expiry. */
static inline __attribute__((unused)) bool fc_task_expired(int64_t id) {
#ifdef FC_HTTP_FRAME_BUDGET
    return fc_task_now() >= fc_task_at(id)->deadline;
#else
    (void)id;
    return false;
#endif
}

/* Arms the timer of parked task `id`: when its sleep ends, or at once for
 * a task that suspended without one. */
static __attribute__((unused)) void fc_task_arm(int64_t id) {
    FcTask *t = fc_task_at(id);
    t->ticket = ++fc_tasks.tickets;
    int64_t due = t->timed ? t->due : 0;
#ifdef FC_HTTP_FRAME_BUDGET
    if (due > t->deadline) due = t->deadline;
#endif
    if (!fc_timers_arm(&fc_tasks.timers, (size_t)id, t->ticket, due))
        fc_panic(__FILE__, __LINE__, "a task's timer could not be armed (this is a runtime bug)");
    t->timed = false;
}

/* The task begun on `t` suspended in its first step: it moves to a slot,
 * taking the allocator, the arrays it is decoding and the std.log context
 * it was using, and the caller's are put back (the loop runs outside any region and any request).
 * Gives its id. */
static __attribute__((unused)) int64_t fc_task_park(FcTask *t, FcTask *outer, void *frame, int (*step)(void *),
        void (*take)(void *, void *), void (*unparam)(void *), void (*free_frame)(void *), FcAlloc root_al) {
    if (!fc_tasks.tasks) fc_task_table();
    if (!fc_tasks.nfree) fc_panic(__FILE__, __LINE__, "the task table is full (this is a runtime bug)");
    int64_t id = (int64_t)fc_tasks.free_ids[--fc_tasks.nfree];
    FcTask *slot = &fc_tasks.tasks[id];
    fc_scratch_leave(&t->scratch);
    *slot = *t;
    slot->frame = frame;
    slot->step = step;
    slot->take = take;
    slot->unparam = unparam;
    slot->free = free_frame;
    slot->al = fc_rt_al;
    slot->depth = fc_task_state.depth;
    fc_rt_al = root_al;
#ifdef FASTC_LOG_CONTEXT
    slot->log = fastc_ctx;
    slot->panic_hook = fc_panic_hook;
    fastc_ctx.on = false;
    fc_panic_hook = NULL;
#endif
    fc_tasks.count++;
    fc_tasks.task = outer;
    fc_task_arm(id);
    return id;
}

/* Makes parked task `id` the one running, with its allocator and context;
 * the loop's are saved in `root`. */
static inline __attribute__((unused)) FcTask *fc_task_enter(int64_t id, FcTask *root) {
    FcTask *t = fc_task_at(id);
    root->al = fc_rt_al;
    fc_rt_al = t->al;
    fc_scratch_enter(&t->scratch);
#ifdef FASTC_LOG_CONTEXT
    root->log.on = fastc_ctx.on;
    root->panic_hook = fc_panic_hook;
    fastc_ctx = t->log;
    fc_panic_hook = t->panic_hook;
#endif
    fc_tasks.task = t;
    return t;
}

static inline __attribute__((unused)) void fc_task_leave(FcTask *t, FcTask *root) {
    t->al = fc_rt_al;
    fc_rt_al = root->al;
    fc_scratch_leave(&t->scratch);
#ifdef FASTC_LOG_CONTEXT
    t->log = fastc_ctx;
    t->panic_hook = fc_panic_hook;
    fastc_ctx.on = root->log.on;
    fc_panic_hook = root->panic_hook;
#endif
    fc_tasks.task = NULL;
}

static __attribute__((unused)) void fc_task_close(int64_t id) {
    FcTask *t = fc_task_at(id);
    if (t->ticket) fc_timers_cancel(&fc_tasks.timers, (size_t)id, t->ticket);
#ifdef FC_HTTP_FRAME_BUDGET
    fc_http_release(t);
#endif
    t->used = false;
    fc_tasks.free_ids[fc_tasks.nfree++] = (size_t)id;
    fc_tasks.count--;
}

/* Runs parked task `id` on; FC_DONE when it finished, its result moved to
 * `out` and its slot freed, FC_WAIT when it suspended again. */
static __attribute__((unused)) int fc_task_resume(int64_t id, void *out) {
    FcTask root;
    FcTask *t = fc_task_enter(id, &root);
    int rc = t->step(t->frame);
    if (rc == FC_WAIT) {
        fc_task_leave(t, &root);
        fc_task_arm(id);
        return FC_WAIT;
    }
    if (rc != FC_DONE) fc_panic(__FILE__, __LINE__, "a task unwound without being cancelled (this is a compiler bug)");
    t->unparam(t->frame);
    t->take(t->frame, out);
    fc_task_leave(t, &root);
    fc_task_close(id);
    return FC_DONE;
}

/* Cancels task `id`: it unwinds at its resume point, releasing what it
 * holds exactly once, and its frame and parameters are freed. */
static __attribute__((unused)) void fc_task_cancel(int64_t id) {
    FcTask *t = fc_task_at(id);
    t->cancelled = true;
    if (t->ticket) {
        fc_timers_cancel(&fc_tasks.timers, (size_t)id, t->ticket);
        t->ticket = 0;
    }
    FcTask root;
    fc_task_enter(id, &root);
    int rc = t->step(t->frame);
    if (rc != FC_UNWOUND)
        fc_panic(__FILE__, __LINE__, "a cancelled task didn't unwind (this is a compiler bug)");
    t->unparam(t->frame);
    t->free(t->frame);
    fc_task_leave(t, &root);
    fc_task_close(id);
}

/* Cancels the tasks parked within the fc_task_run at `depth` or deeper:
 * that run's frame unwound and nothing is left to resume them. */
static void fc_task_cancel_parked(unsigned depth) {
    for (size_t id = 0; fc_tasks.count && id < FC_TASK_MAX; id++)
        if (fc_tasks.tasks[id].used && fc_tasks.tasks[id].depth >= depth) fc_task_cancel((int64_t)id);
}

/* A task whose timer is due, or -1. */
static __attribute__((unused)) int64_t fc_task_due(void) {
    if (!fc_tasks.timers.len) return -1;
    FcTimerEvent e;
    if (!fc_timers_pop(&fc_tasks.timers, fc_task_now(), &e)) return -1;
    fc_tasks.tasks[e.slot].ticket = 0;
    return (int64_t)e.slot;
}

/* Microseconds until the next task timer is due, rounded up; -1 when
 * none is armed. */
static __attribute__((unused)) int64_t fc_task_wait_us(void) {
    int64_t due;
    if (!fc_timers_next(&fc_tasks.timers, &due)) return -1;
    int64_t left = due - fc_task_now();
    return left <= 0 ? 0 : left / 1000 + (left % 1000 != 0);
}

/* A step suspends at resume point `k`; it continues there when stepped. */
#ifdef FC_DEBUG
#define FC_SUSPEND(k) do { \
    fc_fr->pc = (k); \
    if (fc_task_state.nchain < 64) fc_task_state.chain[fc_task_state.nchain++] = (struct FcSite){ __func__, (k) }; \
    return FC_WAIT; } while (0)
#else
#define FC_SUSPEND(k) do { fc_fr->pc = (k); return FC_WAIT; } while (0)
#endif
/* A step has released everything after cancellation. */
#define FC_UNWIND() return FC_UNWOUND

#endif
