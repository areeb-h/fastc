/* std.par's pool (ADR 0117, slices P0 and P1): see fastc/par.h.
 *
 * Compiled only into the runtime of a program that imports std.par (the
 * driver includes fastc/par_hooks.h, which defines FC_PAR, in each of its
 * runtime files); without FC_PAR this file is empty. Global state, all
 * initialized before main by
 * fc_par_configure (std.par's shim calls it from a constructor) or under
 * `pool.lock`:
 *   - `config`: written once before main, read-only afterwards, except
 *     `config.threads`, which fc_par_forked_child sets in a forked child
 *     before that child can start a pool;
 *   - `told` in fc_par_fork: the calling thread only (pool threads never
 *     fork);
 *   - `pool`: the threads and the current job, guarded by `pool.lock`;
 *     `pool.generation` and `pool.busy` are written under it too, and
 *     atomic because a spinning thread (fc_par_spin) reads them without it
 *     as a hint, then decides under the lock;
 *   - `fc_par_catch`, `fc_par_hook`, `fc_par_notify` and
 *     `fc_par_no_notify`: per thread.
 */
#ifdef FC_PAR

#ifndef _GNU_SOURCE
#define _GNU_SOURCE /* sched_getaffinity and CPU_COUNT */
#endif
#define FC_PAR_POOL /* the real fork() */
#include "fastc/par.h"

#include <errno.h>
#include <fenv.h>
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
#ifdef __linux__
#include <sched.h>
#endif

static struct {
    int threads;   /* the calling thread included, 1..FC_PAR_MAX_THREADS */
    int cpus;      /* the CPUs the process may run on */
    bool given;    /* FASTC_THREADS was set */
    bool cutoff;   /* small inputs stay on the calling thread */
} config = { 1, 1, false, true };

static struct {
    pthread_mutex_t lock;
    pthread_cond_t wake;   /* a job was published */
    pthread_cond_t idle;   /* the last pool thread left the job */
    FcParJob *job;         /* the job being run, or NULL */
    atomic_ulong generation;
    atomic_int busy;       /* pool threads inside `job` */
    int started;           /* pool threads started */
    bool tried;            /* fc_par_start has run */
} pool = { PTHREAD_MUTEX_INITIALIZER, PTHREAD_COND_INITIALIZER, PTHREAD_COND_INITIALIZER, NULL, 0, 0, 0, false };

/* Where a panic inside a piece long-jumps to, on the thread running it. */
typedef struct {
    jmp_buf jump;
    const char *file;
    int line;
    char message[FC_PAR_MESSAGE];
} FcParCatch;

static _Thread_local FcParCatch *fc_par_catch;

/* fc_panic_hook, per thread (fastc/par_hooks.h). */
static _Thread_local void (*fc_par_hook)(const char *file, int line, const char *message);

void (**fc_par_panic_hook_slot(void))(const char *file, int line, const char *message) {
    return &fc_par_hook;
}

/* fc_panic_notify, per thread; inside a piece an empty slot, so a panic
 * there neither calls nor clears the calling thread's notifier
 * (fastc/par_hooks.h). Pool threads never set theirs. */
static _Thread_local void (*volatile fc_par_notify)(void);
static _Thread_local void (*volatile fc_par_no_notify)(void);

void (*volatile *fc_par_panic_notify_slot(void))(void) {
    if (!fc_par_catch) return &fc_par_notify;
    fc_par_no_notify = NULL;
    return &fc_par_no_notify;
}

void fc_par_out_flush(void) {
    if (!fc_par_catch) fc_out_flush();
}

/* The calling thread's notifier while a job runs on the pool, for a stack
 * overflow in a piece (fastc/par_hooks.h); taken by whichever thread
 * overflows first. */
static void (*_Atomic fc_par_job_notify)(void);

void fc_par_overflow_notify(void) {
    void (*notify)(void) = atomic_exchange(&fc_par_job_notify, NULL);
    if (!notify && !fc_par_catch) {
        notify = fc_par_notify;
        fc_par_notify = NULL;
    }
    if (notify) notify();
}

/* ---------------------------------------------------------------- sizing */

/* `text` for an error message: at most 32 bytes, control and non-ASCII
 * bytes escaped, since it comes from the environment. */
static void fc_par_quote(const char *text, char *out, usize cap) {
    usize n = 0;
    for (const unsigned char *c = (const unsigned char *)text; *c && n + 5 < cap; c++) {
        if ((const char *)c - text >= 32) { n += (usize)snprintf(out + n, cap - n, "…"); break; }
        if (*c >= 0x20 && *c < 0x7f && *c != '\'' && *c != '\\') out[n++] = (char)*c;
        else n += (usize)snprintf(out + n, cap - n, "\\x%02x", *c);
    }
    out[n < cap ? n : cap - 1] = '\0';
}

/* Whole numbers 1..1024 only: digits, no sign, no spaces. */
static int fc_par_parse_threads(const char *s) {
    if (!*s) return 0;
    long v = 0;
    for (const char *c = s; *c; c++) {
        if (*c < '0' || *c > '9' || c - s >= 8) return 0;
        v = v * 10 + (*c - '0');
    }
    return v >= 1 && v <= FC_PAR_MAX_THREADS ? (int)v : 0;
}

#ifdef __linux__
/* The first line of `path` that starts with `prefix`, at most cap - 1
 * bytes; false if unreadable or none does. A longer line is skipped
 * whole, never read as several. */
static bool fc_par_read_line(const char *path, const char *prefix, char *buf, usize cap) {
    FILE *f = fopen(path, "re");
    if (!f) return false;
    bool found = false, start = true;
    while (!found && fgets(buf, (int)cap, f)) {
        bool whole = strchr(buf, '\n') != NULL || feof(f);
        found = start && whole && strncmp(buf, prefix, strlen(prefix)) == 0;
        start = whole;
    }
    fclose(f);
    return found;
}

/* min over the process's cgroup v2 and its ancestors of ceil(quota /
 * period) from cpu.max, or 0 when none sets a quota or none is readable
 * (cgroup v1, no /sys/fs/cgroup, another system). */
static int fc_par_cgroup_cpus(void) {
    char line[4096];
    /* cgroup v2's entry is "0::/path", on hybrid hosts after v1's. */
    if (!fc_par_read_line("/proc/self/cgroup", "0::/", line, sizeof line)) return 0;
    char *path = line + 3;
    path[strcspn(path, "\n")] = '\0';
    if (strstr(path, "/..")) return 0;
    int best = 0;
    for (;;) {
        char file[4200], max[128];
        int w = snprintf(file, sizeof file, "/sys/fs/cgroup%s/cpu.max", strcmp(path, "/") == 0 ? "" : path);
        if (w > 0 && (usize)w < sizeof file && fc_par_read_line(file, "", max, sizeof max)) {
            long long quota = 0, period = 0;
            if (strncmp(max, "max", 3) != 0 && sscanf(max, "%lld %lld", &quota, &period) == 2 && quota > 0 && period > 0) {
                long long cpus = quota / period + (quota % period != 0);
                if (cpus < 1) cpus = 1;
                if (cpus > FC_PAR_MAX_THREADS) cpus = FC_PAR_MAX_THREADS;
                if (best == 0 || cpus < best) best = (int)cpus;
            }
        }
        char *slash = strrchr(path, '/');
        if (!slash || slash == path) {
            if (strcmp(path, "/") == 0) break;
            path[1] = '\0'; /* the root */
            continue;
        }
        *slash = '\0';
    }
    return best;
}
#endif

/* The CPUs the process may run on, lowered by a cgroup v2 quota. */
static int fc_par_default_threads(void) {
    long n = 0;
#ifdef __linux__
    cpu_set_t set;
    if (sched_getaffinity(0, sizeof set, &set) == 0) n = CPU_COUNT(&set);
#endif
    if (n <= 0) n = sysconf(_SC_NPROCESSORS_ONLN);
    if (n <= 0) n = 1;
#ifdef __linux__
    int quota = fc_par_cgroup_cpus();
    if (quota > 0 && quota < n) n = quota;
#endif
    return n > FC_PAR_MAX_THREADS ? FC_PAR_MAX_THREADS : (int)n;
}

void fc_par_configure(void) {
    config.cpus = fc_par_default_threads();
    const char *t = getenv("FASTC_THREADS");
    if (t) {
        int n = fc_par_parse_threads(t);
        if (n == 0) {
            char q[200];
            fc_par_quote(t, q, sizeof q);
            fprintf(stderr, "FASTC_THREADS must be a whole number from 1 to %d, not '%s'\n", FC_PAR_MAX_THREADS, q);
            _exit(2);
        }
        config.threads = n;
        config.given = true;
    } else {
        config.threads = config.cpus;
    }
    const char *c = getenv("FASTC_PAR_CUTOFF");
    if (c) {
        if (strcmp(c, "0") != 0 && strcmp(c, "1") != 0) {
            char q[200];
            fc_par_quote(c, q, sizeof q);
            fprintf(stderr, "FASTC_PAR_CUTOFF must be 0 (no cutoff, for tests) or 1 (the default), not '%s'\n", q);
            _exit(2);
        }
        config.cutoff = c[0] == '1';
    }
}

int fc_par_threads(void) { return config.threads; }
bool fc_par_threads_given(void) { return config.given; }
int fc_par_cpus(void) { return config.cpus; }

int fc_par_started(void) {
    pthread_mutex_lock(&pool.lock);
    int n = pool.started;
    pthread_mutex_unlock(&pool.lock);
    return n;
}

/* fc_par_fork forks only before any pool thread exists, so the child may
 * start its own pool: one its parent tried and couldn't start doesn't
 * stop it. */
void fc_par_forked_child(void) {
    if (!config.given) config.threads = 1;
    pool.tried = false;
}

_Static_assert(sizeof(pid_t) == sizeof(int), "fc_par_fork returns a pid_t as an int");

int fc_par_fork(void) {
    int started = fc_par_started();
    if (started > 0) {
        fprintf(stderr, "std.par started %d thread%s before serve_workers; call serve_workers first or set FASTC_THREADS=1\n",
                started, started == 1 ? "" : "s");
        errno = EBUSY;
        return -1;
    }
    /* Said once: FASTC_THREADS applies to each child (section 6.2). */
    static bool told;
    if (config.given && config.threads > 1 && !told) {
        told = true;
        int fit = config.cpus / config.threads;
        if (fit < 1)
            fprintf(stderr, "std.par: FASTC_THREADS=%d applies to each forked worker, and is more than the %d CPUs this process may use\n",
                    config.threads, config.cpus);
        else
            fprintf(stderr, "std.par: FASTC_THREADS=%d applies to each forked worker: more than %d worker%s run more threads than the %d CPUs this process may use\n",
                    config.threads, fit, fit == 1 ? "" : "s", config.cpus);
    }
    pid_t pid = fork();
    if (pid == 0) fc_par_forked_child();
    return (int)pid;
}

/* ---------------------------------------------------------------- running */

/* Keeps a failure at `at` if it is the lowest so far. Under the lock. */
static bool fc_par_keep(FcParJob *job, i64 at) {
    if (at >= atomic_load_explicit(&job->failed_at, memory_order_relaxed)) return false;
    atomic_store_explicit(&job->failed_at, at, memory_order_relaxed);
    return true;
}

/* The hook a piece runs under: fc_panic formatted the message (at most
 * 2048 bytes, FC_PAR_MESSAGE) and cleared the hook. */
static void fc_par_caught(const char *file, int line, const char *message) {
    FcParCatch *c = fc_par_catch;
    fc_par_catch = NULL;
    c->file = file;
    c->line = line;
    snprintf(c->message, sizeof c->message, "%s", message);
    longjmp(c->jump, 1);
}

void fc_par_fail(const FcParPiece *p, const void *err) {
    FcParJob *job = p->job;
    pthread_mutex_lock(&pool.lock);
    if (fc_par_keep(job, p->lo * job->scale)) {
        job->kind = FC_PAR_ERROR;
        memcpy(job->err, err, job->err_size);
        job->trace_len = fc_trace_len;
        usize kept = fc_trace_len < FC_TRACE_MAX ? fc_trace_len : FC_TRACE_MAX;
        memcpy(job->trace, fc_trace, kept * sizeof job->trace[0]);
    }
    pthread_mutex_unlock(&pool.lock);
}

/* Runs one piece, catching a panic in it. */
static void fc_par_piece(FcParJob *job, i64 lo, i64 hi) {
    FcParPiece piece = { lo, hi, job };
    FcParCatch c;
    /* The calling thread's own hook (a request task's), put back after. */
    void (*volatile outer)(const char *, int, const char *) = fc_par_hook;
    if (setjmp(c.jump) == 0) {
        fc_par_catch = &c;
        fc_par_hook = fc_par_caught;
        job->fn(job->env, &piece);
        fc_par_catch = NULL;
        fc_par_hook = outer;
        return;
    }
    fc_par_hook = outer;
    pthread_mutex_lock(&pool.lock);
    if (fc_par_keep(job, lo * job->scale)) {
        job->kind = FC_PAR_PANIC;
        job->file = c.file;
        job->line = c.line;
        memcpy(job->message, c.message, sizeof job->message);
    }
    pthread_mutex_unlock(&pool.lock);
}

/* Claims and runs pieces until none is left. */
static void fc_par_work(FcParJob *job) {
    for (;;) {
        i64 p = atomic_fetch_add_explicit(&job->next, 1, memory_order_relaxed);
        /* Counted without overflow for any grain from 1 to units. */
        if (p >= job->units / job->grain + (job->units % job->grain != 0)) return;
        i64 lo = p * job->grain;
        i64 hi = job->grain < job->units - lo ? lo + job->grain : job->units;
        if (atomic_load_explicit(&job->failed_at, memory_order_relaxed) < lo * job->scale) continue;
        fc_par_piece(job, lo, hi);
    }
}

/* How long a thread looks for what it waits for before it sleeps, in
 * nanoseconds (ADR 0117 section 6.1). Waking a sleeping thread costs a
 * system call and tens of microseconds, which programs that make many
 * short calls one after another would pay at each one. */
#define FC_PAR_SPIN_NS 50000

static inline void fc_par_pause(void) {
#if defined(__x86_64__) || defined(__i386__)
    __builtin_ia32_pause();
#elif defined(__aarch64__)
    __asm__ __volatile__("yield");
#endif
}

static i64 fc_par_now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (i64)t.tv_sec * 1000000000 + t.tv_nsec;
}

/* Whether a pool thread could find a new job: a hint. */
static bool fc_par_published(unsigned long seen) {
    return atomic_load_explicit(&pool.generation, memory_order_relaxed) != seen;
}

/* Whether the last pool thread has left the job: a hint. */
static bool fc_par_left(unsigned long unused) {
    (void)unused;
    return atomic_load_explicit(&pool.busy, memory_order_relaxed) == 0;
}

/* Waits up to FC_PAR_SPIN_NS for `ready`, called and returning with the
 * lock held but not holding it meanwhile. The caller then checks under
 * the lock and sleeps if it must. With more threads than CPUs, spinning
 * would only delay the thread waited for, so it returns at once. */
static void fc_par_spin(bool (*ready)(unsigned long), unsigned long seen) {
    if (ready(seen) || config.threads > config.cpus) return;
    pthread_mutex_unlock(&pool.lock);
    i64 end = fc_par_now() + FC_PAR_SPIN_NS;
    do {
        for (int i = 0; i < 32 && !ready(seen); i++) fc_par_pause();
    } while (!ready(seen) && fc_par_now() < end);
    pthread_mutex_lock(&pool.lock);
}

/* `arg` is the generation before the job the thread was started for. */
/* A pool thread's alternate signal stack, for the stack guard: room for
 * the kernel's signal frame and the handler (runtime/src/stack.c). */
#define FC_PAR_ALT_STACK (64 * 1024)
/* Each pool thread's alternate stack, held here as well as by the kernel. */
static void *fc_par_alt_stacks[FC_PAR_MAX_THREADS];
static atomic_int fc_par_alt_count;

static void *fc_par_thread(void *arg) {
    /* Every thread rounds to nearest without flush-to-zero (section 4.4). */
    fesetenv(FE_DFL_ENV);
    /* The heap, never the region a caller may be in: a region's allocator
     * is its own thread's (ADR 0117 section 7.2). Workers allocate
     * nothing yet. */
    fc_rt_al = fc_heap;
    /* A stack overflow here is reported as on the main thread: its own
     * signal stack and stack top, and SIGSEGV and SIGBUS unblocked (every
     * other signal stays with the program's own threads). Without the
     * stack, they stay blocked and a fault keeps its default action. The
     * stack lives as long as the thread, which never ends. */
    volatile char top = 0;
    void *alt = malloc(FC_PAR_ALT_STACK);
    if (alt && fc_stack_guard_thread(alt, FC_PAR_ALT_STACK, &top)) {
        int k = atomic_fetch_add(&fc_par_alt_count, 1);
        if (k < FC_PAR_MAX_THREADS) fc_par_alt_stacks[k] = alt;
        sigset_t faults;
        sigemptyset(&faults);
        sigaddset(&faults, SIGSEGV);
        sigaddset(&faults, SIGBUS);
        pthread_sigmask(SIG_UNBLOCK, &faults, NULL);
    } else {
        free(alt);
    }
    pthread_mutex_lock(&pool.lock);
    unsigned long seen = (unsigned long)(uintptr_t)arg;
    /* When this thread left its last job, or 0; and whether the job after
     * the one before came soon. Only then is the next worth spinning for:
     * calls far apart would pay for spins that never find one (as ADR
     * 0048 found for the event loop). */
    i64 left = 0;
    bool soon = false;
    for (;;) {
        if (soon) fc_par_spin(fc_par_published, seen);
        while (pool.generation == seen) pthread_cond_wait(&pool.wake, &pool.lock);
        seen = pool.generation;
        soon = left != 0 && fc_par_now() - left < 2 * FC_PAR_SPIN_NS;
        FcParJob *job = pool.job;
        if (!job) continue;
        /* A call with `threads: t` takes t - 1 pool threads besides the
         * caller; the others wait for the next job. */
        if (job->threads > 0 && pool.busy + 1 >= job->threads) continue;
        pool.busy++;
        pthread_mutex_unlock(&pool.lock);
        fc_par_work(job);
        pthread_mutex_lock(&pool.lock);
        if (--pool.busy == 0) pthread_cond_signal(&pool.idle);
        left = fc_par_now();
    }
    return NULL;
}

/* Starts the pool's threads, once, under the lock and before the first
 * job is published: FASTC_THREADS - 1 of them, the calling thread being
 * the last worker. Signals go to the program's own threads: pool threads
 * start with them all blocked, then unblock only SIGSEGV and SIGBUS once
 * they have their own alternate signal stack (fc_par_thread), so a stack
 * overflow there is reported as on the main thread. A pool thread must
 * never install the main thread's stack guard (fc_stack_guard_init) or
 * its signal stack. If a thread can't be started (a memory or thread
 * limit), the pool keeps the threads it has and says so once on stderr:
 * pieces are claimed from a shared counter and results don't depend on
 * the thread count, so a call on fewer threads gives the same answer,
 * more slowly. With none started, every call runs on the calling thread.
 * It is tried once, not at every call. */
static void fc_par_start(void) {
    if (pool.tried) return;
    pool.tried = true;
    sigset_t all, old;
    sigfillset(&all);
    pthread_sigmask(SIG_SETMASK, &all, &old);
    for (int i = 1; i < config.threads; i++) {
        pthread_t t;
        int e = pthread_create(&t, NULL, fc_par_thread, (void *)(uintptr_t)pool.generation);
        if (e != 0) {
            /* pthread_create's three errors, named without strerror, which
             * other threads of the program may be calling. */
            const char *why = e == EAGAIN ? "Resource temporarily unavailable"
                            : e == EPERM ? "Operation not permitted"
                            : e == EINVAL ? "Invalid argument" : "unknown error";
            fprintf(stderr, "std.par couldn't start thread %d of %d (%s), so it runs on %d\n",
                    i + 1, config.threads, why, i);
            break;
        }
        pthread_detach(t);
        pool.started++;
    }
    pthread_sigmask(SIG_SETMASK, &old, NULL);
}

void fc_par_run(FcParJob *job) {
    atomic_init(&job->next, 0);
    atomic_init(&job->failed_at, INT64_MAX);
    job->kind = FC_PAR_OK;
    job->trace_len = 0;
    if (job->units <= 0) return;
    /* A stack overflow in any piece of the outermost call answers this
     * thread's request (fc_par_overflow_notify). */
    bool outermost = !fc_par_catch;
    if (outermost) atomic_store(&fc_par_job_notify, fc_par_notify);
    bool alone = config.threads == 1 || job->threads == 1 || fc_par_catch || (config.cutoff && job->units < job->cutoff);
    if (alone) {
        /* Every piece in order on this thread: the same pieces' code, so
         * the same results. */
        job->grain = job->units;
        fc_par_work(job);
        if (outermost) atomic_store(&fc_par_job_notify, NULL);
        return;
    }
    pthread_mutex_lock(&pool.lock);
    fc_par_start();
    if (pool.started == 0) {
        /* No pool thread could be started: as alone. */
        pthread_mutex_unlock(&pool.lock);
        job->grain = job->units;
        fc_par_work(job);
        if (outermost) atomic_store(&fc_par_job_notify, NULL);
        return;
    }
    /* About four pieces per thread: enough to even out uneven work, few
     * enough to keep the counter cold. A reduction's units are leaves;
     * `chunk:` sets a shape-preserving call's fewest units per piece. */
    i64 joined = pool.started + 1;
    if (job->threads > 0 && job->threads < joined) joined = job->threads;
    i64 pieces = joined * 4;
    job->grain = (job->units + pieces - 1) / pieces;
    if (job->grain < job->min_grain) job->grain = job->min_grain;
    if (job->grain > job->units) job->grain = job->units;
    pool.job = job;
    pool.generation++;
    pthread_cond_broadcast(&pool.wake);
    pthread_mutex_unlock(&pool.lock);
    fc_par_work(job);
    pthread_mutex_lock(&pool.lock);
    pool.job = NULL; /* no thread joins from here on */
    fc_par_spin(fc_par_left, 0);
    while (pool.busy > 0) pthread_cond_wait(&pool.idle, &pool.lock);
    pthread_mutex_unlock(&pool.lock);
    atomic_store(&fc_par_job_notify, NULL);
}

int fc_par_result(FcParJob *job) {
    if (job->kind == FC_PAR_PANIC) fc_panic(job->file, job->line, "%s", job->message);
    if (job->kind == FC_PAR_ERROR) {
        usize kept = job->trace_len < FC_TRACE_MAX ? job->trace_len : FC_TRACE_MAX;
        memcpy(fc_trace, job->trace, kept * sizeof job->trace[0]);
        fc_trace_len = job->trace_len;
    }
    return job->kind;
}

i64 fc_par_chunk(i64 n, bool given, i64 chunk, const char *what, const char *f, int l) {
    if (given) {
        if (chunk < 1) fc_panic(f, l, "%s needs a chunk of 1 or more, not %lld", what, (long long)chunk);
        return chunk;
    }
    i64 c = n / FC_PAR_LEAVES + (n % FC_PAR_LEAVES != 0);
    return c < 1 ? 1 : c;
}

i64 fc_par_grain(bool given, i64 chunk, const char *what, const char *f, int l) {
    if (!given) return 0;
    if (chunk < 1) fc_panic(f, l, "%s needs a chunk of 1 or more, not %lld", what, (long long)chunk);
    return chunk;
}

int fc_par_limit(bool given, i64 threads, const char *what, const char *f, int l) {
    if (!given) return 0;
    if (threads < 1) fc_panic(f, l, "%s needs a thread count of 1 or more, not %lld", what, (long long)threads);
    return threads > FC_PAR_MAX_THREADS ? FC_PAR_MAX_THREADS : (int)threads;
}

/* ---------------------------------------------------------------- par.sum */

/* One block of floats: eight interleaved accumulators from +0.0, element
 * i to accumulator i mod 8, combined ((a0+a1)+(a2+a3))+((a4+a5)+(a6+a7)). */
static f64 fc_par_block_sum(const f64 *x, i64 n) {
    f64 a[8] = { 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0 };
    i64 i = 0;
    for (; i + 8 <= n; i += 8)
        for (int k = 0; k < 8; k++) a[k] += x[i + k];
    for (int k = 0; i < n; i++, k++) a[k] += x[i];
    return ((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7]));
}

typedef struct {
    const FcArr *a;
    f64 *partial;
} FcParSumFloat;

static void fc_par_sum_float_piece(void *env, const FcParPiece *p) {
    const FcParSumFloat *e = env;
    const f64 *x = (const f64 *)e->a->data;
    i64 n = (i64)e->a->len;
    for (i64 b = p->lo; b < p->hi; b++) {
        i64 s = b * FC_PAR_BLOCK, end = s + FC_PAR_BLOCK < n ? s + FC_PAR_BLOCK : n;
        e->partial[b] = fc_par_block_sum(x + s, end - s);
    }
}

/* Section 3.2's tree, in place: level k+1's value i is v[2i] + v[2i+1],
 * an odd last value moving up unchanged. */
static f64 fc_par_tree_float(f64 *v, i64 len) {
    if (len == 0) return 0.0;
    while (len > 1) {
        i64 half = len / 2;
        for (i64 k = 0; k < half; k++) v[k] = v[2 * k] + v[2 * k + 1];
        if (len & 1) v[half] = v[len - 1];
        len = half + (len & 1);
    }
    return v[0];
}

f64 fc_par_sum_float(const FcArr *a, int threads) {
    i64 n = (i64)a->len;
    i64 blocks = n / FC_PAR_BLOCK + (n % FC_PAR_BLOCK != 0);
    if (blocks == 0) return 0.0;
    usize bytes = fc_mul_size((usize)blocks, sizeof(f64));
    f64 *partial = fc_alloc(fc_rt_al, bytes);
    FcParSumFloat env = { a, partial };
    FcParJob job = { .fn = fc_par_sum_float_piece, .env = &env, .units = blocks, .scale = FC_PAR_BLOCK, .cutoff = 2, .threads = threads };
    fc_par_run(&job);
    f64 total = fc_par_tree_float(partial, blocks);
    fc_free(fc_rt_al, partial, bytes);
    return total;
}

/* Integers: exact 128-bit block partials, summed in any order. */
typedef struct {
    const FcArr *a;
    __int128 *partial;
} FcParSumInt;

#define FC_PAR_SUM_INT(NAME, T) \
    static void fc_par_sum_##NAME##_piece(void *env, const FcParPiece *p) { \
        const FcParSumInt *e = env; \
        const T *x = (const T *)e->a->data; \
        i64 n = (i64)e->a->len; \
        for (i64 b = p->lo; b < p->hi; b++) { \
            i64 s = b * FC_PAR_BLOCK, end = s + FC_PAR_BLOCK < n ? s + FC_PAR_BLOCK : n; \
            __int128 t = 0; \
            for (i64 i = s; i < end; i++) t += x[i]; \
            e->partial[b] = t; \
        } \
    } \
    __int128 fc_par_sum_##NAME(const FcArr *a, int threads) { \
        i64 n = (i64)a->len; \
        i64 blocks = n / FC_PAR_BLOCK + (n % FC_PAR_BLOCK != 0); \
        if (blocks == 0) return 0; \
        usize bytes = fc_mul_size((usize)blocks, sizeof(__int128)); \
        __int128 *partial = fc_alloc(fc_rt_al, bytes); \
        FcParSumInt env = { a, partial }; \
        FcParJob job = { .fn = fc_par_sum_##NAME##_piece, .env = &env, .units = blocks, .scale = FC_PAR_BLOCK, .cutoff = 2, .threads = threads }; \
        fc_par_run(&job); \
        __int128 total = 0; \
        for (i64 b = 0; b < blocks; b++) total += partial[b]; \
        fc_free(fc_rt_al, partial, bytes); \
        return total; \
    }

FC_PAR_SUM_INT(i64, int64_t)
FC_PAR_SUM_INT(i32, int32_t)
FC_PAR_SUM_INT(i16, int16_t)
FC_PAR_SUM_INT(i8, int8_t)
FC_PAR_SUM_INT(u64, uint64_t)
FC_PAR_SUM_INT(u32, uint32_t)
FC_PAR_SUM_INT(u16, uint16_t)
FC_PAR_SUM_INT(u8, uint8_t)

#else
/* Without FC_PAR the runtime has no pool. */
typedef int fc_par_unused;
#endif
