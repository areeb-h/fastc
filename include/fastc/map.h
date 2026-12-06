/*
 * fastc/map.h — hash map from Str keys to typed values.
 *
 *   typedef Map(int) Ages;
 *
 *   owned(map) Ages ages = map_new(heap);
 *   map_put(&ages, S("ada"), 36);
 *   int *age = map_get(&ages, S("ada"));     // NULL if missing
 *   (*map_entry(&ages, S("bob")))++;         // insert zero if missing, then ++
 *   for_map(i, ages) printf(STR_FMT " = %d\n", STR_ARG(ages.keys[i]), ages.vals[i]);
 *
 * The map copies its keys, so you can pass temporary Strs. Value pointers
 * from map_get/map_entry are invalidated by the next insert.
 */
#ifndef FASTC_MAP_H
#define FASTC_MAP_H

#include "str.h"

#define Map(V) struct { u64 *hashes; Str *keys; V *vals; usize len, cap, tombs, vsize; Allocator al; }

typedef struct {
    u64 *hashes;   /* 0 = empty, 1 = deleted, otherwise the key's hash */
    Str *keys;
    void *vals;
    usize len, cap, tombs, vsize;
    Allocator al;
} FcMapRaw;

#define map_new(alloc) { .al = (alloc) }

isize fc_map_find(const FcMapRaw *m, Str key);
usize fc_map_slot(FcMapRaw *m, Str key, usize vsize, usize valign);
bool  fc_map_remove(FcMapRaw *m, Str key);
void  fc_map_drop(FcMapRaw *m);
void  fc_drop_map(void *map);

#define fc__mraw(m) ({ _Static_assert(sizeof *(m) == sizeof(FcMapRaw), "expected a pointer to a Map(V)"); (FcMapRaw *)(m); })

/* Insert or overwrite. */
#define map_put(m, key, ...) do {                                             \
    __typeof__(m) fc__m = (m);                                                \
    __typeof__(*fc__m->vals) fc__val = (__VA_ARGS__);                         \
    usize fc__i = fc_map_slot(fc__mraw(fc__m), (key), sizeof fc__val, _Alignof(__typeof__(fc__val))); \
    fc__m->vals[fc__i] = fc__val;                                             \
} while (0)

/* Pointer to the value for key, or NULL. */
#define map_get(m, key) ({                                                    \
    __typeof__(m) fc__m = (m);                                                \
    isize fc__i = fc_map_find(fc__mraw(fc__m), (key));                        \
    fc__i < 0 ? NULL : &fc__m->vals[fc__i];                                   \
})

/* Pointer to the value for key, inserting a zeroed value if missing. */
#define map_entry(m, key) ({                                                  \
    __typeof__(m) fc__m = (m);                                                \
    usize fc__i = fc_map_slot(fc__mraw(fc__m), (key), sizeof *fc__m->vals,    \
                              _Alignof(__typeof__(*fc__m->vals)));            \
    &fc__m->vals[fc__i];                                                      \
})

#define map_has(m, key)    (fc_map_find(fc__mraw(m), (key)) >= 0)
#define map_remove(m, key) fc_map_remove(fc__mraw(m), (key))
#define map_drop(m)        fc_map_drop(fc__mraw(m))

/* for_map(i, m) { use m.keys[i], m.vals[i] }  — iterates in table order. */
#define for_map(i, m) \
    for (usize i = 0; i < (m).cap; i++) if ((m).hashes[i] >= 2)

#endif
