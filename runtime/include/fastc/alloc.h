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

/* Checks every live block for overruns and prints leaks and totals to stderr.
 * Returns true when nothing leaked. */
bool fc_tracker_report(const FcTracker *t);

#endif
