#define _GNU_SOURCE /* mremap */
#include "fastc/alloc.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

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
    void *p = a.fn(a.ctx, old, old_size, new_size);
    if (!p) fc_panic(FC_LOC, "out of memory resizing %zu -> %zu bytes", old_size, new_size);
    return p;
}

void fc_free(FcAlloc a, void *ptr, usize size) {
    if (ptr) a.fn(a.ctx, ptr, size, 0);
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
