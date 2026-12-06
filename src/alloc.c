#include "fastc/alloc.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---------------------------------------------------------------- heap */

static void *heap_fn(void *ctx, void *old, usize old_size, usize new_size, usize align) {
    (void)ctx;
    if (new_size == 0) {
        free(old);
        return NULL;
    }
    if (align <= _Alignof(max_align_t)) return realloc(old, new_size);

    /* Over-aligned: aligned_alloc wants a size that is a multiple of align. */
    usize rounded = (new_size + align - 1) & ~(align - 1);
    if (rounded < new_size) return NULL;
    void *p = aligned_alloc(align, rounded);
    if (p && old) {
        memcpy(p, old, old_size < new_size ? old_size : new_size);
        free(old);
    }
    return p;
}

const Allocator heap = { heap_fn, NULL };

/* ---------------------------------------------------------------- wrappers */

static void check_align(usize align) {
    if (align == 0 || (align & (align - 1)) != 0) panic("alignment %zu is not a power of two", align);
}

void *mem_alloc(Allocator a, usize size, usize align) {
    if (size == 0) return NULL;
    ensure(a.fn != NULL, "allocator is uninitialized");
    check_align(align);
    void *p = a.fn(a.ctx, NULL, 0, size, align);
    if (!p) panic("out of memory allocating %zu bytes", size);
    memset(p, 0, size);
    return p;
}

void *mem_realloc(Allocator a, void *old, usize old_size, usize new_size, usize align) {
    if (!old) old_size = 0;
    if (new_size == 0) {
        mem_free(a, old, old_size);
        return NULL;
    }
    ensure(a.fn != NULL, "allocator is uninitialized");
    check_align(align);
    unsigned char *p = a.fn(a.ctx, old, old_size, new_size, align);
    if (!p) panic("out of memory resizing %zu -> %zu bytes", old_size, new_size);
    if (new_size > old_size) memset(p + old_size, 0, new_size - old_size);
    return p;
}

void mem_free(Allocator a, void *ptr, usize size) {
    if (!ptr) return;
    ensure(a.fn != NULL, "allocator is uninitialized");
    a.fn(a.ctx, ptr, size, 0, 1);
}

/* ---------------------------------------------------------------- tracker
 *
 * Block layout from the parent allocator:
 *
 *   base                        user                     user+size
 *   | padding | TrackNode       | user bytes ...         | canary (16 bytes) |
 */

#define CANARY_LEN  16
#define CANARY_BYTE 0xCD

struct TrackNode {
    TrackNode *prev, *next;
    void *base;
    usize size;    /* user-visible size */
    usize total;   /* size requested from parent */
    usize align;
    u64 id;
};

static unsigned char *node_user(TrackNode *n) { return (unsigned char *)(n + 1); }

Tracker tracker_new(Allocator parent) {
    return (Tracker){ .parent = parent };
}

static void check_canary(TrackNode *n) {
    unsigned char *tail = node_user(n) + n->size;
    for (usize i = 0; i < CANARY_LEN; i++) {
        if (tail[i] != CANARY_BYTE)
            panic("buffer overflow: block #%llu (%zu bytes) was written past its end",
                  (unsigned long long)n->id, n->size);
    }
}

static void *track_new(Tracker *t, usize size, usize align) {
    if (align < _Alignof(TrackNode)) align = _Alignof(TrackNode);
    usize header = (sizeof(TrackNode) + align - 1) & ~(align - 1);
    usize total;
    if (__builtin_add_overflow(header, size, &total) ||
        __builtin_add_overflow(total, (usize)CANARY_LEN, &total))
        return NULL;

    unsigned char *base = t->parent.fn(t->parent.ctx, NULL, 0, total, align);
    if (!base) return NULL;

    unsigned char *user = base + header;
    TrackNode *n = (TrackNode *)(user - sizeof(TrackNode));
    *n = (TrackNode){ .next = t->head, .base = base, .size = size, .total = total,
                      .align = align, .id = ++t->next_id };
    if (t->head) t->head->prev = n;
    t->head = n;
    memset(user + size, CANARY_BYTE, CANARY_LEN);

    t->live_bytes += size;
    t->live_count++;
    t->total_allocs++;
    if (t->live_bytes > t->peak_bytes) t->peak_bytes = t->live_bytes;
    return user;
}

static void track_release(Tracker *t, TrackNode *n) {
    check_canary(n);
    if (n->prev) n->prev->next = n->next;
    else t->head = n->next;
    if (n->next) n->next->prev = n->prev;
    t->live_bytes -= n->size;
    t->live_count--;
    t->parent.fn(t->parent.ctx, n->base, n->total, 0, n->align);
}

static void *tracker_fn(void *ctx, void *old, usize old_size, usize new_size, usize align) {
    Tracker *t = ctx;
    TrackNode *n = NULL;
    if (old) {
        /* Walk the live list rather than trusting the header: a stale or
         * foreign pointer is reported instead of being dereferenced. */
        for (n = t->head; n && node_user(n) != old; n = n->next) {}
        if (!n) panic("free of %p, which is not a live allocation (double free or foreign pointer)", old);
        if (old_size != n->size)
            panic("block #%llu is %zu bytes but was freed/resized as %zu bytes",
                  (unsigned long long)n->id, n->size, old_size);
    }
    if (new_size == 0) {
        if (n) track_release(t, n);
        return NULL;
    }
    void *p = track_new(t, new_size, align);
    if (p && n) {
        memcpy(p, old, n->size < new_size ? n->size : new_size);
        track_release(t, n);
    }
    return p;
}

Allocator tracker_allocator(Tracker *t) {
    return (Allocator){ tracker_fn, t };
}

bool tracker_report(const Tracker *t) {
    usize shown = 0;
    for (TrackNode *n = t->head; n; n = n->next) {
        check_canary(n);
        if (shown++ < 20)
            fprintf(stderr, "  leak: block #%llu, %zu bytes\n", (unsigned long long)n->id, n->size);
    }
    if (shown > 20) fprintf(stderr, "  ... and %zu more\n", shown - 20);
    fprintf(stderr, "tracker: %zu leaked block(s) / %zu bytes, %zu allocations, peak %zu bytes\n",
            t->live_count, t->live_bytes, t->total_allocs, t->peak_bytes);
    return t->live_count == 0;
}
