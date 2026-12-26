/* Maps (ADRs 0003 and 0013): entries in insertion order, in one dense
 * array, plus an open-addressing index into it. Iteration walks the
 * entries, so order never depends on hashes. Removing an entry leaves a
 * dead one; the table compacts once half its entries are dead.
 *
 * An entry is [hash | key | value], each part 8-byte aligned. A dead
 * entry's hash is DEAD; a live hash never has its top bit set. The index
 * holds entry position + 1, or 0 for an empty slot, and has at least
 * twice as many slots as there are entries (live or dead). */
#include "fastc/rt.h"

#include <unistd.h>

#define DEAD UINT64_MAX
#define TINY_LIMIT 8u
#define MAP_MAX (UINT32_MAX - 1u)
/* Room in a map's first entry block; it doubles from there (ADR 0098). */
#define FIRST_CAP 2u

/* ---------------------------------------------------------------- hashing */

/* SipHash-1-3, keyed with 16 random bytes read when the first map is made. */
static u64 seed0, seed1;
static bool seeded;

static void seed(void) {
    u64 k[2];
    if (getentropy(k, sizeof k) != 0) fc_panic(FC_LOC, "can't get random bytes to seed map hashing");
    seed0 = k[0];
    seed1 = k[1];
    seeded = true;
}

typedef struct {
    u64 v0, v1, v2, v3, tail;
    usize ntail, total;
} Sip;

#define ROTL(x, b) (u64)(((x) << (b)) | ((x) >> (64 - (b))))

static inline void sip_round(Sip *s) {
    s->v0 += s->v1, s->v1 = ROTL(s->v1, 13), s->v1 ^= s->v0, s->v0 = ROTL(s->v0, 32);
    s->v2 += s->v3, s->v3 = ROTL(s->v3, 16), s->v3 ^= s->v2;
    s->v0 += s->v3, s->v3 = ROTL(s->v3, 21), s->v3 ^= s->v0;
    s->v2 += s->v1, s->v1 = ROTL(s->v1, 17), s->v1 ^= s->v2, s->v2 = ROTL(s->v2, 32);
}

static inline void sip_block(Sip *s, u64 m) {
    s->v3 ^= m;
    sip_round(s);
    s->v0 ^= m;
}

static inline void sip_init(Sip *s) {
    *s = (Sip){ seed0 ^ 0x736f6d6570736575u, seed1 ^ 0x646f72616e646f6du, seed0 ^ 0x6c7967656e657261u,
                seed1 ^ 0x7465646279746573u, 0, 0, 0 };
}

static void sip_write(Sip *s, const void *data, usize n) {
    const unsigned char *p = data;
    s->total += n;
    while (n && s->ntail) { /* finish a partial block */
        s->tail |= (u64)*p++ << (8 * s->ntail);
        n--;
        if (++s->ntail == 8) sip_block(s, s->tail), s->tail = 0, s->ntail = 0;
    }
    for (; n >= 8; p += 8, n -= 8) {
        u64 m;
        memcpy(&m, p, 8); /* little-endian hosts; the hash only has to be consistent */
        sip_block(s, m);
    }
    for (; n; n--) s->tail |= (u64)*p++ << (8 * s->ntail++);
}

static u64 sip_finish(Sip *s) {
    sip_block(s, s->tail | (u64)s->total << 56);
    s->v2 ^= 0xff;
    sip_round(s), sip_round(s), sip_round(s);
    return s->v0 ^ s->v1 ^ s->v2 ^ s->v3;
}

/* Feeds a key through its descriptor. A string inside a tuple or record
 * is preceded by its length, so ("ab", "c") and ("a", "bc") differ. */
static void feed(Sip *s, const FcType *t, const void *v, bool whole) {
    switch (t->kind) {
    case FC_T_INT:   sip_write(s, v, 8); break;
    case FC_T_DEC: /* one type's equal values have equal units */
    case FC_T_FIXED: sip_write(s, v, t->size); break;
    case FC_T_BOOL:  sip_write(s, v, 1); break;
    case FC_T_STR: {
        const FcStr *str = *(FcStr *const *)v;
        if (!whole) sip_write(s, &str->len, sizeof str->len);
        sip_write(s, str->ptr, str->len);
        break;
    }
    case FC_T_REC: {
        for (usize i = 0; i < t->nfields; i++) feed(s, t->fields[i].type, (const char *)v + t->fields[i].offset, false);
        break;
    }
    default: break; /* the checker allows no other key types */
    }
}

static u64 hash_key(const FcType *kt, const void *key) {
    Sip s;
    sip_init(&s);
    feed(&s, kt, key, true);
    return sip_finish(&s) >> 1; /* never DEAD */
}

static bool key_eq(const FcType *kt, const void *a, const void *b) {
    if (kt->kind == FC_T_STR) return fc_str_eq(*(FcStr *const *)a, *(FcStr *const *)b);
    if (kt->kind == FC_T_INT) return *(const i64 *)a == *(const i64 *)b;
    return fc_val_eq(kt, a, b);
}

/* ---------------------------------------------------------------- layout */

static usize round8(usize n) {
    return (n + 7) & ~(usize)7;
}

static char *entry(const FcMap *m, usize i) {
    return m->entries + i * m->esize;
}

static u64 entry_hash(const char *e) {
    return *(const u64 *)e;
}

/* The index's slots: a power of two, or 0 for a map small enough to be
 * scanned (at most TINY_LIMIT live entries). */
static usize nidx(const FcMap *m) {
    return m->ibits ? (usize)1 << m->ibits : 0;
}

/* A key's and a value's own sizes: their parts of an entry less padding. */
static usize ksize(const FcMap *m) {
    return m->voff - 8u - (m->pads & 15u);
}

static usize vsize(const FcMap *m) {
    return m->esize - m->voff - (m->pads >> 4);
}

FcMap *fc_map_new(const FcType *kt, const FcType *vt) {
    if (!seeded) seed();
    FcMap *m = fc_alloc(fc_rt_al, sizeof(FcMap));
    m->h.rc = 1;
    m->kt = kt;
    m->vt = vt;
    usize ks = fc_type_size(kt), vs = fc_type_size(vt);
    /* The entry's size is kept in 4 bytes. No real type comes near. */
    if (ks > UINT32_MAX / 4 || vs > UINT32_MAX / 4) fc_panic(FC_LOC, "a map's key or value type is too large");
    m->kdrop = fc_type_drops(kt);
    m->vdrop = fc_type_drops(vt);
    m->voff = (uint32_t)(8 + round8(ks));
    m->esize = (uint32_t)(m->voff + round8(vs));
    m->pads = (uint8_t)((round8(ks) - ks) | (round8(vs) - vs) << 4);
    if (kt->secret || vt->secret) fc_secret_track(m);
    return m;
}

static bool map_is_secret(const FcMap *m) {
    return m->kt->secret || m->vt->secret
        || (fc_secret_any_live() && (fc_secret_is_tracked(m) || (m->entries && fc_secret_is_tracked(m->entries))));
}

/* Rebuilds the index for the entries, with room for `cap` of them. */
static void reindex(FcMap *m, bool promote) {
    if (!promote && !m->ibits && m->len <= TINY_LIMIT) return;
    uint8_t bits = 4;
    while (((u64)1 << bits) < 2 * (u64)m->cap) bits++;
    usize n = (usize)1 << bits;
    fc_free(fc_rt_al, m->index, nidx(m) * sizeof(uint32_t));
    m->index = fc_alloc(fc_rt_al, fc_mul_size(n, sizeof(uint32_t)));
    if (map_is_secret(m)) fc_secret_track(m->index);
    m->ibits = bits;
    for (usize i = 0; i < m->used; i++) {
        u64 h = entry_hash(entry(m, i));
        if (h == DEAD) continue;
        usize j = h & (n - 1);
        while (m->index[j]) j = (j + 1) & (n - 1);
        m->index[j] = (uint32_t)(i + 1);
    }
}

/* Drops the dead entries, keeping the live ones in order. */
static void compact(FcMap *m) {
    usize old_used = m->used;
    usize k = 0;
    for (usize i = 0; i < old_used; i++) {
        char *e = entry(m, i);
        if (entry_hash(e) == DEAD) continue;
        if (k != i) memcpy(entry(m, k), e, m->esize);
        k++;
    }
    if (k < old_used && map_is_secret(m))
        fc_wipe(entry(m, k), (old_used - k) * m->esize);
    m->used = k;
    reindex(m, false);
}

/* Room for one more entry when the entries are full: compacts if half
 * are dead, else doubles. */
static void make_room(FcMap *m, const char *f, int l) {
    if (m->cap && m->len <= m->used / 2) {
        compact(m);
        return;
    }
    if (m->used >= MAP_MAX) fc_panic(f, l, "a map can hold at most %u entries", MAP_MAX);
    usize cap = !m->cap ? FIRST_CAP : m->cap > MAP_MAX / 2 ? MAP_MAX : (usize)m->cap * 2;
    void *old_entries = m->entries;
    m->entries = fc_grow(fc_rt_al, m->entries, (usize)m->cap * m->esize, fc_mul_size(cap, m->esize));
    if (!old_entries && m->entries && map_is_secret(m)) fc_secret_track(m->entries);
    m->cap = (uint32_t)cap;
    reindex(m, false);
}

/* Where `key` is: its entry position, or SIZE_MAX. *at gets the index
 * slot that holds it, or where it would go. */
static usize lookup(const FcMap *m, const void *key, u64 h, usize *at) {
    if (!m->ibits) {
        for (usize i = 0; i < m->used; i++) {
            const char *e = entry(m, i);
            if (entry_hash(e) != DEAD && key_eq(m->kt, e + 8, key)) return i;
        }
        return SIZE_MAX;
    }
    usize mask = ((usize)1 << m->ibits) - 1, j = h & mask, free = SIZE_MAX;
    for (;; j = (j + 1) & mask) {
        uint32_t e = m->index[j];
        if (!e) {
            *at = free != SIZE_MAX ? free : j;
            return SIZE_MAX;
        }
        const char *ent = entry(m, e - 1);
        u64 eh = entry_hash(ent);
        if (eh == DEAD) {
            if (free == SIZE_MAX) free = j;
        } else if (eh == h && key_eq(m->kt, ent + 8, key)) {
            *at = j;
            return e - 1;
        }
    }
}

/* ---------------------------------------------------------------- operations */

void fc_map_free(FcMap *m) {
    bool kd = m->kdrop, vd = m->vdrop;
    for (usize i = 0; (kd || vd) && i < m->used; i++) {
        char *e = entry(m, i);
        if (entry_hash(e) == DEAD) continue;
        if (kd) fc_val_release(m->kt, e + 8);
        if (vd) fc_val_release(m->vt, e + m->voff);
    }
    fc_free(fc_rt_al, m->entries, (usize)m->cap * m->esize);
    fc_free(fc_rt_al, m->index, nidx(m) * sizeof(uint32_t));
    fc_free(fc_rt_al, m, sizeof(FcMap));
}

void fc_map_unique_slow(FcMap **slot) {
    FcMap *m = *slot;
    if (m->h.rc < 0) {
        /* The shared empty map, `{}`: the first change starts a map of
         * its own. Not a clone: there was nothing to copy. */
        *slot = fc_map_new(m->kt, m->vt);
        return;
    }
    if (m->h.rc == 1) return;
    if (!m->h.rc) fc_panic(FC_LOC, "invalid reference count on map copy (runtime bug)");
    bool secret = map_is_secret(m);
    FcMap *c = fc_map_new(m->kt, m->vt);
    c->cap = m->len < FIRST_CAP ? FIRST_CAP : m->len;
    c->entries = fc_grow(fc_rt_al, NULL, 0, fc_mul_size(c->cap, c->esize));
    if (secret) {
        fc_secret_track(c);
        fc_secret_track(c->entries);
    }
    for (usize i = 0; i < m->used; i++) {
        char *e = entry(m, i);
        if (entry_hash(e) == DEAD) continue;
        char *d = entry(c, c->used++);
        memcpy(d, e, m->esize);
        if (m->kdrop) fc_val_retain(m->kt, d + 8);
        if (m->vdrop) fc_val_retain(m->vt, d + m->voff);
    }
    c->len = c->used;
    /* A small copy can use the linear representation; larger copies
     * already contain valid hashes. */
    reindex(c, false);
    fc_rc_release(&m->h); /* shared on entry, so another owner remains */
    *slot = c;
    FC_OWN_COUNT(map_clones);
}

FcMap *fc_map_copy(const FcMap *m) {
    bool secret = map_is_secret(m);
    FcMap *c = fc_map_new(m->kt, m->vt);
    if (secret) fc_secret_track(c);
    if (!m->len) return c;
    c->cap = m->len < FIRST_CAP ? FIRST_CAP : m->len;
    c->entries = fc_grow(fc_rt_al, NULL, 0, fc_mul_size(c->cap, c->esize));
    if (secret) fc_secret_track(c->entries);
    for (usize i = 0; i < m->used; i++) {
        char *e = entry(m, i);
        if (entry_hash(e) == DEAD) continue;
        char *d = entry(c, c->used++);
        memcpy(d, e, m->esize);
        if (m->kdrop) fc_val_copy_here(m->kt, d + 8, e + 8);
        if (m->vdrop) fc_val_copy_here(m->vt, d + m->voff, e + m->voff);
    }
    c->len = c->used;
    reindex(c, false);
    return c;
}

const void *fc_map_find(const FcMap *m, const void *key) {
    usize at = 0;
    usize i = lookup(m, key, m->ibits ? hash_key(m->kt, key) : 0, &at);
    return i == SIZE_MAX ? NULL : entry(m, i) + m->voff;
}

_Noreturn static void missing(const FcMap *m, const void *key, const char *f, int l) {
    /* Text, and what may hold it, isn't written in a diagnostic
     * (docs/security-guidelines.md section 3): numbers are. */
    switch (m->kt->kind) {
    case FC_T_INT: case FC_T_FIXED: case FC_T_FLOAT: case FC_T_BOOL: case FC_T_DEC: break;
    default: fc_panic(f, l, "the key is not in the map");
    }
    FcBuf b = { 0 };
    fc_fmt_repr(&b, m->kt, key);
    fc_panic(f, l, "key %.*s is not in the map", (int)b.len, b.ptr);
}

const void *fc_map_get_or_panic(const FcMap *m, const void *key, const char *f, int l) {
    const void *v = fc_map_find(m, key);
    if (!v) missing(m, key, f, l);
    return v;
}

void *fc_map_at(FcMap **slot, const void *key, const char *f, int l) {
    const void *v = fc_map_get_or_panic(*slot, key, f, l);
    if ((*slot)->h.rc == 1) return (void *)v;
    fc_map_unique_slow(slot);
    return (void *)fc_map_find(*slot, key);
}

/* Insert a key already known absent; re-probe only after layout changes.
 * The map takes a count of the key, unless the caller hands it one. */
static void insert_absent(FcMap *m, const void *key, bool owned_key, const void *owned_value, u64 h, usize at, const char *f, int l) {
    /* Room first: a map still scanned grows without building an index,
     * so promoting it below builds the index once, for the new room. */
    if (m->used == m->cap) {
        make_room(m, f, l);
        if (m->ibits) lookup(m, key, h, &at); /* the index changed */
    }
    if (!m->ibits && m->len == TINY_LIMIT) {
        /* Promote before inserting. Rebuild hashes for every live entry.
         * The explicit promotion flag forces index allocation. */
        for (usize j = 0; j < m->used; j++) {
            char *old = entry(m, j);
            if (entry_hash(old) != DEAD)
                *(u64 *)old = hash_key(m->kt, old + 8);
        }
        reindex(m, true);
        h = hash_key(m->kt, key);
        lookup(m, key, h, &at);
    }
    char *e = entry(m, m->used);
    *(u64 *)e = h;
    memcpy(e + 8, key, ksize(m));
    if (m->kdrop && !owned_key) fc_val_retain(m->kt, e + 8);
    memcpy(e + m->voff, owned_value, vsize(m));
    if (m->ibits) m->index[at] = m->used + 1;
    m->used++;
    m->len++;
}

static void set(FcMap **slot, const void *key, bool owned_key, const void *owned_value, const char *f, int l) {
    fc_map_unique(slot);
    FcMap *m = *slot;
    u64 h = m->ibits ? hash_key(m->kt, key) : 0;
    usize at = 0;
    usize i = lookup(m, key, h, &at);
    if (i != SIZE_MAX) {
        char *v = entry(m, i) + m->voff;
        if (m->vdrop) fc_val_release(m->vt, v);
        memcpy(v, owned_value, vsize(m));
        /* The entry keeps the key it has; the one handed over is dropped.
         * Keys are nearly always strings: release those without dispatch. */
        if (owned_key && m->kt->kind == FC_T_STR) fc_str_release(*(FcStr *const *)key);
        else if (owned_key && m->kdrop) fc_val_release(m->kt, key);
        return;
    }
    insert_absent(m, key, owned_key, owned_value, h, at, f, l);
}

void fc_map_set(FcMap **slot, const void *key, const void *owned_value, const char *f, int l) {
    set(slot, key, false, owned_value, f, l);
}

void fc_map_set_owned_key(FcMap **slot, const void *owned_key, const void *owned_value, const char *f, int l) {
    set(slot, owned_key, true, owned_value, f, l);
}

/* Checked accumulation for maps with int values. Shared maps use the
 * original read-before-write path, preserving snapshot and panic order. */
void fc_map_accumulate_int(FcMap **slot, const void *key, i64 fallback, i64 delta, const char *f, int l) {
    FcMap *m = *slot;
    if (m->h.rc != 1) {
        const i64 *old = fc_map_find(m, key);
        i64 value = fc_add(old ? *old : fallback, delta, f, l);
        fc_map_set(slot, key, &value, f, l);
        return;
    }
    u64 h = m->ibits ? hash_key(m->kt, key) : 0;
    usize at = 0;
    usize i = lookup(m, key, h, &at);
    if (i != SIZE_MAX) {
        i64 *v = (i64 *)(entry(m, i) + m->voff);
        *v = fc_add(*v, delta, f, l);
    } else {
        i64 value = fc_add(fallback, delta, f, l);
        insert_absent(m, key, false, &value, h, at, f, l);
    }
}

bool fc_map_get(const FcMap *m, const void *key, void *out) {
    const void *v = fc_map_find(m, key);
    if (!v) return false;
    memcpy(out, v, vsize(m));
    if (m->vdrop) fc_val_retain(m->vt, out);
    return true;
}

bool fc_map_contains(const FcMap *m, const void *key) {
    return fc_map_find(m, key) != NULL;
}

bool fc_map_remove(FcMap **slot, const void *key, void *out) {
    if (!fc_map_find(*slot, key)) return false;
    fc_map_unique(slot);
    FcMap *m = *slot;
    usize at = 0;
    usize i = lookup(m, key, m->ibits ? hash_key(m->kt, key) : 0, &at);
    char *e = entry(m, i);
    if (m->kdrop) fc_val_release(m->kt, e + 8);
    memcpy(out, e + m->voff, vsize(m)); /* ownership moves to out */
    if (map_is_secret(m)) fc_wipe(e + 8, m->esize - 8);
    *(u64 *)e = DEAD;
    m->len--;
    if (!m->ibits || (m->used >= 16 && m->len <= m->used / 2)) compact(m);
    return true;
}

const char *fc_map_next(const FcMap *m, usize *i) {
    while (*i < m->used) {
        const char *e = entry(m, (*i)++);
        if (entry_hash(e) != DEAD) return e;
    }
    return NULL;
}

/* keys(), values() and pairs(): copies in insertion order. For pairs,
 * `pt` describes the (K, V) tuple. */
static FcArr *collect(const FcMap *m, const FcType *et, int what) {
    FcArr *a = fc_arr_new(et, m->len);
    if (map_is_secret(m)) fc_secret_track_arr(a);
    usize es = fc_type_size(et), ks = fc_type_size(m->kt), vs = fc_type_size(m->vt);
    usize i = 0;
    for (const char *e; (e = fc_map_next(m, &i));) {
        char *d = (char *)a->data + a->len++ * es;
        if (what == 2) {
            memcpy(d + et->fields[0].offset, e + 8, ks);
            memcpy(d + et->fields[1].offset, e + m->voff, vs);
        } else {
            memcpy(d, what == 0 ? e + 8 : e + m->voff, es);
        }
        fc_val_retain(et, d);
    }
    return a;
}

FcArr *fc_map_keys(const FcMap *m) {
    return collect(m, m->kt, 0);
}

FcArr *fc_map_values(const FcMap *m) {
    return collect(m, m->vt, 1);
}

FcArr *fc_map_pairs(const FcMap *m, const FcType *pt) {
    return collect(m, pt, 2);
}

bool fc_map_eq(const FcMap *a, const FcMap *b) {
    if (a->len != b->len) return false;
    usize i = 0;
    for (const char *e; (e = fc_map_next(a, &i));) {
        const void *v = fc_map_find(b, e + 8);
        if (!v || !fc_val_eq(a->vt, e + a->voff, v)) return false;
    }
    return true;
}
