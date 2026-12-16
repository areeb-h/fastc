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
 * loop sleeps until the timer is due. The scheduler with timers and epoll
 * that runs many tasks is slice C2.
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

#ifdef FC_TASK_FRAME_BUDGET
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

/* Frames: one allocation per call that can suspend, with the frame's exact
 * layout known at compile time. */
static inline __attribute__((unused)) void *fc_frame_alloc(size_t size) {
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

static inline __attribute__((unused)) bool fc_task_cancelled(void) {
    return fc_task_state.cancelled;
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
    fc_task_state.wake = ns > INT64_MAX - now ? INT64_MAX : now + ns;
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

/* Runs a frame to its end: what a direct caller does with a function that
 * can suspend. Returns FC_DONE, or FC_UNWOUND if the root task was
 * cancelled. */
static __attribute__((unused)) int fc_task_run(int (*step)(void *), void *frame) {
    size_t live = fc_task_state.live;
    fc_task_state.depth++;
    int rc;
    while ((rc = step(frame)) == FC_WAIT) fc_task_wait();
    fc_task_state.depth--;
#ifdef FC_DEBUG
    if (fc_task_state.live != live)
        fc_panic(__FILE__, __LINE__, "a task kept %zu frames after it ended (this is a compiler bug)", fc_task_state.live - live);
#else
    (void)live;
#endif
    return rc;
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
