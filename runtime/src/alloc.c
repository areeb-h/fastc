#include "fastc/alloc.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------------------------------------------------------------- heap */

static void *heap_fn(void *ctx, void *old, usize old_size, usize new_size) {
    (void)ctx, (void)old_size;
    if (new_size == 0) {
        free(old);
        return NULL;
    }
    return realloc(old, new_size);
}

const FcAlloc fc_heap = { heap_fn, NULL };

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
