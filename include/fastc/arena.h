/*
 * fastc/arena.h — region allocation.
 *
 * Allocate many objects, free them all in one call. No per-object free, so
 * no use-after-free between objects of the same lifetime and no leaks.
 *
 *   owned(arena) Arena a = arena_new(heap);
 *   Node *n = new(&a, Node);              // zeroed
 *   int *xs = new_array(&a, int, 100);
 *
 *   ArenaMark m = arena_mark(&a);         // temporary scratch space
 *   ... allocate freely ...
 *   arena_rewind(&a, m);                  // give it all back
 */
#ifndef FASTC_ARENA_H
#define FASTC_ARENA_H

#include "alloc.h"

typedef struct ArenaChunk ArenaChunk;

typedef struct {
    Allocator backing;
    ArenaChunk *head;     /* newest chunk */
    usize chunk_size;     /* default size of new chunks; change freely */
} Arena;

typedef struct {
    ArenaChunk *chunk;
    usize used;
} ArenaMark;

Arena arena_new(Allocator backing);
void *arena_alloc(Arena *a, usize size, usize align);   /* zeroed */

#define new(arena, T)          ((T *)arena_alloc((arena), sizeof(T), _Alignof(T)))
#define new_array(arena, T, n) ((T *)arena_alloc((arena), fc_mul_size(sizeof(T), (n)), _Alignof(T)))

ArenaMark arena_mark(const Arena *a);
void      arena_rewind(Arena *a, ArenaMark mark);  /* frees everything after mark */
void      arena_reset(Arena *a);                   /* frees everything, keeps newest chunk */
void      arena_drop(Arena *a);                    /* frees everything */
usize     arena_used(const Arena *a);              /* bytes handed out (incl. padding) */

/* Use an arena as an Allocator for containers. Frees are no-ops except for
 * the most recent allocation; growing the most recent allocation is in place.
 * The Arena must not move while the Allocator is in use. */
Allocator arena_allocator(Arena *a);

void fc_drop_arena(void *arena);

#endif
