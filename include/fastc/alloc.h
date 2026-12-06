/*
 * fastc/alloc.h — explicit allocators.
 *
 * Every container takes an Allocator, so you choose where memory comes from:
 *   heap                       malloc/free
 *   arena_allocator(&arena)    bump allocation, freed all at once
 *   tracker_allocator(&t)      wraps another allocator and catches leaks,
 *                              double frees, wrong-size frees and buffer
 *                              overflows (canary bytes after every block)
 *
 * Allocation failure panics, so returned pointers are never NULL
 * (except for zero-sized requests). New memory is always zeroed.
 */
#ifndef FASTC_ALLOC_H
#define FASTC_ALLOC_H

#include "core.h"

/* One function does everything:
 *   old == NULL           -> allocate new_size bytes
 *   new_size == 0         -> free old (old_size bytes)
 *   otherwise             -> resize old from old_size to new_size
 * Return NULL only on out-of-memory. */
typedef void *(*AllocFn)(void *ctx, void *old, usize old_size, usize new_size, usize align);

typedef struct {
    AllocFn fn;
    void *ctx;
} Allocator;

extern const Allocator heap;

void *mem_alloc(Allocator a, usize size, usize align);
void *mem_realloc(Allocator a, void *old, usize old_size, usize new_size, usize align);
void  mem_free(Allocator a, void *ptr, usize size);

#define alloc_one(a, T)      ((T *)mem_alloc((a), sizeof(T), _Alignof(T)))
#define alloc_many(a, T, n)  ((T *)mem_alloc((a), fc_mul_size(sizeof(T), (n)), _Alignof(T)))
#define free_one(a, p)       mem_free((a), (p), sizeof *(p))
#define free_many(a, p, n)   mem_free((a), (p), fc_mul_size(sizeof *(p), (n)))

/* ---------------------------------------------------------------- tracker */

typedef struct TrackNode TrackNode;

typedef struct {
    Allocator parent;
    TrackNode *head;      /* live blocks */
    usize live_bytes;
    usize live_count;
    usize peak_bytes;
    usize total_allocs;
    u64 next_id;
} Tracker;

Tracker   tracker_new(Allocator parent);
Allocator tracker_allocator(Tracker *t);   /* t must not move while in use */

/* Check every live block for overflow, print leaks and stats to stderr.
 * Returns true when nothing leaked. */
bool tracker_report(const Tracker *t);

#endif
