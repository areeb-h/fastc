#include "fastc/map.h"

#include <string.h>

/* Open addressing with linear probing. Capacity is a power of two and the
 * table is kept at most 3/4 full (live entries + tombstones). */

enum { EMPTY = 0, TOMB = 1 };

static u64 key_hash(Str key) {
    u64 h = str_hash(key);
    return h < 2 ? h + 2 : h; /* 0 and 1 are reserved markers */
}

static unsigned char *val_at(const FcMapRaw *m, usize i) {
    return (unsigned char *)m->vals + i * m->vsize;
}

isize fc_map_find(const FcMapRaw *m, Str key) {
    if (m->cap == 0) return -1;
    u64 h = key_hash(key);
    usize mask = m->cap - 1;
    for (usize i = h & mask, probes = 0; probes < m->cap; i = (i + 1) & mask, probes++) {
        u64 slot = m->hashes[i];
        if (slot == EMPTY) return -1;
        if (slot == h && str_eq(m->keys[i], key)) return (isize)i;
    }
    return -1;
}

static void free_tables(Allocator al, u64 *hashes, Str *keys, void *vals, usize cap, usize vsize) {
    free_many(al, hashes, cap);
    free_many(al, keys, cap);
    mem_free(al, vals, cap * vsize);
}

static void resize(FcMapRaw *m, usize new_cap, usize vsize, usize valign) {
    FcMapRaw old = *m;
    m->hashes = alloc_many(m->al, u64, new_cap);
    m->keys = alloc_many(m->al, Str, new_cap);
    m->vals = mem_alloc(m->al, fc_mul_size(new_cap, vsize), valign);
    m->cap = new_cap;
    m->tombs = 0;
    m->vsize = vsize;

    usize mask = new_cap - 1;
    for (usize j = 0; j < old.cap; j++) {
        if (old.hashes[j] < 2) continue;
        usize i = old.hashes[j] & mask;
        while (m->hashes[i] != EMPTY) i = (i + 1) & mask;
        m->hashes[i] = old.hashes[j];
        m->keys[i] = old.keys[j];
        if (vsize) memcpy(val_at(m, i), (unsigned char *)old.vals + j * vsize, vsize);
    }
    if (old.cap) free_tables(old.al, old.hashes, old.keys, old.vals, old.cap, vsize);
}

usize fc_map_slot(FcMapRaw *m, Str key, usize vsize, usize valign) {
    isize found = fc_map_find(m, key);
    if (found >= 0) return (usize)found;

    ensure(m->al.fn != NULL, "Map has no allocator; initialize it with map_new(alloc)");
    if ((m->len + m->tombs + 1) * 4 > m->cap * 3) {
        usize cap = m->cap ? m->cap : 8;
        if ((m->len + 1) * 2 > cap) cap = fc_mul_size(cap, 2); /* else: same size, drops tombstones */
        resize(m, cap, vsize, valign);
    }

    u64 h = key_hash(key);
    usize mask = m->cap - 1;
    usize i = h & mask;
    while (m->hashes[i] >= 2) i = (i + 1) & mask; /* key is absent: first free slot is fine */
    if (m->hashes[i] == TOMB) m->tombs--;

    m->hashes[i] = h;
    m->keys[i] = str_clone(m->al, key);
    if (vsize) memset(val_at(m, i), 0, vsize);
    m->len++;
    return i;
}

bool fc_map_remove(FcMapRaw *m, Str key) {
    isize found = fc_map_find(m, key);
    if (found < 0) return false;
    usize i = (usize)found;
    str_free(m->al, m->keys[i]);
    m->keys[i] = (Str){ 0 };
    if (m->vsize) memset(val_at(m, i), 0, m->vsize);
    m->hashes[i] = TOMB;
    m->len--;
    m->tombs++;
    return true;
}

void fc_map_drop(FcMapRaw *m) {
    if (m->cap) {
        for (usize i = 0; i < m->cap; i++)
            if (m->hashes[i] >= 2) str_free(m->al, m->keys[i]);
        free_tables(m->al, m->hashes, m->keys, m->vals, m->cap, m->vsize);
    }
    *m = (FcMapRaw){ .al = m->al };
}

void fc_drop_map(void *map) {
    fc_map_drop(map);
}
