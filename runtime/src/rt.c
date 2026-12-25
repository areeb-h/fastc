#include "fastc/rt.h"

#include <stdarg.h>
#include <stdlib.h>
#include <unistd.h>

const FcType fc_t_int = { .kind = FC_T_INT };
const FcType fc_t_float = { .kind = FC_T_FLOAT };
const FcType fc_t_bool = { .kind = FC_T_BOOL };
const FcType fc_t_str = { .kind = FC_T_STR, .drop = true };
const FcType fc_t_i8 = { .kind = FC_T_FIXED, .size = 1, .is_signed = true };
const FcType fc_t_i16 = { .kind = FC_T_FIXED, .size = 2, .is_signed = true };
const FcType fc_t_i32 = { .kind = FC_T_FIXED, .size = 4, .is_signed = true };
const FcType fc_t_byte = { .kind = FC_T_FIXED, .size = 1 };
const FcType fc_t_u16 = { .kind = FC_T_FIXED, .size = 2 };
const FcType fc_t_u32 = { .kind = FC_T_FIXED, .size = 4 };
const FcType fc_t_u64 = { .kind = FC_T_FIXED, .size = 8 };

/* The allocator values are made with: per thread, since a `region`
 * installs its own on the thread that enters it. A std.par pool thread
 * starts with the heap (fc_par_thread; ADR 0117 section 7.2). */
_Thread_local FcAlloc fc_rt_al;
#ifdef FC_OWNERSHIP_METRICS
FcOwnershipMetrics fc_ownership_metrics;
#endif
#ifdef FC_RESOURCE_METRICS
static void resources_report(void) {
    const FcAllocMetrics *a = &fc_alloc_metrics;
    const FcOwnershipMetrics *o = &fc_ownership_metrics;
    fc_out_flush();
    fflush(stdout);
    fprintf(stderr, "fastc_resources {\"allocations\":%llu,\"resizes\":%llu,\"frees\":%llu,"
            "\"bytes_allocated\":%llu,\"peak_live_bytes\":%llu,\"retains\":%llu,\"releases\":%llu,"
            "\"null_releases\":%llu,\"array_clones\":%llu,\"map_clones\":%llu}\n",
            (unsigned long long)a->allocations, (unsigned long long)a->resizes,
            (unsigned long long)a->frees, (unsigned long long)a->bytes_allocated,
            (unsigned long long)a->peak_live_bytes, (unsigned long long)o->retain_calls,
            (unsigned long long)o->release_calls, (unsigned long long)o->null_release_calls,
            (unsigned long long)o->array_clones,
            (unsigned long long)o->map_clones);
}
/* A constructor, so a program that never allocates still reports. */
__attribute__((constructor)) static void resources_start(void) {
    if (atexit(resources_report) != 0) abort();
}
#endif
static FcTracker tracker;
static bool debug_mode;
/* Where owned blocks come from (ADR 0067 O6): the heap, or the tracker. */
static FcAlloc block_al;

/* Separate release lifecycle so section GC can discard diagnostics. */
void fc_rt_init_release(void) {
    fc_rt_al = fc_heap;
}

int fc_rt_finish_release(int code) {
    fc_out_flush();
    fflush(stdout);
    return code;
}

void fc_rt_init(bool debug) {
    debug_mode = debug;
    if (debug) {
        tracker = (FcTracker){ .parent = fc_heap };
        fc_rt_al = fc_tracker_alloc(&tracker);
        block_al = fc_rt_al;
    } else {
        fc_rt_init_release();
    }
}

int fc_rt_finish(int code) {
    fc_out_flush();
    fflush(stdout);
    if (debug_mode && tracker.live_count != 0) {
        fprintf(stderr, "fastc runtime: memory leak detected (this is a compiler bug)\n");
        fc_tracker_report(&tracker);
        _exit(70);
    }
    if (debug_mode && fc_secret_live() != 0) {
        fprintf(stderr, "fastc runtime: %zu secret allocation(s) still tracked at exit (this is a compiler bug)\n",
                fc_secret_live());
        _exit(70);
    }
    return code;
}

void (*fc_panic_hook)(const char *file, int line, const char *message);
void (*volatile fc_panic_notify)(void);

void fc_panic(const char *file, int line, const char *fmt, ...) {
    fc_panic_notify_once();
    fc_out_flush();
    fflush(stdout);
    va_list ap;
    va_start(ap, fmt);
    if (fc_panic_hook) {
        char message[2048];
        vsnprintf(message, sizeof message, fmt, ap);
        va_end(ap);
        void (*hook)(const char *, int, const char *) = fc_panic_hook;
        fc_panic_hook = NULL;
        hook(file, line, message);
        _exit(101);
    }
    fprintf(stderr, "panic at %s:%d: ", file, line);
    vfprintf(stderr, fmt, ap);
    va_end(ap);
    fputc('\n', stderr);
    fflush(stderr);
    _exit(101);
}

/* ---------------------------------------------------------------- values */

usize fc_type_size(const FcType *t) {
    switch (t->kind) {
    case FC_T_INT:   return sizeof(i64);
    case FC_T_FLOAT: return sizeof(f64);
    case FC_T_BOOL:  return sizeof(bool);
    case FC_T_STR:   return sizeof(FcStr *);
    case FC_T_ARR:   return sizeof(FcArr *);
    case FC_T_MAP:   return sizeof(FcMap *);
    case FC_T_HANDLE: return sizeof(FcHandle *);
    case FC_T_FIXED: case FC_T_DEC:
    case FC_T_REC:
    case FC_T_SUM:   return t->size;
    }
    return 0;
}

const FcField *fc_fields_of(const FcType *t, const void *slot, usize *n, const char **name) {
    if (t->kind == FC_T_SUM) {
        const FcVariant *v = &t->variants[fc_sum_tag(t, slot)];
        *n = v->nfields;
        *name = v->name;
        return v->fields;
    }
    *n = t->nfields;
    *name = t->name;
    return t->fields;
}

bool fc_type_drops(const FcType *t) {
    return t->kind == FC_T_STR || t->kind == FC_T_ARR || t->kind == FC_T_MAP || t->kind == FC_T_HANDLE || ((t->kind == FC_T_REC || t->kind == FC_T_SUM) && t->drop);
}

void fc_val_retain(const FcType *t, const void *slot) {
    switch (t->kind) {
    case FC_T_STR: fc_str_retain(*(FcStr *const *)slot); break;
    case FC_T_ARR: fc_arr_retain(*(FcArr *const *)slot); break;
    case FC_T_MAP: fc_map_retain(*(FcMap *const *)slot); break;
    case FC_T_HANDLE: fc_handle_retain(*(FcHandle *const *)slot); break;
    case FC_T_REC:
    case FC_T_SUM: {
        if (!t->drop) break;
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, slot, &n, &name);
        for (usize i = 0; i < n; i++) fc_val_retain(f[i].type, (const char *)slot + f[i].offset);
        break;
    }
    default: break;
    }
}

void fc_val_release(const FcType *t, const void *slot) {
    switch (t->kind) {
    case FC_T_STR: fc_str_release(*(FcStr *const *)slot); break;
    case FC_T_ARR: fc_arr_release(*(FcArr *const *)slot); break;
    case FC_T_MAP: fc_map_release(*(FcMap *const *)slot); break;
    case FC_T_HANDLE: fc_handle_release(*(FcHandle *const *)slot); break;
    case FC_T_REC:
    case FC_T_SUM: {
        if (!t->drop) break;
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, slot, &n, &name);
        for (usize i = 0; i < n; i++) fc_val_release(f[i].type, (const char *)slot + f[i].offset);
        if (t->secret) fc_wipe((void *)slot, fc_type_size(t));
        break;
    }
    default: break;
    }
}

bool fc_secret_str_is_tracked(const FcStr *s) {
    if (!s || !fc_secret_any_live()) return false;
    if (fc_secret_is_tracked(s)) return true;
    const FcStr *owner = fc_str_owner(s);
    return owner && fc_secret_is_tracked(owner);
}

void fc_secret_track_str(const FcStr *s) {
    if (!s) return;
    if (s->h.rc > 0) fc_secret_track((void *)s);
    const FcStr *owner = fc_str_owner(s);
    if (owner && owner->h.rc > 0) fc_secret_track((void *)owner);
}

bool fc_secret_arr_is_tracked(const FcArr *a) {
    if (!a || !fc_secret_any_live()) return false;
    if (fc_secret_is_tracked(a)) return true;
    if (fc_arr_is_slice(a)) {
        const FcArr *owner = fc_arr_owner(a);
        return owner && (fc_secret_is_tracked(owner) || (owner->data && fc_secret_is_tracked(owner->data)));
    }
    return !fc_arr_inline(a) && a->data && fc_secret_is_tracked(a->data);
}

void fc_secret_track_arr(const FcArr *a) {
    if (!a || a->h.rc <= 0) return;
    fc_secret_track((void *)a);
    if (fc_arr_is_slice(a)) {
        const FcArr *owner = fc_arr_owner(a);
        if (owner) fc_secret_track_arr(owner);
        return;
    }
    if (!fc_arr_inline(a) && a->data) fc_secret_track(a->data);
}

void fc_secret_mark(const void *val, const FcType *t) {
    if (!val || !t) return;
    switch (t->kind) {
    case FC_T_STR: {
        const FcStr *s = *(FcStr *const *)val;
        fc_secret_track_str(s);
        break;
    }
    case FC_T_ARR: {
        const FcArr *a = *(FcArr *const *)val;
        if (!a) break;
        fc_secret_track_arr(a);
        const FcType *et = fc_arr_et(a);
        if (fc_type_drops(et)) {
            usize es = fc_type_size(et);
            for (usize i = 0; i < a->len; i++) fc_secret_mark((const char *)a->data + i * es, et);
        }
        break;
    }
    case FC_T_MAP: {
        const FcMap *m = *(FcMap *const *)val;
        if (!m || m->h.rc <= 0) break;
        fc_secret_track((void *)m);
        if (m->entries) fc_secret_track(m->entries);
        if (m->index) fc_secret_track(m->index);
        if (m->kdrop || m->vdrop) {
            usize i = 0;
            for (const char *e; (e = fc_map_next(m, &i));) {
                if (m->kdrop) fc_secret_mark(e + 8, m->kt);
                if (m->vdrop) fc_secret_mark(e + m->voff, m->vt);
            }
        }
        break;
    }
    case FC_T_REC:
    case FC_T_SUM: {
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, val, &n, &name);
        for (usize i = 0; i < n; i++) fc_secret_mark((const char *)val + f[i].offset, f[i].type);
        break;
    }
    default: break;
    }
}

void fc_val_copy_here(const FcType *t, void *dst, const void *src) {
    switch (t->kind) {
    case FC_T_STR: {
        const FcStr *s = *(FcStr *const *)src;
        FcStr *c = s ? fc_str_new(s->ptr, s->len) : NULL;
        if (c && fc_secret_str_is_tracked(s)) fc_secret_track_str(c);
        *(FcStr **)dst = c;
        break;
    }
    case FC_T_ARR: {
        const FcArr *a = *(FcArr *const *)src;
        if (!a) {
            *(FcArr **)dst = NULL;
            break;
        }
        FcArr *c = fc_arr_new(fc_arr_et(a), a->len);
        if (fc_secret_arr_is_tracked(a)) fc_secret_track_arr(c);
        usize size = fc_type_size(fc_arr_et(a));
        bool deep = fc_type_drops(fc_arr_et(a));
        for (usize i = 0; i < a->len; i++) {
            const char *from = (const char *)a->data + i * size;
            char *to = (char *)c->data + i * size;
            if (deep) fc_val_copy_here(fc_arr_et(a), to, from);
            else memcpy(to, from, size);
        }
        c->len = a->len;
        *(FcArr **)dst = c;
        break;
    }
    case FC_T_MAP: {
        const FcMap *m = *(FcMap *const *)src;
        *(FcMap **)dst = m ? fc_map_copy(m) : NULL;
        break;
    }
    case FC_T_HANDLE:
        fc_panic(FC_LOC, "a handle can't be copied (this is a compiler bug)");
    case FC_T_REC:
    case FC_T_SUM: {
        memcpy(dst, src, fc_type_size(t));
        if (!t->drop) break;
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, src, &n, &name);
        for (usize i = 0; i < n; i++)
            fc_val_copy_here(f[i].type, (char *)dst + f[i].offset, (const char *)src + f[i].offset);
        if (t->secret) fc_secret_mark(dst, t);
        break;
    }
    default: memcpy(dst, src, fc_type_size(t)); break;
    }
}

void fc_val_copy(const FcType *t, void *dst, const void *src, FcAlloc al) {
    FcAlloc saved = fc_rt_al;
    fc_rt_al = al;
    fc_val_copy_here(t, dst, src);
    fc_rt_al = saved;
}

/* ---------------------------------------------------------------- strings */

void fc_str_free(FcStr *s) {
    /* The block's size follows from the kind of string (ADR 0080, L1); the
     * debug tracker checks it on every free, so a string of the wrong kind
     * fails there. */
    if (fc_str_plain(s)) {
        fc_free(fc_rt_al, s, sizeof(FcStr) + s->len + 1);
        return;
    }
    FcStrX *x = (FcStrX *)s;
    if (x->owner) {
        /* A view: the bytes are its root's. */
#ifdef FC_DEBUG
        if (x->cap != 0) fc_panic(FC_LOC, "a string view has room (this is a compiler bug)");
#endif
        FcStr *root = x->owner;
        fc_free(fc_rt_al, s, sizeof(FcStrX));
        fc_str_release(root);
        return;
    }
#ifdef FC_DEBUG
    if (s->ptr != (const char *)(x + 1) || x->cap < s->len)
        fc_panic(FC_LOC, "a freed string's header is inconsistent (this is a compiler bug)");
#endif
    fc_free(fc_rt_al, s, sizeof(FcStrX) + x->cap + 1);
}

bool fc_str_eq(const FcStr *a, const FcStr *b) {
    return a->len == b->len && (a->len == 0 || memcmp(a->ptr, b->ptr, a->len) == 0);
}

i64 fc_str_key_find(const FcStr *s, const FcStrKey *slots, usize mask, usize probes, usize longest) {
    if (s->len > longest) return -1;
    /* FNV-1a from the length: the hash keyed.rs placed the keys by. */
    u64 h = 0xcbf29ce484222325ull ^ (u64)s->len;
    for (usize i = 0; i < s->len; i++) {
        h ^= (unsigned char)s->ptr[i];
        h *= 0x100000001b3ull;
    }
    usize at = (usize)h & mask;
    for (usize q = 0; q < probes; q++) {
        const FcStrKey *k = &slots[at];
        if (k->region < 0) return -1;
        if (k->len == s->len && (s->len == 0 || memcmp(k->ptr, s->ptr, s->len) == 0)) return k->region;
        at = (at + 1) & mask;
    }
    return -1;
}

usize fc_key_bounds_i64(i64 x, const i64 *starts, usize n) {
    usize lo = 0, hi = n;
    while (hi - lo > 1) {
        usize mid = lo + (hi - lo) / 2;
        if (starts[mid] <= x) lo = mid; else hi = mid;
    }
    return lo;
}

usize fc_key_bounds_u64(u64 x, const u64 *starts, usize n) {
    usize lo = 0, hi = n;
    while (hi - lo > 1) {
        usize mid = lo + (hi - lo) / 2;
        if (starts[mid] <= x) lo = mid; else hi = mid;
    }
    return lo;
}

int fc_str_cmp(const FcStr *a, const FcStr *b) {
    usize n = a->len < b->len ? a->len : b->len;
    int c = n ? memcmp(a->ptr, b->ptr, n) : 0;
    if (c) return c < 0 ? -1 : 1;
    return (a->len > b->len) - (a->len < b->len);
}

i64 fc_str_count(const FcStr *s) {
    i64 n = 0;
    for (usize i = 0; i < s->len; i++)
        if (((unsigned char)s->ptr[i] & 0xC0) != 0x80) n++;
    return n;
}

/* ---------------------------------------------------------------- arrays */

/* Arrays created with at most this many bytes of elements take one
 * allocation, not two: the elements follow the header. */
#define FC_ARR_INLINE_MAX 1024

/* 40 and 56 bytes with 64-bit pointers; 24 and 32 on wasm32. */
_Static_assert(sizeof(FcArr) == sizeof(FcObj) + sizeof(uintptr_t) + 2 * sizeof(usize) + sizeof(void *),
               "an array header has no padding");
_Static_assert(sizeof(FcArrX) == sizeof(FcArr) + sizeof(usize) + sizeof(void *), "an FcArrX adds two fields");
_Static_assert(offsetof(FcArrX, room) == sizeof(FcArr), "an FcArrX extends its FcArr");
_Static_assert(_Alignof(FcType) >= 4, "an array's kind bits live in its type pointer");
_Static_assert(sizeof(FcArr) % 8 == 0, "inline elements start 8-byte aligned");

FcArr *fc_arr_new(const FcType *et, usize cap) {
    usize es = fc_type_size(et);
    usize bytes = cap ? fc_mul_size(cap, es) : 0;
    bool in = bytes && bytes <= FC_ARR_INLINE_MAX;
    if (in && bytes < sizeof(FcArrX) - sizeof(FcArr)) {
        /* Inline room holds an FcArrX's fields once the elements outgrow
         * it, so it is at least 16 bytes; glibc's block is the same size. */
        cap = (sizeof(FcArrX) - sizeof(FcArr) + es - 1) / es;
        bytes = cap * es;
    }
    FcArr *a = fc_alloc(fc_rt_al, sizeof(FcArr) + (in ? bytes : 0));
    memset(a, 0, sizeof *a);
    a->h.rc = 1;
    a->et_tagged = (uintptr_t)et | (in ? FC_ARR_INLINE : 0);
    if (in) {
        a->data = a + 1;
        a->cap = cap;
    } else if (cap) {
        a->data = fc_grow(fc_rt_al, NULL, 0, bytes);
        a->cap = cap;
    }
    if (et->secret) fc_secret_track_arr(a);
    return a;
}

/* Resizes an array's element space to `cap` elements. Inline elements
 * move to a block of their own, and the room they leave holds the
 * FcArrX fields; the header never moves. */
static void arr_resize(FcArr *a, usize cap) {
    usize es = fc_type_size(fc_arr_et(a)), bytes = fc_mul_size(cap, es);
    bool tracked = fc_secret_arr_is_tracked(a);
    if (fc_arr_inline(a)) {
        usize room = a->cap * es;
        void *p = fc_grow(fc_rt_al, NULL, 0, bytes);
        memcpy(p, a->data, (a->len < cap ? a->len : cap) * es);
        if (tracked) {
            fc_wipe(a->data, room);
            fc_secret_track(p);
        }
        a->data = p;
        a->et_tagged = (a->et_tagged & ~FC_ARR_INLINE) | FC_ARR_EXT;
        FcArrX *x = (FcArrX *)a;
        x->room = room;
        x->owner = NULL;
    } else {
        void *old_data = a->data;
        a->data = fc_grow(fc_rt_al, a->data, a->cap * es, bytes);
        if (!old_data && a->data && tracked) fc_secret_track(a->data);
    }
    a->cap = cap;
}

#ifdef FC_DEBUG
static _Thread_local FcBorrow *borrows;

void fc_borrow_begin(FcBorrow *b, const FcArr *a) {
    *b = (FcBorrow){ .a = a, .outer = borrows };
    borrows = b;
}

void fc_borrow_end(FcBorrow *b) {
    if (borrows != b)
        fc_panic(FC_LOC, "ownership fact violated (compiler bug): borrows ended out of order");
    borrows = b->outer;
}

bool fc_borrowed(const FcArr *a) {
    for (const FcBorrow *b = borrows; b; b = b->outer)
        if (b->a == a) return true;
    return false;
}

void fc_moved_violated(const char *name) {
    fc_panic(FC_LOC, "ownership fact violated (compiler bug): `%s` read after it was moved", name);
}

void fc_borrow_violated(const FcArr *a, const char *what) {
    fc_panic(FC_LOC, "ownership fact violated (compiler bug): an array a loop reads without a snapshot was %s (%zu elements)",
             what, a->len);
}
#endif

void fc_arr_free(FcArr *a) {
    FC_BORROW_CHECK(a, "freed");
    const FcType *et = fc_arr_et(a);
    usize es = fc_type_size(et);
    if (fc_arr_ext(a)) {
        FcArrX *x = (FcArrX *)a;
#ifdef FC_DEBUG
        if (fc_arr_inline(a) || (x->owner ? x->room != 0 || a->cap != a->len : x->room < sizeof *x - sizeof *a))
            fc_panic(FC_LOC, "array header is inconsistent (runtime bug)");
#endif
        if (x->owner) {
            /* A slice: the elements are its root's. */
            FcArr *root = x->owner;
            fc_free(fc_rt_al, a, sizeof *x);
            fc_arr_release(root);
            return;
        }
    }
#ifdef FC_DEBUG
    if (fc_arr_inline(a) && a->data != (void *)(a + 1))
        fc_panic(FC_LOC, "array header is inconsistent (runtime bug)");
#endif
    if (fc_type_drops(et))
        for (usize i = 0; i < a->len; i++) fc_val_release(et, (char *)a->data + i * es);
    if (fc_arr_inline(a)) {
        fc_free(fc_rt_al, a, sizeof *a + a->cap * es);
        return;
    }
    if (a->data) fc_free(fc_rt_al, a->data, a->cap * es);
    fc_free(fc_rt_al, a, sizeof *a + (fc_arr_ext(a) ? ((FcArrX *)a)->room : 0));
}

/* A copy owning its elements, for an array that is shared or a view. */
static FcArr *arr_copy(const FcArr *a, usize lo, usize n) {
    usize es = fc_type_size(fc_arr_et(a));
    FcArr *c = fc_arr_new(fc_arr_et(a), n);
    if (fc_secret_arr_is_tracked(a)) fc_secret_track_arr(c);
    if (n) memcpy(c->data, (const char *)a->data + lo * es, n * es);
    c->len = n;
    if (fc_type_drops(fc_arr_et(a)))
        for (usize i = 0; i < n; i++) fc_val_retain(fc_arr_et(c), (char *)c->data + i * es);
    return c;
}

void fc_arr_unique_slow(FcArr **slot) {
    FcArr *a = *slot;
    if (a->h.rc == 1 && !fc_arr_is_slice(a)) return;
    *slot = arr_copy(a, 0, a->len);
    fc_arr_release(a);
    FC_OWN_COUNT(array_clones);
}

FcArr *fc_arr_slice(FcArr *a, i64 lo, i64 hi, const char *f, int l) {
    if (lo < 0 || lo > hi || (u64)hi > a->len)
        fc_panic(f, l, "slice %lld..%lld out of bounds (count %zu)", (long long)lo, (long long)hi, a->len);
    if (lo == 0 && (usize)hi == a->len) return fc_arr_retain(a); /* the same value */
    usize n = (usize)(hi - lo), es = fc_type_size(fc_arr_et(a));
    if (n * es < 64) return arr_copy(a, (usize)lo, n);
    FcArr *root = fc_arr_is_slice(a) ? fc_arr_owner(a) : a;
    FcArrX *v = fc_alloc(fc_rt_al, sizeof *v);
    memset(v, 0, sizeof *v);
    v->a.h.rc = 1;
    v->a.et_tagged = (uintptr_t)fc_arr_et(a) | FC_ARR_EXT;
    v->a.data = (char *)a->data + (usize)lo * es;
    v->a.len = v->a.cap = n;
    v->owner = fc_arr_retain(root);
    if (fc_secret_arr_is_tracked(root)) fc_secret_track(&v->a);
    return &v->a;
}

FcArr *fc_arr_slice_from(FcArr *a, i64 lo, const char *f, int l) {
    return fc_arr_slice(a, lo, (i64)a->len, f, l);
}

void fc_arr_append(FcArr **slot, const FcArr *xs) {
    usize n = xs->len;
    if (n == 0) return;
    bool xs_secret = fc_secret_arr_is_tracked(xs);
    FcArr *keep = fc_arr_retain((FcArr *)xs); /* xs may be *slot itself */
    fc_arr_unique(slot);
    FcArr *a = *slot;
    usize es = fc_type_size(fc_arr_et(a));
    if (n > SIZE_MAX - a->len) fc_panic(__FILE__, __LINE__, "array size overflow");
    if (a->len + n > a->cap) {
        usize cap = a->cap ? a->cap : 4;
        while (cap < a->len + n) cap = fc_mul_size(cap, 2);
        arr_resize(a, cap);
    }
    if (xs_secret) fc_secret_track_arr(a);
    memcpy((char *)a->data + a->len * es, keep->data, n * es);
    if (fc_type_drops(fc_arr_et(a)))
        for (usize i = 0; i < n; i++) fc_val_retain(fc_arr_et(a), (char *)a->data + (a->len + i) * es);
    a->len += n;
    fc_arr_release(keep);
}

uint8_t *fc_arr_push_bytes(FcArr **slot, usize n) {
    fc_arr_unique(slot);
    FcArr *a = *slot;
    if (n > SIZE_MAX - a->len) fc_panic(__FILE__, __LINE__, "array size overflow");
    if (a->len + n > a->cap) {
        usize cap = a->cap ? a->cap : 16;
        while (cap < a->len + n) cap = fc_mul_size(cap, 2);
        arr_resize(a, cap);
    }
    uint8_t *p = (uint8_t *)a->data + a->len;
    memset(p, 0, n);
    a->len += n;
    return p;
}

void fc_bytes_panic(usize count, i64 at, const char *f, int l) {
    /* The first byte out of range: `at` itself, or the end. */
    i64 first = at < 0 || (u64)at >= count ? at : (i64)count;
    fc_panic(f, l, "index %lld out of bounds (count %zu)", (long long)first, count);
}

void fc_bounds_panic(const FcArr *a, i64 index, const char *f, int l) {
    fc_panic(f, l, "index %lld out of bounds (count %zu)", (long long)index, a->len);
}

/* ---------------------------------------------------------------- blocks
 *
 * A block comes from the heap, or the tracker in debug builds, never from
 * a region. Debug builds also keep the set of live blocks, so freeing one
 * twice is reported before the tracker reads freed memory.
 */

static void **live_blocks; /* open addressing; NULL empty, GONE_BLOCK removed */
static usize live_cap, live_used;
#define GONE_BLOCK ((void *)1)

static usize block_slot(void *p, usize cap) {
    return (usize)(((uintptr_t)p >> 4) * 0x9E3779B97F4A7C15ull) & (cap - 1);
}

static void live_add(void *p) {
    if ((live_used + 1) * 2 > live_cap) {
        usize cap = live_cap ? live_cap * 2 : 64;
        void **next = calloc(cap, sizeof *next);
        if (!next) fc_panic(FC_LOC, "out of memory tracking blocks");
        for (usize i = 0; i < live_cap; i++)
            if (live_blocks[i] && live_blocks[i] != GONE_BLOCK) {
                usize j = block_slot(live_blocks[i], cap);
                while (next[j]) j = (j + 1) & (cap - 1);
                next[j] = live_blocks[i];
            }
        free(live_blocks);
        live_blocks = next;
        live_cap = cap;
    }
    usize j = block_slot(p, live_cap);
    while (live_blocks[j] && live_blocks[j] != GONE_BLOCK) j = (j + 1) & (live_cap - 1);
    if (!live_blocks[j]) live_used++;
    live_blocks[j] = p;
}

static bool live_remove(void *p) {
    if (!live_cap) return false;
    for (usize j = block_slot(p, live_cap); live_blocks[j]; j = (j + 1) & (live_cap - 1))
        if (live_blocks[j] == p) {
            live_blocks[j] = GONE_BLOCK;
            return true;
        }
    return false;
}

FcBlock fc_block_alloc(usize elem_size, i64 n, const char *f, int l) {
    if (n < 0) fc_panic(f, l, "a block can't have %lld elements", (long long)n);
    if (!block_al.fn) block_al = fc_heap;
    usize bytes = fc_mul_size((usize)n, elem_size);
    FcBlock b = { NULL, (usize)n };
    if (bytes) {
        b.ptr = fc_alloc(block_al, bytes);
        if (debug_mode) live_add(b.ptr);
    }
    return b;
}

void fc_block_free(FcBlock b, usize elem_size, const char *f, int l) {
    if (!b.ptr) return;
    if (debug_mode && !live_remove(b.ptr))
        fc_panic(f, l, "ownership fact violated (compiler bug): a block was freed twice, or was never allocated");
    fc_free(block_al, b.ptr, b.len * elem_size);
}

FcArr *fc_block_to_array(const FcType *et, FcBlock b) {
    FcArr *a = fc_arr_new(et, b.len);
    if (b.len) memcpy(a->data, b.ptr, b.len * fc_type_size(et));
    a->len = b.len;
    return a;
}

/* ADR 0080, L3: the JSON decoder's scratch stack. An array being decoded
 * keeps its elements here, from its frame's start up; an array nested in
 * it opens a frame above them and is taken before its parent pushes
 * again, so each array's elements stay contiguous. At `]` they move into
 * an array allocated once, at its final size.
 *
 * An array whose elements pass FC_SCRATCH_SPILL bytes spills: they move
 * to an ordinary array with room for twice as many, and its later
 * elements are pushed there, doubling as before L3. Copying a large
 * array out of the stack would hold both at once, and the stack would
 * grow to the largest array decoded; spilling keeps it to about
 * FC_SCRATCH_SPILL bytes for each open array.
 *
 * The stack is per thread and comes from the heap itself, not the
 * program's allocator: it outlives regions and the tracker's scopes.
 * Spilled arrays come from the program's allocator, as any array does.
 * When the stack empties it keeps up to FC_SCRATCH_KEEP bytes. */
#define FC_SCRATCH_SPILL ((usize)64 << 10)
#define FC_SCRATCH_KEEP ((usize)1 << 20)
/* The first push fixes the element descriptor, including how to drop
 * values during cancellation. Empty frames have no descriptor. */
struct FcScratchFrame { usize start; FcArr *spill; const FcType *et; };
typedef FcScratchFrame ScratchFrame;
static _Thread_local FcScratchState scratch;

/* Transfer the descriptors, not the arrays. The decoder still accesses
 * its original thread-local storage directly. */
void fc_scratch_exchange(FcScratchState *state) {
    FcScratchState old = scratch;
    scratch = *state;
    *state = old;
}

void fc_scratch_dispose(FcScratchState *state) {
    if (state->depth) fc_panic(FC_LOC, "disposing a live decoder scratch stack");
    if (state->base) fc_free(fc_heap, state->base, state->cap);
    if (state->frames) fc_free(fc_heap, state->frames, state->room * sizeof(ScratchFrame));
    *state = (FcScratchState){0};
}

static void *scratch_grow(void *p, usize *cap, usize need, usize first, usize size) {
    if (need <= *cap) return p;
    usize c = *cap ? *cap : first;
    while (c < need) c = fc_mul_size(c, 2);
    p = fc_grow(fc_heap, p, fc_mul_size(*cap, size), fc_mul_size(c, size));
    *cap = c;
    return p;
}

usize fc_scratch_mark(void) {
    usize at = (scratch.used + 7) & ~(usize)7;
    if (at < scratch.used) fc_panic(FC_LOC, "array size overflow");
    scratch.used = at; /* within cap: cap is a multiple of 4096, used <= cap */
    scratch.frames = scratch_grow(scratch.frames, &scratch.room, scratch.depth + 1, 16, sizeof(ScratchFrame));
    scratch.frames[scratch.depth] = (ScratchFrame){ at, NULL, NULL };
    return scratch.depth++;
}

/* Moves one element of type `et` into the innermost open array: onto the
 * stack, or into its spilled array. A zero-sized element takes one byte,
 * so the count is still the bytes used divided by the step. */
void fc_scratch_push(const FcType *et, const void *elem) {
    if (!scratch.depth) fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
    ScratchFrame *f = &scratch.frames[scratch.depth - 1];
    if (!et || (f->et && f->et != et)) fc_panic(FC_LOC, "inconsistent decoder element type (runtime bug)");
    f->et = et;
    if (f->spill) {
        fc_arr_push(&f->spill, elem);
        return;
    }
    usize size = fc_type_size(et), step = size ? size : 1;
    if (step > FC_SCRATCH_SPILL - (scratch.used - f->start)) {
        usize n = (scratch.used - f->start) / step;
        FcArr *a = fc_arr_new(et, fc_mul_size(n + 1, 2));
        if (n && size) memcpy(a->data, scratch.base + f->start, n * size);
        a->len = n;
        scratch.used = f->start;
        f->spill = a;
        fc_arr_push(&f->spill, elem);
        return;
    }
    if (step > SIZE_MAX - scratch.used) fc_panic(FC_LOC, "array size overflow");
    scratch.base = scratch_grow(scratch.base, &scratch.cap, scratch.used + step, 4096, 1);
    if (size) memcpy(scratch.base + scratch.used, elem, size);
    scratch.used += step;
}

usize fc_scratch_depth(void) {
    return scratch.depth;
}

static void scratch_rewind(usize start) {
    scratch.depth--;
    scratch.used = start;
    if (!scratch.depth && scratch.cap > FC_SCRATCH_KEEP) {
        fc_free(fc_heap, scratch.base, scratch.cap);
        scratch.base = NULL;
        scratch.cap = scratch.used = 0;
    }
}

/* Move into a result of exactly the element count, or return the spill. */
FcArr *fc_scratch_take(const FcType *et, usize mark) {
    if (!scratch.depth || mark != scratch.depth - 1)
        fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
    ScratchFrame f = scratch.frames[mark];
    if (!et || (f.et && f.et != et)) fc_panic(FC_LOC, "inconsistent decoder element type (runtime bug)");
    usize es = fc_type_size(et), step = es ? es : 1;
    FcArr *a = f.spill;
    if (!a) {
        if ((scratch.used - f.start) % step) fc_panic(FC_LOC, "the decoder's scratch stack is inconsistent (runtime bug)");
        usize n = (scratch.used - f.start) / step;
        a = fc_arr_new(et, n);
        if (n && es) memcpy(a->data, scratch.base + f.start, n * es);
        a->len = n;
    }
    scratch_rewind(f.start);
    return a;
}

/* Cancellation (ADR 0107): drop pending elements in place, even when
 * there is no memory left for a temporary result array. */
void fc_scratch_unwind(usize depth) {
    if (depth > scratch.depth) fc_panic(FC_LOC, "invalid decoder unwind depth (runtime bug)");
    while (scratch.depth > depth) {
        ScratchFrame f = scratch.frames[scratch.depth - 1];
        if (f.spill) {
            fc_arr_release(f.spill);
        } else if (f.et && fc_type_drops(f.et)) {
            usize es = fc_type_size(f.et);
            if (!es || (scratch.used - f.start) % es)
                fc_panic(FC_LOC, "invalid decoder element size (runtime bug)");
            for (usize at = f.start; at < scratch.used; at += es)
                fc_val_release(f.et, scratch.base + at);
        }
        scratch_rewind(f.start);
    }
}

void fc_block_bounds_panic(FcBlock b, i64 index, const char *f, int l) {
    fc_panic(f, l, "index %lld out of bounds (count %zu)", (long long)index, b.len);
}

void fc_arr_push(FcArr **slot, const void *owned_elem) {
    fc_arr_unique(slot);
    FcArr *a = *slot;
    usize es = fc_type_size(fc_arr_et(a));
    if (a->len == a->cap) arr_resize(a, a->cap ? fc_mul_size(a->cap, 2) : 4);
    memcpy((char *)a->data + a->len * es, owned_elem, es);
    a->len++;
}

/* Reserve for a proven straight-line construction loop. Large or
 * unrepresentable requests retain the ordinary incremental growth path. */
void fc_arr_reserve_range(FcArr **slot, i64 start, i64 end, bool inclusive) {
    if (inclusive ? start > end : start >= end) return;
    u64 n = (u64)end - (u64)start;
    if (inclusive && ++n == 0) return;
    FcArr *a = *slot;
    usize es = fc_type_size(fc_arr_et(a));
    if (a->h.rc != 1 || fc_arr_is_slice(a) || n > SIZE_MAX - a->len) return;
    FC_BORROW_CHECK(a, "changed in place");
    usize cap = a->len + (usize)n;
    if (cap <= a->cap || cap > SIZE_MAX / es || cap > (usize)134217728 / es) return;
    arr_resize(a, cap);
}

/* Allocation-free periodic reduction. Failure leaves the accumulator unchanged. */
bool fc_periodic_dot(i64 n, i64 p, i64 q, i64 *total) {
    if (p < 1 || p > 65536 || q < 1 || q > 65536) return false;
    if (n <= 0) return true;
    u64 a = (u64)p, b = (u64)q;
    while (b) { u64 r = a % b; a = b; b = r; }
    u64 period = (u64)p / a * (u64)q;
    if (period > 65536) return false;
    u64 count = (u64)n;
    u64 room = (u64)INT64_MAX - (u64)*total;
    if (room > (u64)INT64_MAX) room = (u64)INT64_MAX;
    u64 full = count / period, tail = count % period;
    u64 limit = full ? period : tail, sum = 0, rest = 0;
    for (u64 i = 0; i < limit; i++) {
        u64 term = (i % (u64)p) * (i % (u64)q);
        sum += term;
        if (i < tail) rest += term;
    }
    /* Each term is below 2^32 and at most 2^16 terms are scanned,
     * so sum and rest fit u64. Check the exact increment before
     * multiplying; it must fit both i64 and the accumulator room. */
    if (rest > room || (sum && full > (room - rest) / sum)) return false;
    *total += (i64)(full * sum + rest);
    return true;
}

/* Guarded gap-count reduction. A failed guard never modifies total. */
bool fc_pair_distance(const FcArr *a, i64 n, i64 lo, i64 hi, i64 *total) {
    if (n <= 1) return true;
    if ((u64)n > a->len || (u64)n > UINT32_MAX || hi < lo) return false;
    u64 span = (u64)hi - (u64)lo;
    if (span >= 4096) return false;
    u64 count = (u64)n, pairs = count * (count - 1) / 2;
    u64 room = (u64)INT64_MAX - (u64)*total;
    if (pairs <= count + span + 1) return false;
    if (span && (pairs > room / span || pairs > (u64)INT64_MAX / span)) return false;
    const FcType *et = fc_arr_et(a);
    if (et != &fc_t_int && et != &fc_t_byte && et != &fc_t_i8 &&
        et != &fc_t_u16 && et != &fc_t_i16 && et != &fc_t_u32 && et != &fc_t_i32)
        return false;
    u64 bins[4096] = {0};
    for (usize i = 0; i < (usize)n; i++) {
        i64 x;
        if (et == &fc_t_int) x = ((const i64 *)a->data)[i];
        else if (et == &fc_t_byte) x = ((const uint8_t *)a->data)[i];
        else if (et == &fc_t_i8) x = ((const int8_t *)a->data)[i];
        else if (et == &fc_t_u16) x = ((const uint16_t *)a->data)[i];
        else if (et == &fc_t_i16) x = ((const int16_t *)a->data)[i];
        else if (et == &fc_t_u32) x = ((const uint32_t *)a->data)[i];
        else x = ((const int32_t *)a->data)[i];
        if (x < lo || x > hi) return false;
        bins[(u64)x - (u64)lo]++;
    }
    u64 prefix = 0, sum = 0;
    for (usize i = 0; i < span; i++) {
        prefix += bins[i];
        sum += prefix * (count - prefix);
    }
    *total += (i64)sum;
    return true;
}

/* Bulk append of false to a logical boolean array. */
void fc_arr_append_false(FcArr **slot, i64 start, i64 end, bool inclusive) {
    if (inclusive ? start > end : start >= end) return;
    u64 n = (u64)end - (u64)start;
    if (inclusive && ++n == 0) fc_panic(__FILE__, __LINE__, "array size overflow");
    fc_arr_unique(slot);
    FcArr *a = *slot;
    if (n > SIZE_MAX - a->len) fc_panic(__FILE__, __LINE__, "array size overflow");
    usize len = a->len + (usize)n;
    if (len > a->cap) arr_resize(a, len);
    memset((bool *)a->data + a->len, 0, (usize)n * sizeof(bool));
    a->len = len;
}

void fc_arr_pop(FcArr **slot, void *out, const char *f, int l) {
    if ((*slot)->len == 0) fc_panic(f, l, "pop() on an empty array");
    fc_arr_unique(slot);
    FcArr *a = *slot;
    usize es = fc_type_size(fc_arr_et(a));
    a->len--;
    void *elem = (char *)a->data + a->len * es;
    memcpy(out, elem, es); /* ownership moves to out */
    if (fc_arr_et(a)->secret || fc_secret_arr_is_tracked(a)) fc_wipe(elem, es);
}

void fc_arr_truncate(FcArr **slot, i64 n, const char *f, int l) {
    if (n < 0) fc_panic(f, l, "truncate() to a negative count");
    if ((u64)n >= (*slot)->len) return;
    fc_arr_unique(slot);
    FcArr *a = *slot;
    usize es = fc_type_size(fc_arr_et(a));
    if (fc_type_drops(fc_arr_et(a)))
        for (usize i = (usize)n; i < a->len; i++) fc_val_release(fc_arr_et(a), (char *)a->data + i * es);
    if (fc_arr_et(a)->secret || fc_secret_arr_is_tracked(a))
        fc_wipe((char *)a->data + (usize)n * es, (a->len - (usize)n) * es);
    a->len = (usize)n;
}

bool fc_val_eq(const FcType *t, const void *a, const void *b) {
    switch (t->kind) {
    /* Read through their bytes: a field of a `layout(packed)` record
     * may be misaligned. */
    case FC_T_INT:   { i64 x, y; memcpy(&x, a, sizeof x); memcpy(&y, b, sizeof y); return x == y; }
    case FC_T_FIXED: case FC_T_DEC: return memcmp(a, b, t->size) == 0;
    case FC_T_FLOAT: { f64 x, y; memcpy(&x, a, sizeof x); memcpy(&y, b, sizeof y); return x == y; }
    case FC_T_BOOL:  { bool x, y; memcpy(&x, a, sizeof x); memcpy(&y, b, sizeof y); return x == y; }
    case FC_T_STR:   return fc_str_eq(*(FcStr *const *)a, *(FcStr *const *)b);
    case FC_T_ARR:   return fc_arr_eq(*(FcArr *const *)a, *(FcArr *const *)b);
    case FC_T_MAP:   return fc_map_eq(*(FcMap *const *)a, *(FcMap *const *)b);
    case FC_T_HANDLE: return *(FcHandle *const *)a == *(FcHandle *const *)b; /* the checker refuses == on handles */
    case FC_T_SUM:
        if (fc_sum_tag(t, a) != fc_sum_tag(t, b)) return false;
        __attribute__((fallthrough)); /* same variant: compare its fields */
    case FC_T_REC: {
        usize n;
        const char *name;
        const FcField *f = fc_fields_of(t, a, &n, &name);
        for (usize i = 0; i < n; i++)
            if (!fc_val_eq(f[i].type, (const char *)a + f[i].offset, (const char *)b + f[i].offset)) return false;
        return true;
    }
    }
    return false;
}

bool fc_arr_eq(const FcArr *a, const FcArr *b) {
    if (a->len != b->len) return false;
    usize es = fc_type_size(fc_arr_et(a));
    for (usize i = 0; i < a->len; i++)
        if (!fc_val_eq(fc_arr_et(a), (char *)a->data + i * es, (char *)b->data + i * es)) return false;
    return true;
}

FcArr *fc_arr_sort_by(const FcArr *a, const FcArr *keys, FcKeyCmp cmp, const char *f, int l) {
    usize n = a->len;
    usize bytes = fc_mul_size(n ? n : 1, sizeof(usize));
    usize *idx = fc_alloc(fc_rt_al, bytes), *tmp = fc_alloc(fc_rt_al, bytes);
    for (usize i = 0; i < n; i++) idx[i] = i;
    /* Bottom-up merge sort of positions: stable, and O(n log n) always. */
    for (usize w = 1; w < n; w *= 2) {
        for (usize lo = 0; lo < n; lo += 2 * w) {
            usize mid = lo + w < n ? lo + w : n, hi = lo + 2 * w < n ? lo + 2 * w : n;
            usize i = lo, j = mid, k = lo;
            while (i < mid && j < hi) tmp[k++] = cmp(keys->data, idx[j], idx[i], f, l) < 0 ? idx[j++] : idx[i++];
            while (i < mid) tmp[k++] = idx[i++];
            while (j < hi) tmp[k++] = idx[j++];
        }
        usize *t = idx; idx = tmp; tmp = t;
    }
    FcArr *r = fc_arr_new(fc_arr_et(a), n);
    if (fc_secret_arr_is_tracked(a)) fc_secret_track_arr(r);
    usize es = fc_type_size(fc_arr_et(a));
    bool drops = fc_type_drops(fc_arr_et(a));
    for (usize i = 0; i < n; i++) {
        char *slot = (char *)r->data + i * es;
        memcpy(slot, (const char *)a->data + idx[i] * es, es);
        if (drops) fc_val_retain(fc_arr_et(a), slot);
    }
    r->len = n;
    fc_free(fc_rt_al, idx, bytes);
    fc_free(fc_rt_al, tmp, bytes);
    return r;
}

void *fc_arr_sort_span(FcArr **slot, i64 lo, i64 hi, bool whole, usize *n, const char *f, int l) {
    usize len = (*slot)->len;
    if (whole) {
        lo = 0;
        hi = (i64)len;
    } else if (lo < 0 || hi < lo || (u64)hi > len) {
        fc_panic(f, l, "sort(%lld..%lld) out of bounds (count %zu)", (long long)lo, (long long)hi, len);
    }
    *n = (usize)(hi - lo);
    if (*n < 2) return NULL;
    fc_arr_unique(slot);
    return (char *)(*slot)->data + (usize)lo * fc_type_size(fc_arr_et(*slot));
}

FcArr *fc_arr_take(const FcArr *a, i64 n, const char *f, int l) {
    if (n < 0) fc_panic(f, l, "take(%lld): the count can't be negative", (long long)n);
    usize k = (u64)n < a->len ? (usize)n : a->len, es = fc_type_size(fc_arr_et(a));
    FcArr *r = fc_arr_new(fc_arr_et(a), k);
    if (fc_secret_arr_is_tracked(a)) fc_secret_track_arr(r);
    if (k) memcpy(r->data, a->data, k * es);
    r->len = k;
    if (fc_type_drops(fc_arr_et(a)))
        for (usize i = 0; i < k; i++) fc_val_retain(fc_arr_et(a), (char *)r->data + i * es);
    return r;
}

/* `xs.flatten()` (ADR 0108): `a` holds arrays of `et`; their elements,
 * in order, retained, in one new array. The total is checked before it
 * is allocated. */
FcArr *fc_arr_flatten(const FcArr *a, const FcType *et, const char *f, int l) {
    FcArr *const *inner = (FcArr *const *)a->data;
    usize total = 0;
    bool secret = fc_secret_arr_is_tracked(a);
    for (usize i = 0; i < a->len; i++) {
        if (inner[i]->len > SIZE_MAX - total) fc_panic(f, l, "flatten(): the array would be too large");
        total += inner[i]->len;
        if (!secret && fc_secret_arr_is_tracked(inner[i])) secret = true;
    }
    FcArr *r = fc_arr_new(et, total);
    if (secret) fc_secret_track_arr(r);
    usize es = fc_type_size(et), at = 0;
    for (usize i = 0; i < a->len; i++) {
        usize n = inner[i]->len;
        if (n) memcpy((char *)r->data + at * es, inner[i]->data, n * es);
        at += n;
    }
    r->len = total;
    if (fc_type_drops(et))
        for (usize i = 0; i < total; i++) fc_val_retain(et, (char *)r->data + i * es);
    return r;
}

FcArr *fc_arr_repeat(const FcArr *a, i64 n, const char *f, int l) {
    if (n < 0) fc_panic(f, l, "repeat(%lld): the count can't be negative", (long long)n);
    usize es = fc_type_size(fc_arr_et(a));
    if (a->len && (u64)n > (SIZE_MAX / es) / a->len) fc_panic(f, l, "repeat(%lld): the array would be too large", (long long)n);
    usize k = a->len * (usize)n;
    FcArr *r = fc_arr_new(fc_arr_et(a), k);
    if (fc_secret_arr_is_tracked(a)) fc_secret_track_arr(r);
    /* One copy, then the filled part doubles: log2(n) copies, not n. */
    usize total = k * es, done = k ? a->len * es : 0;
    if (done) memcpy(r->data, a->data, done);
    while (done < total) {
        usize step = done < total - done ? done : total - done;
        memcpy((char *)r->data + done, r->data, step);
        done += step;
    }
    r->len = k;
    if (fc_type_drops(fc_arr_et(a)))
        for (usize i = 0; i < k; i++) fc_val_retain(fc_arr_et(a), (char *)r->data + i * es);
    return r;
}

i64 fc_arr_sum_int(const FcArr *a, const char *f, int l) {
    i64 s = 0;
    for (usize i = 0; i < a->len; i++) s = fc_add(s, ((const i64 *)a->data)[i], f, l);
    return s;
}

f64 fc_arr_sum_float(const FcArr *a) {
    /* Neumaier compensated summation: order-independent to within rounding. */
    f64 s = 0, c = 0;
    for (usize i = 0; i < a->len; i++) fc_sum_float_step(&s, &c, ((const f64 *)a->data)[i]);
    return fc_sum_float_end(s, c);
}

/* ---------------------------------------------------------------- errors */

_Thread_local FcFrame fc_trace[FC_TRACE_MAX];
_Thread_local usize fc_trace_len;

void fc_trace_fail(const FcType *t, const void *err) {
    fc_out_flush();
    fflush(stdout);
    FcBuf b = { 0 };
    fc_fmt(&b, t, err, NULL);
    fprintf(stderr, "error: %.*s\n", (int)b.len, b.ptr ? b.ptr : "");
    fc_buf_drop(&b);
    usize kept = fc_trace_len < FC_TRACE_MAX ? fc_trace_len : FC_TRACE_MAX;
    for (usize i = 0; i < kept; i++) fprintf(stderr, "  at %s:%d\n", fc_trace[i].file, fc_trace[i].line);
    if (fc_trace_len > kept) fprintf(stderr, "  ... and %zu more\n", fc_trace_len - kept);
    fflush(stderr);
    _exit(1);
}

/* ---------------------------------------------------------------- handles (ADR 0042) */

FcHandle *fc_handle_new(const char *name, void (*close)(FcHandle *)) {
    FcHandle *h = fc_alloc(fc_rt_al, sizeof *h);
    h->h.rc = 1;
    h->name = name;
    h->close = close;
    h->v.p = NULL;
    return h;
}

void fc_handle_free(FcHandle *h) {
    h->close(h);
    fc_free(fc_rt_al, h, sizeof *h);
}
