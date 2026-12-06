#include "fastc/arena.h"

#include <string.h>

#define DEFAULT_CHUNK_SIZE (64 * 1024)

struct ArenaChunk {
    ArenaChunk *prev;
    usize cap;
    usize used;
    unsigned char data[];
};

Arena arena_new(Allocator backing) {
    return (Arena){ .backing = backing, .chunk_size = DEFAULT_CHUNK_SIZE };
}

static void free_chunk(Arena *a, ArenaChunk *c) {
    mem_free(a->backing, c, sizeof(ArenaChunk) + c->cap);
}

/* Try to carve size bytes from the current chunk; NULL if it doesn't fit. */
static void *bump(ArenaChunk *c, usize size, usize align) {
    if (!c) return NULL;
    uintptr_t base = (uintptr_t)c->data;
    uintptr_t p = (base + c->used + align - 1) & ~(uintptr_t)(align - 1);
    usize offset = (usize)(p - base);
    if (offset > c->cap || size > c->cap - offset) return NULL;
    c->used = offset + size;
    return (void *)p;
}

void *arena_alloc(Arena *a, usize size, usize align) {
    if (size == 0) return NULL;
    ensure(align != 0 && (align & (align - 1)) == 0, "alignment %zu is not a power of two", align);

    void *p = bump(a->head, size, align);
    if (!p) {
        usize want;
        if (__builtin_add_overflow(size, align, &want)) panic("arena allocation of %zu bytes is too large", size);
        usize cap = a->chunk_size ? a->chunk_size : DEFAULT_CHUNK_SIZE;
        if (cap < want) cap = want;
        ArenaChunk *c = mem_alloc(a->backing, sizeof(ArenaChunk) + cap, _Alignof(max_align_t));
        c->cap = cap;
        c->prev = a->head;
        a->head = c;
        p = bump(c, size, align);
    }
    memset(p, 0, size); /* rewound memory may be dirty */
    return p;
}

ArenaMark arena_mark(const Arena *a) {
    return (ArenaMark){ a->head, a->head ? a->head->used : 0 };
}

void arena_rewind(Arena *a, ArenaMark mark) {
    while (a->head && a->head != mark.chunk) {
        ArenaChunk *prev = a->head->prev;
        free_chunk(a, a->head);
        a->head = prev;
    }
    ensure(a->head == mark.chunk, "mark does not belong to this arena (or was invalidated by a reset)");
    if (a->head) a->head->used = mark.used;
}

void arena_reset(Arena *a) {
    if (!a->head) return;
    ArenaChunk *c = a->head->prev;
    while (c) {
        ArenaChunk *prev = c->prev;
        free_chunk(a, c);
        c = prev;
    }
    a->head->prev = NULL;
    a->head->used = 0;
}

void arena_drop(Arena *a) {
    arena_rewind(a, (ArenaMark){ 0 });
}

usize arena_used(const Arena *a) {
    usize total = 0;
    for (ArenaChunk *c = a->head; c; c = c->prev) total += c->used;
    return total;
}

static void *arena_fn(void *ctx, void *old, usize old_size, usize new_size, usize align) {
    Arena *a = ctx;
    ArenaChunk *c = a->head;
    bool is_last = old && c && (unsigned char *)old + old_size == c->data + c->used;

    if (new_size == 0) {
        if (is_last) c->used -= old_size;
        return NULL;
    }
    if (!old) return arena_alloc(a, new_size, align);
    if (is_last) {
        usize offset = (usize)((unsigned char *)old - c->data);
        if (new_size <= c->cap - offset) {
            c->used = offset + new_size;
            return old;
        }
    }
    if (new_size <= old_size) return old;
    void *p = arena_alloc(a, new_size, align);
    memcpy(p, old, old_size);
    return p;
}

Allocator arena_allocator(Arena *a) {
    return (Allocator){ arena_fn, a };
}

void fc_drop_arena(void *arena) {
    arena_drop(arena);
}
