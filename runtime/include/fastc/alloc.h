/*
 * fastc/alloc.h — where runtime memory comes from.
 *
 * Release builds use fc_heap: malloc, and on Linux huge pages for large
 * blocks. Debug builds wrap it in a tracker that catches leaks, double frees,
 * wrong-size frees and writes past the end of a block. Every check is O(1)
 * per call.
 *
 * Allocation failure panics, so results are never NULL (except for size 0).
 * New memory from fc_alloc and fc_realloc is zeroed. fc_grow leaves it as
 * it is, for buffers whose length says which bytes are written: zeroing a
 * large block touches every page once more for nothing.
 */
#ifndef FASTC_ALLOC_H
#define FASTC_ALLOC_H

#include "core.h"

/* One function does everything:
 *   old == NULL    -> allocate new_size bytes
 *   new_size == 0  -> free old (old_size bytes)
 *   otherwise      -> resize old from old_size to new_size
 * Returns NULL only when out of memory. Results are max_align_t aligned. */
typedef void *(*FcAllocFn)(void *ctx, void *old, usize old_size, usize new_size);

typedef struct {
    FcAllocFn fn;
    void *ctx;
} FcAlloc;

extern const FcAlloc fc_heap;

/* FC_RESOURCE_METRICS (ADR 0059's RI0): what fc_heap was asked to do, for
 * bench/resources.py. Single-threaded; counts saturate rather than wrap.
 * Sizes are as requested, before malloc's own overhead. */
#ifdef FC_RESOURCE_METRICS
typedef struct {
    u64 allocations, resizes, frees, bytes_allocated, live_bytes, peak_live_bytes;
} FcAllocMetrics;
extern FcAllocMetrics fc_alloc_metrics;
#endif

void *fc_alloc(FcAlloc a, usize size);
void *fc_realloc(FcAlloc a, void *old, usize old_size, usize new_size);
void  fc_free(FcAlloc a, void *ptr, usize size);
/* fc_realloc without zeroing; old may be NULL. */
void *fc_grow(FcAlloc a, void *old, usize old_size, usize new_size);

typedef struct FcTrackNode FcTrackNode;

typedef struct {
    FcAlloc parent;
    FcTrackNode *head; /* live blocks, newest first */
    usize live_count, live_bytes, peak_bytes, total_allocs;
    u64 next_id;
} FcTracker;

/* t must not move while the allocator is in use. */
FcAlloc fc_tracker_alloc(FcTracker *t);

/* A region (ADR 0067 O5): what is allocated while it is installed comes
 * from its chunks and is freed together when it is left. A block it
 * didn't allocate goes back to the parent. Under the leak tracker, each
 * block is the parent's own instead, freed when the region is left, so
 * AddressSanitizer reports any later access. On free or resize the region
 * checks the exact size of separate blocks. For chunk allocations it can
 * only check alignment and containment in the used part of the chunk. */
typedef struct FcChunk FcChunk;
typedef struct FcTaken FcTaken;

typedef struct {
    FcAlloc parent;   /* gets the blocks the region didn't allocate */
    FcAlloc root;     /* the heap or the tracker, under any nesting */
    FcChunk *chunks;  /* newest first */
    usize chunk_count;
    usize next;       /* the size of the next chunk */
    FcTaken *taken;   /* blocks of their own from the root: large ones, or
                       * every one under the tracker; open addressing */
    usize taken_cap, taken_used;
    bool each;
} FcRegion;

FcAlloc fc_region_alloc(FcRegion *r, FcAlloc parent);
void fc_region_free(FcRegion *r);

/* Checks every live block for overruns and prints leaks and totals to stderr.
 * Returns true when nothing leaked. */
bool fc_tracker_report(const FcTracker *t);

/* Erase n bytes at p in a way the C compiler may not eliminate as a dead store. */
void fc_wipe(void *p, usize n);

/* Secret heap tracking: when no Secret[T] is live, fc_secret_any_live() is a
 * single predicted-not-taken branch with zero locking or table lookups. */
extern usize fc_secret_live_hint;

static inline bool fc_secret_any_live(void) {
#ifdef FC_PAR
    return __builtin_expect(__atomic_load_n(&fc_secret_live_hint, __ATOMIC_ACQUIRE) != 0, 0);
#else
    return __builtin_expect(fc_secret_live_hint != 0, 0);
#endif
}

void  fc_secret_track(void *ptr);
bool  fc_secret_is_tracked(const void *ptr);
usize fc_secret_live(void);

/* A record, sum, optional or tuple handed over (ADR 0067, O7): its bytes,
 * and zeros in its place, which its release accepts. */
#define FC_VALUE_MOVED(p) ({ __typeof__(*(p)) fc_moved_v = *(p); memset((p), 0, sizeof *(p)); fc_moved_v; })

#endif
