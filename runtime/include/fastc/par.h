/*
 * fastc/par.h — std.par's pool (ADR 0117, slices P0 and P1).
 *
 * Only a program that imports std.par includes this header, and only such
 * a program's runtime is compiled with fastc/par_hooks.h and links
 * src/par.c: every other program's C, runtime objects and binary are what
 * they were.
 *
 * Model: fork-join. A call (FcParJob) splits `units` (elements, leaves or
 * blocks) into pieces of `grain` units. The calling thread publishes the
 * job, every pool thread and the caller claim pieces from one atomic
 * counter, and the caller returns once every piece is done and every pool
 * thread has left the job. Pieces write disjoint places of results the
 * caller allocated before the fork; a piece reads its inputs and the
 * values its worker function captured, which can't change during the
 * call (the caller is blocked in it). Results are therefore the same
 * however the pieces are split and whoever runs them.
 *
 * Failures (ADR 0117 section 5): a piece that panics stops there (fc_panic's
 * hook, per thread here, long-jumps back to the piece's runner instead of
 * exiting), one whose
 * worker fails with a typed error stops and records it; either is kept if
 * its position (the first element of its piece, in sequential order) is
 * lower than the lowest recorded so far. Pieces that start above the
 * lowest failing position are skipped; running ones stop at their next
 * check. After the join, the caller raises the recorded failure: the same
 * one the sequential program meets first, at any thread count.
 *
 * Thread safety: the pool's state is guarded by one mutex; the only
 * atomics are the piece counter and the lowest failing position, which is
 * a hint read without the lock and written under it. Workers touch no
 * reference count and allocate nothing (the checker refuses worker bodies
 * that would, ADR 0117 section 4), so the allocator and the counts stay
 * single-threaded.
 */
#ifndef FASTC_PAR_H
#define FASTC_PAR_H

#include "par_hooks.h"
#include "rt.h"

#include <setjmp.h>
#include <stdatomic.h>

/* FASTC_THREADS's largest value. */
#define FC_PAR_MAX_THREADS 1024
/* par.sum's block (ADR 0064 section 5, ADR 0117 section 3.3). */
#define FC_PAR_BLOCK 4096
/* A reduction's default leaf count is at most this (section 3.2). */
#define FC_PAR_LEAVES 4096
/* Shape-preserving calls on fewer elements run on the calling thread
 * (section 8; FASTC_PAR_CUTOFF=0 turns it off for tests). */
#define FC_PAR_MAP_CUTOFF (2 * 4096)
/* A running piece looks at the lowest failing position this often. */
#define FC_PAR_CHECK_EVERY 1024
/* A recorded panic message is cut at this many bytes. */
#define FC_PAR_MESSAGE 2048

enum { FC_PAR_OK = 0, FC_PAR_PANIC = 1, FC_PAR_ERROR = 2 };

typedef struct FcParJob FcParJob;

/* Units [lo, hi) of a job, run by one thread. */
typedef struct FcParPiece {
    i64 lo, hi;
    FcParJob *job;
} FcParPiece;

typedef void (*FcParFn)(void *env, const FcParPiece *piece);

struct FcParJob {
    /* Set by the caller before fc_par_run. */
    FcParFn fn;
    void *env;
    i64 units;      /* how many units */
    i64 scale;      /* elements per unit: a piece's position is lo * scale */
    i64 cutoff;     /* fewer units than this: the caller runs them all */
    i64 min_grain;  /* units per piece at least (`chunk:`), 0: no minimum */
    int threads;    /* threads at most, the caller included (`threads:`),
                     * 0: the pool's */
    void *err;      /* where a typed error is copied, or NULL */
    usize err_size;
    /* Set by fc_par_run. */
    i64 grain;              /* units per piece */
    atomic_llong next;      /* the next piece to claim */
    atomic_llong failed_at; /* lowest failing position, INT64_MAX: none */
    /* The failure kept: written under the pool's lock, read by the caller
     * after the join. */
    int kind;
    const char *file;
    int line;
    char message[FC_PAR_MESSAGE];
    usize trace_len;
    FcFrame trace[FC_TRACE_MAX];
};

/* Reads FASTC_THREADS and FASTC_PAR_CUTOFF; an invalid value prints why
 * and exits with 2. Run once before main by std.par's shim. */
void fc_par_configure(void);
/* The threads a call may use, the caller included. */
int fc_par_threads(void);
/* Whether FASTC_THREADS was given. */
bool fc_par_threads_given(void);
/* The CPUs the process may run on: the default thread count. */
int fc_par_cpus(void);
/* Whether pool threads have been started: a fork would lose them. */
int fc_par_started(void);
/* In a forked child (fc_par_fork): the default becomes 1 thread. */
void fc_par_forked_child(void);

/* Runs every piece of `job` and returns after the join. */
void fc_par_run(FcParJob *job);
/* Whether a piece should stop before element `at` (some lower position
 * failed); checked every FC_PAR_CHECK_EVERY elements. */
static inline bool fc_par_stop(const FcParPiece *p, i64 at) {
    return atomic_load_explicit(&p->job->failed_at, memory_order_relaxed) < at;
}
/* A worker of piece `p` failed with the typed error at `err` (job->err_size
 * bytes of a plain value): kept, with this thread's error trace, if the
 * piece is the lowest failing one so far. The piece then returns. */
void fc_par_fail(const FcParPiece *p, const void *err);
/* After the join, on the calling thread: a recorded panic is raised as
 * the sequential program raises it (noreturn); a typed error's trace is
 * installed and FC_PAR_ERROR returned, the error being in job->err. */
int fc_par_result(FcParJob *job);

/* par.sum (section 3.3): floats in ADR 0064 section 5's order, integers
 * exactly, on at most `threads` threads (0: the pool's). */
f64 fc_par_sum_float(const FcArr *a, int threads);
__int128 fc_par_sum_i64(const FcArr *a, int threads);
__int128 fc_par_sum_i32(const FcArr *a, int threads);
__int128 fc_par_sum_i16(const FcArr *a, int threads);
__int128 fc_par_sum_i8(const FcArr *a, int threads);
__int128 fc_par_sum_u64(const FcArr *a, int threads);
__int128 fc_par_sum_u32(const FcArr *a, int threads);
__int128 fc_par_sum_u16(const FcArr *a, int threads);
__int128 fc_par_sum_u8(const FcArr *a, int threads);
/* An exact total outside [lo, hi] panics at f:l naming the type. */
static inline __int128 fc_par_sum_fits(__int128 total, __int128 lo, __int128 hi, const char *type, const char *f, int l) {
    if (total < lo || total > hi) fc_panic(f, l, "integer overflow: par.sum's exact total doesn't fit in %s", type);
    return total;
}

/* A reduction's leaf size: `chunk` when given (below 1 panics at f:l),
 * else max(1, ceil(n / FC_PAR_LEAVES)). */
i64 fc_par_chunk(i64 n, bool given, i64 chunk, const char *what, const char *f, int l);
/* A shape-preserving call's `chunk:`, the fewest elements per piece: 0
 * when not given, else `chunk` (below 1 panics at f:l). */
i64 fc_par_grain(bool given, i64 chunk, const char *what, const char *f, int l);
/* Fewer elements than this run on the calling thread: two pieces of
 * `grain` elements, or FC_PAR_MAP_CUTOFF without `chunk:`. */
static inline i64 fc_par_map_cutoff(i64 grain) {
    return grain == 0 ? FC_PAR_MAP_CUTOFF : grain > INT64_MAX / 2 ? INT64_MAX : 2 * grain;
}
/* A call's `threads:`: 0 when not given, else `threads` up to
 * FC_PAR_MAX_THREADS (below 1 panics at f:l). */
int fc_par_limit(bool given, i64 threads, const char *what, const char *f, int l);

/* A forked child keeps only the forking thread (section 6.2): in the
 * program's C, std.http's serve_workers (std/http.c) included, `fork()` is
 * fc_par_fork, which refuses once the pool has started (-1, errno EBUSY,
 * the cause on stderr) and gives the child a default of one thread.
 * pid_t is int where Fastc runs (checked in src/par.c). */
int fc_par_fork(void);
#ifndef FC_PAR_POOL
#define fork(...) fc_par_fork(__VA_ARGS__)
#endif

#endif
