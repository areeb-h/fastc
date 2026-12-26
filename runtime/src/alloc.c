#define _GNU_SOURCE /* mremap */
#include "fastc/alloc.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#ifdef FC_PAR
#include <pthread.h>
#endif

/* ---------------------------------------------------------------- size limit
 *
 * No single block may be larger than the machine's physical memory. Such a
 * request can never be met, but with overcommit the kernel grants it and
 * the process is killed for lack of memory part way through filling it,
 * possibly with other processes. Refusing it here turns that into the
 * allocator's NULL, which callers report as the usual "out of memory"
 * panic. The limit is read once; if the system can't say, there is none.
 */

static usize phys_limit(void) {
    static usize cached; /* 0: not read yet */
    usize limit = __atomic_load_n(&cached, __ATOMIC_RELAXED);
    if (limit) return limit;
    limit = SIZE_MAX;
#if defined(_SC_PHYS_PAGES) && defined(_SC_PAGESIZE)
    long pages = sysconf(_SC_PHYS_PAGES), page = sysconf(_SC_PAGESIZE);
    usize bytes;
    if (pages > 0 && page > 0 && !__builtin_mul_overflow((usize)pages, (usize)page, &bytes)) limit = bytes;
#endif
    __atomic_store_n(&cached, limit, __ATOMIC_RELAXED);
    return limit;
}

/* ---------------------------------------------------------------- heap
 *
 * On Linux, a block of BIG bytes or more gets its own mapping, rounded up
 * to whole 2 MiB pages, aligned to 2 MiB and marked for huge pages. Filling
 * a large array then takes one page fault per 2 MiB instead of one per
 * 4 KiB, which is most of the cost of building it. Such a block grows with
 * mremap, in place when it can, otherwise moved to a 2 MiB-aligned address
 * so its huge pages move whole instead of being split. The cost is up to
 * 2 MiB of memory per large block. Smaller blocks use malloc.
 */

#if defined(__linux__)
#include <sys/mman.h>

#define BIG ((usize)2 << 20)

static usize big_len(usize n) {
    usize rounded;
    if (__builtin_add_overflow(n, BIG - 1, &rounded))
        fc_panic(FC_LOC, "allocation size overflow rounding %zu bytes", n);
    return rounded & ~(BIG - 1);
}

/* A 2 MiB-aligned range of len bytes, reserved but not yet usable. */
static unsigned char *big_reserve(usize len) {
    usize reserve;
    if (__builtin_add_overflow(len, BIG, &reserve)) return NULL;
    unsigned char *p = mmap(NULL, reserve, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    if (p == MAP_FAILED) return NULL;
    unsigned char *a = (unsigned char *)(((uintptr_t)p + BIG - 1) & ~(uintptr_t)(BIG - 1));
    if (a > p) munmap(p, (usize)(a - p));
    munmap(a + len, (usize)(p + BIG - a));
    return a;
}

static void *big_resize(void *old, usize old_size, usize new_size) {
    /* Reject unrepresentable requests through the allocator's NULL contract. */
    if (new_size > SIZE_MAX - (BIG - 1)) return NULL;
    usize len = big_len(new_size);
    void *p;
    if (old_size >= BIG) {
        usize old_len = big_len(old_size);
        if (old_len == len) return old;
        p = mremap(old, old_len, len, 0);
        if (p == MAP_FAILED) {
            unsigned char *to = big_reserve(len);
            if (!to) return NULL;
            p = mremap(old, old_len, len, MREMAP_MAYMOVE | MREMAP_FIXED, to);
            if (p == MAP_FAILED) {
                munmap(to, len);
                return NULL;
            }
        }
    } else {
        unsigned char *to = big_reserve(len);
        if (!to) return NULL;
        if (mprotect(to, len, PROT_READ | PROT_WRITE) != 0) {
            munmap(to, len);
            return NULL;
        }
        if (old) {
            memcpy(to, old, old_size);
            free(old);
        }
        p = to;
    }
#ifdef FC_RESEARCH_NO_HUGEPAGE
    madvise(p, len, MADV_NOHUGEPAGE);
#else
    madvise(p, len, MADV_HUGEPAGE);
#endif
    return p;
}

static void *heap_fn(void *ctx, void *old, usize old_size, usize new_size) {
    (void)ctx;
    if (!old) old_size = 0;
    if (new_size > phys_limit()) return NULL;
    if (new_size >= BIG) return big_resize(old, old_size, new_size);
    if (old_size >= BIG) {
        void *p = NULL;
        if (new_size) {
            p = malloc(new_size);
            if (!p) return NULL;
            memcpy(p, old, new_size);
        }
        munmap(old, big_len(old_size));
        return p;
    }
    if (new_size == 0) {
        free(old);
        return NULL;
    }
    return old ? realloc(old, new_size) : malloc(new_size);
}
#else
static void *heap_fn(void *ctx, void *old, usize old_size, usize new_size) {
    (void)ctx, (void)old_size;
    if (new_size > phys_limit()) return NULL;
    if (new_size == 0) {
        free(old);
        return NULL;
    }
    return old ? realloc(old, new_size) : malloc(new_size);
}
#endif

#ifdef FC_RESEARCH_ALLOC_WORK
/* Single-threaded diagnostic only: requested work, not physical copies. */
static usize work_calls, work_old, work_new;
static void work_report(void) {
    fprintf(stderr, "alloc_work calls=%zu old_bytes=%zu new_bytes=%zu\n",
            work_calls, work_old, work_new);
}
static void *work_heap(void *ctx, void *old, usize old_size, usize new_size) {
    if (!work_calls && atexit(work_report) != 0) abort();
    if (__builtin_add_overflow(work_calls, (usize)1, &work_calls) ||
        __builtin_add_overflow(work_old, old ? old_size : 0, &work_old) ||
        __builtin_add_overflow(work_new, new_size, &work_new)) abort();
    return heap_fn(ctx, old, old_size, new_size);
}
const FcAlloc fc_heap = { work_heap, NULL };
#elif defined(FC_RESOURCE_METRICS)
FcAllocMetrics fc_alloc_metrics;
static void count(u64 *c, u64 n) {
    if (__builtin_add_overflow(*c, n, c)) *c = UINT64_MAX;
}
static void *metered_heap(void *ctx, void *old, usize old_size, usize new_size) {
    FcAllocMetrics *m = &fc_alloc_metrics;
    if (!old) old_size = 0;
    if (!old && new_size) {
        count(&m->allocations, 1);
    } else if (old && !new_size) {
        count(&m->frees, 1);
    } else if (old) {
        count(&m->resizes, 1);
    }
    if (new_size > old_size) {
        count(&m->bytes_allocated, new_size - old_size);
        count(&m->live_bytes, new_size - old_size);
    } else {
        u64 freed = old_size - new_size;
        m->live_bytes = freed < m->live_bytes ? m->live_bytes - freed : 0;
    }
    if (m->live_bytes > m->peak_live_bytes) m->peak_live_bytes = m->live_bytes;
    return heap_fn(ctx, old, old_size, new_size);
}
const FcAlloc fc_heap = { metered_heap, NULL };
#else
const FcAlloc fc_heap = { heap_fn, NULL };
#endif

/* A region hands out blocks at multiples of this. */
#define ALIGN (_Alignof(max_align_t))

/* ---------------------------------------------------------------- secret wipe
 *
 * Un-eliminable memory erasure and zero-overhead heap secret tracking.
 * When no Secret[T] is live (fc_secret_live_hint == 0), fc_free / fc_grow /
 * fc_realloc / fc_region_free take a single predicted-not-taken branch and
 * touch neither locks nor tables.
 */

#if defined(__GNUC__) || defined(__clang__)
__attribute__((noinline))
#endif
void fc_wipe(void *p, usize n) {
    if (!p || !n) return;
#if defined(__wasm__)
    volatile unsigned char *bytes = (volatile unsigned char *)p;
    for (usize i = 0; i < n; i++) bytes[i] = 0;
#elif defined(__GNUC__) || defined(__clang__)
    memset(p, 0, n);
    __asm__ __volatile__("" : : "r"(p) : "memory");
#else
    volatile unsigned char *bytes = (volatile unsigned char *)p;
    for (usize i = 0; i < n; i++) bytes[i] = 0;
#endif
}

usize fc_secret_live_hint = 0;

#define SEC_INLINE_CAP 256u
#define SEC_GONE ((void *)1)

static void *sec_inline[SEC_INLINE_CAP];
static void **sec_tab = sec_inline;
static usize sec_cap = SEC_INLINE_CAP;
static usize sec_used = 0;
static usize sec_live = 0;

#ifdef FC_PAR
static pthread_mutex_t sec_lock = PTHREAD_MUTEX_INITIALIZER;
#define SEC_LOCK()   pthread_mutex_lock(&sec_lock)
#define SEC_UNLOCK() pthread_mutex_unlock(&sec_lock)
static inline void sec_publish_live(usize n) {
    __atomic_store_n(&fc_secret_live_hint, n, __ATOMIC_RELEASE);
}
#else
#define SEC_LOCK()   ((void)0)
#define SEC_UNLOCK() ((void)0)
static inline void sec_publish_live(usize n) {
    fc_secret_live_hint = n;
}
#endif

static usize sec_slot(const void *p, usize cap) {
    return (usize)(((uintptr_t)p >> 4) * 0x9E3779B97F4A7C15ull) & (cap - 1);
}

static bool sec_rehash_locked(usize new_cap) {
    if (new_cap <= SEC_INLINE_CAP && sec_tab == sec_inline) {
        void *tmp[SEC_INLINE_CAP];
        usize count = 0;
        for (usize i = 0; i < sec_cap; i++)
            if (sec_tab[i] && sec_tab[i] != SEC_GONE) tmp[count++] = sec_tab[i];
        memset(sec_inline, 0, sizeof sec_inline);
        sec_used = 0;
        for (usize i = 0; i < count; i++) {
            usize j = sec_slot(tmp[i], SEC_INLINE_CAP);
            while (sec_inline[j]) j = (j + 1) & (SEC_INLINE_CAP - 1);
            sec_inline[j] = tmp[i];
            sec_used++;
        }
        return true;
    }
    void **next = calloc(new_cap, sizeof *next);
    if (!next) return false;
    usize used = 0;
    for (usize i = 0; i < sec_cap; i++) {
        void *p = sec_tab[i];
        if (!p || p == SEC_GONE) continue;
        usize j = sec_slot(p, new_cap);
        while (next[j]) j = (j + 1) & (new_cap - 1);
        next[j] = p;
        used++;
    }
    if (sec_tab != sec_inline) free(sec_tab);
    sec_tab = next;
    sec_cap = new_cap;
    sec_used = used;
    return true;
}

static void sec_reset_if_empty_locked(void) {
    if (sec_live != 0) return;
    if (sec_tab != sec_inline) {
        free(sec_tab);
        sec_tab = sec_inline;
        sec_cap = SEC_INLINE_CAP;
        memset(sec_inline, 0, sizeof sec_inline);
        sec_used = 0;
    } else if (sec_used >= 64) {
        memset(sec_inline, 0, sizeof sec_inline);
        sec_used = 0;
    }
}

void fc_secret_track(void *ptr) {
    if (!ptr || ptr == SEC_GONE) return;
    SEC_LOCK();
    if ((sec_used + 1) * 2 >= sec_cap) {
        usize next_cap = sec_cap;
        if ((sec_live + 1) * 4 > sec_cap) {
            if (__builtin_mul_overflow(sec_cap, (usize)2, &next_cap)) {
                SEC_UNLOCK();
                fc_panic(FC_LOC, "secret tracking table size overflow");
            }
        }
        if (!sec_rehash_locked(next_cap)) {
            SEC_UNLOCK();
            fc_panic(FC_LOC, "out of memory tracking secret allocations");
        }
    }
    usize mask = sec_cap - 1;
    usize first_gone = SIZE_MAX;
    for (usize j = sec_slot(ptr, sec_cap);; j = (j + 1) & mask) {
        void *cur = sec_tab[j];
        if (cur == ptr) {
            SEC_UNLOCK();
            return;
        }
        if (cur == SEC_GONE) {
            if (first_gone == SIZE_MAX) first_gone = j;
        } else if (!cur) {
            usize dst = first_gone != SIZE_MAX ? first_gone : j;
            if (first_gone == SIZE_MAX) sec_used++;
            sec_tab[dst] = ptr;
            sec_live++;
            sec_publish_live(sec_live);
            SEC_UNLOCK();
            return;
        }
    }
}

bool fc_secret_is_tracked(const void *ptr) {
    if (!ptr || ptr == SEC_GONE || !fc_secret_any_live()) return false;
    SEC_LOCK();
    usize mask = sec_cap - 1;
    bool found = false;
    for (usize j = sec_slot(ptr, sec_cap); sec_tab[j]; j = (j + 1) & mask) {
        if (sec_tab[j] == ptr) {
            found = true;
            break;
        }
    }
    SEC_UNLOCK();
    return found;
}

static bool sec_take(void *ptr) {
    if (!ptr || ptr == SEC_GONE || !fc_secret_any_live()) return false;
    SEC_LOCK();
    usize mask = sec_cap - 1;
    bool found = false;
    for (usize j = sec_slot(ptr, sec_cap); sec_tab[j]; j = (j + 1) & mask) {
        if (sec_tab[j] == ptr) {
            sec_tab[j] = SEC_GONE;
            sec_live--;
            sec_reset_if_empty_locked();
            sec_publish_live(sec_live);
            found = true;
            break;
        }
    }
    SEC_UNLOCK();
    return found;
}

static bool sec_drop_locked(usize i) {
    sec_tab[i] = SEC_GONE;
    sec_live--;
    return true;
}

/* Untracks the blocks in a region chunk's used bytes; false when none was
 * tracked. Blocks start at multiples of ALIGN from `base`, so a chunk
 * holding few is looked up block by block, and one holding more than the
 * table has slots by reading the table: leaving a region costs no more
 * than what it allocated, however many secrets are live elsewhere. */
static bool sec_untrack_range(const void *base, usize len) {
    if (!base || !len || !fc_secret_any_live()) return false;
    SEC_LOCK();
    uintptr_t lo = (uintptr_t)base;
    usize mask = sec_cap - 1;
    bool found = false;
    if (len / ALIGN < sec_cap) {
        for (usize at = 0; at < len; at += ALIGN) {
            const void *p = (const char *)base + at;
            for (usize j = sec_slot(p, sec_cap); sec_tab[j]; j = (j + 1) & mask) {
                if (sec_tab[j] != p) continue;
                found = sec_drop_locked(j);
                break;
            }
        }
    } else {
        for (usize i = 0; i < sec_cap; i++) {
            void *p = sec_tab[i];
            if (!p || p == SEC_GONE) continue;
            uintptr_t addr = (uintptr_t)p;
            if (addr >= lo && addr - lo < len) found = sec_drop_locked(i);
        }
    }
    if (found) {
        sec_reset_if_empty_locked();
        sec_publish_live(sec_live);
    }
    SEC_UNLOCK();
    return found;
}

usize fc_secret_live(void) {
    SEC_LOCK();
    usize n = sec_live;
    SEC_UNLOCK();
    return n;
}

static void *secret_resize(FcAlloc a, void *old, usize old_size, usize new_size, bool zero_tail) {
    unsigned char *p = a.fn(a.ctx, NULL, 0, new_size);
    if (!p) fc_panic(FC_LOC, "out of memory resizing %zu -> %zu bytes", old_size, new_size);
    usize keep = old_size < new_size ? old_size : new_size;
    if (keep) memcpy(p, old, keep);
    if (zero_tail && new_size > old_size) memset(p + old_size, 0, new_size - old_size);
    fc_secret_track(p);
    sec_take(old);
    fc_wipe(old, old_size);
    a.fn(a.ctx, old, old_size, 0);
    return p;
}

void *fc_alloc(FcAlloc a, usize size) {
    if (size == 0) return NULL;
    void *p = a.fn(a.ctx, NULL, 0, size);
    if (!p) fc_panic(FC_LOC, "out of memory allocating %zu bytes", size);
    memset(p, 0, size);
    return p;
}

void *fc_realloc(FcAlloc a, void *old, usize old_size, usize new_size) {
    if (!old) old_size = 0;
    if (new_size == 0) {
        fc_free(a, old, old_size);
        return NULL;
    }
    if (old && fc_secret_any_live() && fc_secret_is_tracked(old))
        return secret_resize(a, old, old_size, new_size, true);
    unsigned char *p = a.fn(a.ctx, old, old_size, new_size);
    if (!p) fc_panic(FC_LOC, "out of memory resizing %zu -> %zu bytes", old_size, new_size);
    if (new_size > old_size) memset(p + old_size, 0, new_size - old_size);
    return p;
}

void *fc_grow(FcAlloc a, void *old, usize old_size, usize new_size) {
    if (!old) old_size = 0;
    if (new_size == 0) {
        fc_free(a, old, old_size);
        return NULL;
    }
    if (old && fc_secret_any_live() && fc_secret_is_tracked(old))
        return secret_resize(a, old, old_size, new_size, false);
    void *p = a.fn(a.ctx, old, old_size, new_size);
    if (!p) fc_panic(FC_LOC, "out of memory resizing %zu -> %zu bytes", old_size, new_size);
    return p;
}

void fc_free(FcAlloc a, void *ptr, usize size) {
    if (ptr) {
        if (fc_secret_any_live() && sec_take(ptr)) fc_wipe(ptr, size);
        a.fn(a.ctx, ptr, size, 0);
    }
}

/* ---------------------------------------------------------------- tracker
 *
 * Each block from the parent allocator:
 *
 *   | FcTrackNode (padded to HDR) | user bytes ... | canary (CANARY_LEN) |
 *
 * The node sits at a fixed offset before the user pointer, so a free finds
 * it in O(1). `magic` tells a live block from a freed or foreign pointer.
 */

#define CANARY_LEN  16
#define CANARY_BYTE 0xCD
#define LIVE_MAGIC  0x4C495645u /* "LIVE" */
#define DEAD_MAGIC  0x44454144u /* "DEAD" */

struct FcTrackNode {
    FcTrackNode *prev, *next;
    usize size; /* user-visible size */
    u64 id;
    unsigned magic;
};

#define HDR ((sizeof(FcTrackNode) + _Alignof(max_align_t) - 1) & ~(_Alignof(max_align_t) - 1))

static unsigned char *user_of(FcTrackNode *n) { return (unsigned char *)n + HDR; }
static FcTrackNode *node_of(void *user) { return (FcTrackNode *)((unsigned char *)user - HDR); }

static void check_canary(FcTrackNode *n) {
    unsigned char *tail = user_of(n) + n->size;
    for (usize i = 0; i < CANARY_LEN; i++)
        if (tail[i] != CANARY_BYTE)
            fc_panic(FC_LOC, "buffer overflow: block #%llu (%zu bytes) was written past its end",
                     (unsigned long long)n->id, n->size);
}

static void *track_new(FcTracker *t, usize size) {
    usize total;
    if (__builtin_add_overflow(HDR + CANARY_LEN, size, &total)) return NULL;
    FcTrackNode *n = t->parent.fn(t->parent.ctx, NULL, 0, total);
    if (!n) return NULL;
    *n = (FcTrackNode){ .next = t->head, .size = size, .id = ++t->next_id, .magic = LIVE_MAGIC };
    if (t->head) t->head->prev = n;
    t->head = n;
    memset(user_of(n) + size, CANARY_BYTE, CANARY_LEN);
    t->live_bytes += size;
    t->live_count++;
    t->total_allocs++;
    if (t->live_bytes > t->peak_bytes) t->peak_bytes = t->live_bytes;
    return user_of(n);
}

static void track_release(FcTracker *t, FcTrackNode *n) {
    check_canary(n);
    if (n->prev) n->prev->next = n->next;
    else t->head = n->next;
    if (n->next) n->next->prev = n->prev;
    t->live_bytes -= n->size;
    t->live_count--;
    n->magic = DEAD_MAGIC;
    t->parent.fn(t->parent.ctx, n, HDR + n->size + CANARY_LEN, 0);
}

static void *tracker_fn(void *ctx, void *old, usize old_size, usize new_size) {
    FcTracker *t = ctx;
    FcTrackNode *n = NULL;
    if (old) {
        n = node_of(old);
        if (n->magic != LIVE_MAGIC)
            fc_panic(FC_LOC, "free of %p, which is not a live allocation (double free or foreign pointer)", old);
        if (old_size != n->size)
            fc_panic(FC_LOC, "block #%llu is %zu bytes but was freed or resized as %zu bytes",
                     (unsigned long long)n->id, n->size, old_size);
    }
    if (new_size == 0) {
        if (n) track_release(t, n);
        return NULL;
    }
    void *p = track_new(t, new_size);
    if (p && n) {
        memcpy(p, old, n->size < new_size ? n->size : new_size);
        track_release(t, n);
    }
    return p;
}

FcAlloc fc_tracker_alloc(FcTracker *t) {
    return (FcAlloc){ tracker_fn, t };
}

bool fc_tracker_report(const FcTracker *t) {
    usize shown = 0;
    for (FcTrackNode *n = t->head; n; n = n->next) {
        check_canary(n);
        if (shown++ < 20)
            fprintf(stderr, "  leak: block #%llu, %zu bytes\n", (unsigned long long)n->id, n->size);
    }
    if (shown > 20) fprintf(stderr, "  ... and %zu more\n", shown - 20);
    fprintf(stderr, "tracker: %zu leaked block(s) / %zu bytes, %zu allocations, peak %zu bytes\n",
            t->live_count, t->live_bytes, t->total_allocs, t->peak_bytes);
    return t->live_count == 0;
}

/* ---------------------------------------------------------------- regions
 *
 * Chunks start at 4 KiB, header included, and double up to 1 MiB; a
 * request larger than a quarter of that is a block of its own. Chunks
 * and such blocks come from the root allocator (the heap, or the
 * tracker), never from an enclosing region, which may be left first.
 * Freeing a block of the region does nothing; everything goes when the
 * region is left. A block the region didn't allocate goes to the parent.
 * One first chunk is kept for the next region entered, so a region in a
 * loop allocates once.
 */

struct FcChunk {
    FcChunk *next;
    usize size, used; /* bytes after the header */
    max_align_t data[];
};

struct FcTaken {
    void *ptr; /* NULL: empty; GONE: removed */
    usize size;
};

#define CHUNK_FIRST ((usize)4096)
#define CHUNK_MAX ((usize)1 << 20)
#define GONE ((void *)1)

static FcChunk *spare;

static void spare_free(void) {
    if (spare) fc_heap.fn(fc_heap.ctx, spare, CHUNK_FIRST, 0);
    spare = NULL;
}

static usize slot_of(const FcRegion *r, const void *p) {
    return (usize)(((uintptr_t)p >> 4) * 0x9E3779B97F4A7C15ull) & (r->taken_cap - 1);
}

static FcTaken *taken_find(const FcRegion *r, const void *p) {
    if (!r->taken_cap) return NULL;
    for (usize i = slot_of(r, p);; i = (i + 1) & (r->taken_cap - 1)) {
        if (r->taken[i].ptr == p) return &r->taken[i];
        if (!r->taken[i].ptr) return NULL;
    }
}

static void taken_put(FcRegion *r, void *p, usize size) {
    if (r->taken_used >= r->taken_cap / 2) {
        FcTaken *old = r->taken;
        usize cap = r->taken_cap;
        usize next = cap ? fc_mul_size(cap, 2) : 64;
        r->taken = fc_alloc(r->root, fc_mul_size(next, sizeof(FcTaken)));
        r->taken_cap = next;
        r->taken_used = 0;
        for (usize i = 0; i < cap; i++)
            if (old[i].ptr && old[i].ptr != GONE) taken_put(r, old[i].ptr, old[i].size);
        if (old) r->root.fn(r->root.ctx, old, cap * sizeof(FcTaken), 0);
    }
    usize i = slot_of(r, p);
    while (r->taken[i].ptr && r->taken[i].ptr != GONE) i = (i + 1) & (r->taken_cap - 1);
    if (!r->taken[i].ptr) r->taken_used++;
    r->taken[i] = (FcTaken){ p, size };
}

/* The pointer can belong to a different allocation. Compare addresses
 * without ordering unrelated C pointers. Chunks have no per-block header,
 * so only alignment and the extent within the used prefix are known. */
static bool in_chunks(const FcRegion *r, const void *p, usize size) {
    uintptr_t addr = (uintptr_t)p;
    for (const FcChunk *c = r->chunks; c; c = c->next) {
        uintptr_t base = (uintptr_t)c->data;
        if (addr < base || addr - base >= c->size) continue;
        usize offset = addr - base;
        if (offset % ALIGN || offset >= c->used || size > c->used - offset)
            fc_panic(FC_LOC, "invalid region chunk range");
        return true;
    }
    return false;
}

static void *bump(FcRegion *r, usize size) {
    usize need = (size + ALIGN - 1) & ~(ALIGN - 1);
    FcChunk *c = r->chunks;
    if (!c || c->size - c->used < need) {
        usize total = r->next;
        while (total - sizeof(FcChunk) < need) total *= 2;
        if (total == CHUNK_FIRST && spare) {
            c = spare;
            spare = NULL;
        } else {
            c = r->root.fn(r->root.ctx, NULL, 0, total);
            if (!c) return NULL;
        }
        c->size = total - sizeof(FcChunk);
        c->used = 0;
        c->next = r->chunks;
        r->chunks = c;
        r->chunk_count++;
        if (r->next < CHUNK_MAX) r->next *= 2;
    }
    void *p = (unsigned char *)c->data + c->used;
    c->used += need;
    return p;
}

/* A block of its own from the root, replacing old (the region's) if any. */
static void *own_block(FcRegion *r, FcTaken *t, void *old, usize old_size, usize new_size) {
    void *p;
    if (t) {
        p = r->root.fn(r->root.ctx, old, t->size, new_size);
        if (p) t->ptr = GONE;
    } else {
        p = r->root.fn(r->root.ctx, NULL, 0, new_size);
        if (p && old) memcpy(p, old, old_size < new_size ? old_size : new_size);
    }
    if (p) taken_put(r, p, new_size);
    return p;
}

static void *region_fn(void *ctx, void *old, usize old_size, usize new_size) {
    FcRegion *r = ctx;
    FcTaken *taken = old ? taken_find(r, old) : NULL;
    if (taken && taken->size != old_size)
        fc_panic(FC_LOC, "region block is %zu bytes but was freed or resized as %zu bytes", taken->size, old_size);
    if (old && !taken && !in_chunks(r, old, old_size))
        return r->parent.fn(r->parent.ctx, old, old_size, new_size);
    if (new_size == 0) return NULL;
    if (r->each || taken || new_size > CHUNK_MAX / 4) return own_block(r, taken, old, old_size, new_size);
    if (old && new_size <= old_size) return old;
    FcChunk *c = r->chunks;
    usize old_need = (old_size + ALIGN - 1) & ~(ALIGN - 1);
    usize need = (new_size + ALIGN - 1) & ~(ALIGN - 1);
    if (old && (unsigned char *)old + old_need == (unsigned char *)c->data + c->used &&
        c->size - c->used >= need - old_need) {
        c->used += need - old_need;
        return old;
    }
    void *p = bump(r, new_size);
    if (p && old) memcpy(p, old, old_size);
    return p;
}

FcAlloc fc_region_alloc(FcRegion *r, FcAlloc parent) {
    bool nested = parent.fn == region_fn;
    const FcRegion *outer = parent.ctx;
    FcAlloc root = nested ? outer->root : parent;
    *r = (FcRegion){ .parent = parent, .root = root, .next = CHUNK_FIRST,
                     .each = nested ? outer->each : root.fn == tracker_fn };
    return (FcAlloc){ region_fn, r };
}

void fc_region_free(FcRegion *r) {
    bool check_secret = fc_secret_any_live();
    for (usize i = 0; i < r->taken_cap; i++) {
        if (r->taken[i].ptr && r->taken[i].ptr != GONE) {
            if (check_secret && sec_take(r->taken[i].ptr))
                fc_wipe(r->taken[i].ptr, r->taken[i].size);
            r->root.fn(r->root.ctx, r->taken[i].ptr, r->taken[i].size, 0);
        }
    }
    if (r->taken) r->root.fn(r->root.ctx, r->taken, r->taken_cap * sizeof(FcTaken), 0);
    static bool registered;
    for (FcChunk *c = r->chunks, *next; c; c = next) {
        next = c->next;
        if (check_secret && sec_untrack_range(c->data, c->used))
            fc_wipe(c->data, c->used);
        usize total = c->size + sizeof(FcChunk);
        if (total == CHUNK_FIRST && !spare && r->root.fn == fc_heap.fn) {
            if (!registered && atexit(spare_free) != 0) abort();
            registered = true;
            spare = c;
        } else {
            r->root.fn(r->root.ctx, c, total, 0);
        }
    }
    *r = (FcRegion){ 0 };
}

/* ---------------------------------------------------------------- sanitizer defaults */

#if defined(__SANITIZE_ADDRESS__) && defined(__aarch64__) && defined(__GNUC__) && !defined(__clang__)
/* A debug build by GCC for AArch64 starts with ASan's fake stack off,
 * so use after return isn't detected there. With GCC 13 on AArch64,
 * sampled with gdb, nearly all of a debug program's time was in the
 * fake stack's allocator scanning for a free frame: a loop calling one
 * helper ran 1400 times slower (38.7 s against 0.027 s), decoded_arrays.fc
 * 260 times (175 s against 0.67 s). Clang's builds, and GCC's on other
 * Linux targets, keep it. ASAN_OPTIONS, read after these defaults, can
 * turn it back on. ASan calls this before it is set up: nothing in it
 * may be instrumented. */
__attribute__((used, visibility("default"), no_sanitize("address", "undefined")))
const char *__asan_default_options(void);
__attribute__((used, visibility("default"), no_sanitize("address", "undefined")))
const char *__asan_default_options(void) {
    return "detect_stack_use_after_return=0";
}
#endif
