/*
 * fastc/rt.h — the runtime that compiled fastc programs link against.
 *
 * Values:
 *   int    -> int64_t          float -> double        bool -> bool
 *   str    -> FcStr *          [T]   -> FcArr *       {K: V} -> FcMap *
 *   records -> C structs        sum types -> C structs: a uint32_t tag, then a union
 *
 * Strings and arrays are reference-counted. The language has value
 * semantics, so every mutation of an array first makes it unique
 * (copy-on-write). Literals are immortal (rc < 0) and never freed.
 * Records and sum types are plain structs held by value; copying one
 * retains its reference-counted fields.
 *
 * Panics go through fc_panic (core.h). Generated code uses #line
 * directives, so __FILE__/__LINE__ are places in the .fc source.
 *
 * This is the only header generated code includes. Every public name starts
 * with fc_/Fc/FC_, so it can't collide with user code.
 */
#ifndef FASTC_RT_H
#define FASTC_RT_H

#include "alloc.h"

#include <float.h>
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

/* Numerical ABI: reject targets that cannot represent the language's
 * existing binary64 float. These are representation checks, not a proof
 * of the floating-point environment or optimizer behavior. */
/* Fast-math invalidates NaN, infinity and signed-zero semantics. */
#if defined(__FAST_MATH__) || (defined(__FINITE_MATH_ONLY__) && __FINITE_MATH_ONLY__ > 0)
#error "Fastc requires nonfinite-aware floating-point compilation"
#endif
_Static_assert(CHAR_BIT == 8, "Fastc requires eight-bit bytes");
_Static_assert(sizeof(double) == 8 && FLT_RADIX == 2 &&
               DBL_MANT_DIG == 53 && DBL_MAX_EXP == 1024 &&
               DBL_MIN_EXP == -1021, "Fastc float requires binary64");

/* Native binary32 foundation; not yet exposed as a language type. */
_Static_assert(sizeof(float) == 4 && FLT_MANT_DIG == 24 &&
               FLT_MAX_EXP == 128 && FLT_MIN_EXP == -125,
               "Fastc numerical runtime requires binary32");

static inline float fc_f32_from_f64(double value) { return (float)value; }
static inline double fc_f64_from_f32(float value) { return (double)value; }

/* ---------------------------------------------------------------- types */

/* Generated structs have no implicit padding: each gap the C compiler
 * would leave is a declared `char` array, zero-length where there is no
 * gap, sized from the struct's natural twin `S` so that the offsets, size
 * and alignment stay the target's own. A byte of a value is then never
 * padding of one union member while holding data of another, which GCC's
 * scalar replacement of aggregates (SRA) would otherwise drop when it
 * copies the union through the first member (a release-build-only
 * corruption of error values; see tests/golden/union_padding.fc). */
#define FC_GAP(S, a, b) (offsetof(struct S, b) - offsetof(struct S, a) - sizeof(((struct S *)0)->a))
#define FC_TAIL(S, a) (sizeof(struct S) - offsetof(struct S, a) - sizeof(((struct S *)0)->a))

typedef enum { FC_T_INT, FC_T_FIXED, FC_T_FLOAT, FC_T_BOOL, FC_T_STR, FC_T_ARR, FC_T_REC, FC_T_SUM, FC_T_MAP, FC_T_HANDLE, FC_T_DEC } FcKind;

typedef struct FcField FcField;
typedef struct FcVariant FcVariant;

/* Describes a value's layout to the generic operations below. Generated
 * code builds these with designated initializers. */
typedef struct FcType {
    FcKind kind;
    const struct FcType *elem; /* FC_T_ARR: element type; FC_T_MAP: value type */
    const struct FcType *key;  /* FC_T_MAP: key type */
    const char *name;          /* FC_T_REC, FC_T_SUM and FC_T_HANDLE */
    usize size;                /* also FC_T_FIXED, with is_signed */
    bool is_signed;
    usize nfields;             /* FC_T_REC */
    const FcField *fields;
    usize nvariants;           /* FC_T_SUM: indexed by the tag */
    const FcVariant *variants;
    bool drop;                 /* has reference-counted parts */
    bool opaque;               /* FC_T_SUM: prints as its name alone (a function value) */
    bool secret;               /* Secret[T] or holds one: zeroize storage on release */
    bool niche;                /* FC_T_SUM for a `T?` stored as T's pointer alone: no
                                * tag, present when the pointer isn't NULL (ADR 0080) */
    void (*show)(void *buf, const void *val); /* FC_T_REC: writes the value's text into the
                                * FcBuf `buf` in place of its fields (std.uuid's `Uuid`) */
    int scale;                 /* FC_T_DEC, `size` 8 or 16: digits after the point */
} FcType;

/* Offsets are from the start of the whole value, also for a variant's fields. */
struct FcField {
    const char *name;
    usize offset;
    const FcType *type;
};

/* A variant without a name (NULL) shows only its one field: how `T?` shows
 * a present value, and how an error union shows its error. */
struct FcVariant {
    const char *name;
    usize nfields;
    const FcField *fields;
};

extern const FcType fc_t_int, fc_t_float, fc_t_bool, fc_t_str;
extern const FcType fc_t_i8, fc_t_i16, fc_t_i32, fc_t_byte, fc_t_u16, fc_t_u32, fc_t_u64;

typedef struct { i64 rc; } FcObj; /* rc < 0: immortal */

/* Only strings and maps have immortal headers. Their wrappers skip those
 * before these checks. Zero belongs to finalization, never to a live owner.
 * Check before arithmetic in both profiles. Ownership remains thread-local. */
static inline void fc_rc_retain(FcObj *h) {
    if (__builtin_expect(h->rc <= 0 || h->rc == INT64_MAX, 0))
        fc_panic(FC_LOC, "invalid reference count on retain (runtime bug)");
    h->rc++;
}

static inline bool fc_rc_release(FcObj *h) {
    if (__builtin_expect(h->rc <= 0, 0))
        fc_panic(FC_LOC, "invalid reference count on release (runtime bug)");
    return --h->rc == 0;
}

/* A string (ADR 0080, L1). Every string is this 24-byte header. A plain
 * string owns exactly len bytes, which follow the header, NUL-terminated:
 * ptr == (const char *)(s + 1). Any other string is an FcStrX, and which
 * kind a string is follows from ptr alone, so generated code and std's C,
 * which read only len and ptr, never need to know. */
typedef struct FcStr {
    FcObj h;
    usize len;
    const char *ptr;
} FcStr;

/* A string that isn't plain: a view of another string's bytes (ADR 0050),
 * a string with spare room after `push`, a literal, or a borrowed view on
 * the stack. For one with room, the bytes follow this header. Every
 * non-plain string lives in storage of this size, so reading cap and
 * owner after fc_str_plain says false is always in bounds. */
typedef struct FcStrX {
    FcStr s;
    usize cap;           /* room before the NUL; 0 for a view or a literal */
    struct FcStr *owner; /* a view's root, which keeps the bytes ptr points
                          * into; NULL for a string with room or a literal */
} FcStrX;

/* Whether s is plain: its bytes are its own, right after its header. No
 * other string's bytes can be there: for an FcStrX that address is its
 * own cap field. */
static inline bool fc_str_plain(const FcStr *s) {
    return s->ptr == (const char *)(s + 1);
}

/* The bytes s can hold before its NUL without moving. */
static inline usize fc_str_cap(const FcStr *s) {
    return fc_str_plain(s) ? s->len : ((const FcStrX *)s)->cap;
}

/* The string whose bytes a view points into; NULL when s owns its bytes. */
static inline FcStr *fc_str_owner(const FcStr *s) {
    return fc_str_plain(s) ? NULL : ((const FcStrX *)s)->owner;
}

/* A string that is never freed, around bytes it doesn't own: a literal
 * (owner NULL) or a borrowed view (owner its root). Take `.s` for the
 * FcStr. */
#define FC_STR_FIXED(n, p, own) ((FcStrX){ { { -1 }, (n), (p) }, 0, (own) })

/* An array (ADR 0080, L2). The low bits of `et_tagged` say which kind it
 * is; FcType is at least 8-byte aligned (asserted in rt.c), so they're
 * free:
 * - plain, elements inline: they follow the header in its block, which
 *   is FC_ARR_INLINE (bit 1); the block is `sizeof(FcArr) + cap * size`;
 * - plain, no inline room: `data` is a block of its own, or NULL;
 * - extended (FC_ARR_EXT, bit 0): an FcArrX, a slice or an array whose
 *   inline room it has outgrown.
 * Kinds are recorded, never inferred from addresses, so they don't depend
 * on where an allocator (the heap, a region's bump allocator) puts blocks. */
typedef struct FcArr {
    FcObj h;
    uintptr_t et_tagged; /* const FcType *, with FC_ARR_EXT and FC_ARR_INLINE */
    usize len, cap;
    void *data;
} FcArr;                 /* 40 bytes */

typedef struct FcArrX {
    FcArr a;
    usize room;          /* bytes of the header's block past the FcArr, which
                          * held the elements before they outgrew it (at least
                          * 16, the size of these two fields); 0 for a slice */
    struct FcArr *owner; /* a slice's root (ADR 0049): data points into the
                          * root's elements, which the root keeps. A slice's
                          * cap equals its len, so paths that check for room
                          * decline it; NULL for an outgrown array */
} FcArrX;                /* 56 bytes */

#define FC_ARR_EXT ((uintptr_t)1)
#define FC_ARR_INLINE ((uintptr_t)2)
#define FC_ARR_TAGS (FC_ARR_EXT | FC_ARR_INLINE)

static inline const FcType *fc_arr_et(const FcArr *a) { return (const FcType *)(a->et_tagged & ~FC_ARR_TAGS); }
static inline bool fc_arr_ext(const FcArr *a) { return (a->et_tagged & FC_ARR_EXT) != 0; }
static inline bool fc_arr_inline(const FcArr *a) { return (a->et_tagged & FC_ARR_INLINE) != 0; }
/* A slice's root, without a new reference; NULL for an array owning its elements. */
static inline FcArr *fc_arr_owner(const FcArr *a) { return fc_arr_ext(a) ? ((const FcArrX *)a)->owner : NULL; }
static inline bool fc_arr_is_slice(const FcArr *a) { return fc_arr_owner(a) != NULL; }

/* ---------------------------------------------------------------- lifecycle */

/* Per thread: a region swaps in its allocator on the thread entering it. */
extern _Thread_local FcAlloc fc_rt_al;

/* `region name { … }` (ADR 0067 O5): what the block allocates comes from
 * r until it is left, on every path out, after the block's own values
 * are released. */
static inline void fc_region_enter(FcRegion *r) { fc_rt_al = fc_region_alloc(r, fc_rt_al); }
static inline void fc_region_leave(FcRegion *r) {
    fc_rt_al = r->parent;
    fc_region_free(r);
}

void fc_rt_init_release(void);
int fc_rt_finish_release(int code);
void fc_rt_init(bool debug); /* debug: all memory goes through a leak tracker */
int  fc_rt_finish(int code); /* debug: any leak exits 70 */
/* Release and --fast builds (stack.c): a stack overflow ends the program
 * with a message and exit status 101, as a panic does; any other memory
 * fault keeps the signal's default action. Debug builds leave faults to
 * AddressSanitizer. At the start of main. */
void fc_stack_guard_init(void);
/* Called once, first, by a panic and by a stack overflow, before the
 * process ends: std.http answers the request being handled with 500
 * (ADR 0121). It must be async-signal-safe (write(2), send(2) and the
 * like). Set by the one thread running Fastc code; NULL when unset. */
extern void (*volatile fc_panic_notify)(void);
static inline void fc_panic_notify_once(void) {
    void (*notify)(void) = fc_panic_notify;
    fc_panic_notify = NULL;
    if (notify) notify();
}

/* Optional single-threaded research counters. All translation units must
 * agree on FC_OWNERSHIP_METRICS. Counts saturate rather than wrap.
 * FC_RESOURCE_METRICS includes them, and writes them with fc_heap's
 * counters as one line on stderr at a normal exit:
 *   fastc_resources {"allocations":…,"retains":…,…}
 * A panic or a signal exits without it. */
#if defined(FC_RESOURCE_METRICS) && !defined(FC_OWNERSHIP_METRICS)
#define FC_OWNERSHIP_METRICS
#endif
#ifdef FC_OWNERSHIP_METRICS
typedef struct {
    /* Releases count references released; a release of NULL, such as a
     * local's after it was moved (ADR 0067, O3), counts as a null release. */
    u64 retain_calls, release_calls, null_release_calls, array_clones, map_clones;
} FcOwnershipMetrics;
extern FcOwnershipMetrics fc_ownership_metrics;
#define FC_OWN_COUNT(field) do { if (fc_ownership_metrics.field != UINT64_MAX) fc_ownership_metrics.field++; } while (0)
#else
#define FC_OWN_COUNT(field) ((void)0)
#endif

#include "checked.h"

/* Exact-width integers (ADR 0006): the same checks as for int, per type. */
#define FC_ARITH(T, N, FMT, W)                                                                                  \
    static inline T fc_add_##N(T a, T b, const char *f, int l) {                                                \
        T r;                                                                                                    \
        if (__builtin_add_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: " FMT " + " FMT " (" #N ")", (W)a, (W)b); \
        return r;                                                                                               \
    }                                                                                                           \
    static inline T fc_sub_##N(T a, T b, const char *f, int l) {                                                \
        T r;                                                                                                    \
        if (__builtin_sub_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: " FMT " - " FMT " (" #N ")", (W)a, (W)b); \
        return r;                                                                                               \
    }                                                                                                           \
    static inline T fc_mul_##N(T a, T b, const char *f, int l) {                                                \
        T r;                                                                                                    \
        if (__builtin_mul_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: " FMT " * " FMT " (" #N ")", (W)a, (W)b); \
        return r;                                                                                               \
    }
#define FC_SIGNED(T, N, MIN)                                                                                    \
    FC_ARITH(T, N, "%lld", long long)                                                                           \
    static inline T fc_neg_##N(T a, const char *f, int l) {                                                     \
        if (a == MIN) fc_panic(f, l, "integer overflow: -(%lld) (" #N ")", (long long)a);                       \
        return (T)-a;                                                                                           \
    }                                                                                                           \
    static inline T fc_idiv_##N(T a, T b, const char *f, int l) {                                               \
        if (b == 0) fc_panic(f, l, "integer division by zero");                                                 \
        if (a == MIN && b == -1) fc_panic(f, l, "integer overflow: %lld // -1 (" #N ")", (long long)a);         \
        T q = (T)(a / b), r = (T)(a % b);                                                                       \
        if (r < 0) q = (T)(b > 0 ? q - 1 : q + 1);                                                              \
        return q;                                                                                               \
    }                                                                                                           \
    static inline T fc_mod_##N(T a, T b, const char *f, int l) {                                                \
        if (b == 0) fc_panic(f, l, "integer remainder by zero");                                                \
        if (b == -1) return 0;                                                                                  \
        T r = (T)(a % b);                                                                                       \
        if (r < 0) r = (T)(r + (b > 0 ? b : -b));                                                               \
        return r;                                                                                               \
    }
#define FC_UNSIGNED(T, N)                                                                                       \
    FC_ARITH(T, N, "%llu", unsigned long long)                                                                  \
    static inline T fc_idiv_##N(T a, T b, const char *f, int l) {                                               \
        if (b == 0) fc_panic(f, l, "integer division by zero");                                                 \
        return (T)(a / b);                                                                                      \
    }                                                                                                           \
    static inline T fc_mod_##N(T a, T b, const char *f, int l) {                                                \
        if (b == 0) fc_panic(f, l, "integer remainder by zero");                                                \
        return (T)(a % b);                                                                                      \
    }
FC_SIGNED(int8_t, i8, INT8_MIN)
FC_SIGNED(int16_t, i16, INT16_MIN)
FC_SIGNED(int32_t, i32, INT32_MIN)
FC_UNSIGNED(uint8_t, byte)
FC_UNSIGNED(uint16_t, u16)
FC_UNSIGNED(uint32_t, u32)
FC_UNSIGNED(uint64_t, u64)

/* Shifts (ADR 0011). The amount must be in 0..width; `<<` goes through the
 * unsigned type so bits shifted out are dropped, never undefined, and `>>`
 * on a negative value copies the sign bit by its definition, not C's. */
static inline unsigned fc_shamt(i64 n, unsigned w, const char *name, const char *f, int l) {
    if (n < 0 || n >= (i64)w) fc_panic(f, l, "shift by %lld is out of range for %s (0 to %u)", (long long)n, name, w - 1);
    return (unsigned)n;
}
/* A u64 amount, as the i64 fc_shamt takes. */
static inline i64 fc_shamt_u(u64 n, const char *f, int l) {
    if (n > 64u) fc_panic(f, l, "shift by %llu is out of range", (unsigned long long)n);
    return (i64)n;
}
#define FC_SHIFTS_S(T, UT, N, W)                                                                                \
    static inline T fc_shl_##N(T a, i64 n, const char *f, int l) {                                              \
        return (T)((u64)(UT)a << fc_shamt(n, W, #N, f, l));                                                     \
    }                                                                                                           \
    static inline T fc_shr_##N(T a, i64 n, const char *f, int l) {                                              \
        unsigned s = fc_shamt(n, W, #N, f, l);                                                                  \
        return a < 0 ? (T) ~(T)((T)~a >> s) : (T)(a >> s);                                                      \
    }
#define FC_SHIFTS_U(T, N, W)                                                                                    \
    static inline T fc_shl_##N(T a, i64 n, const char *f, int l) {                                              \
        return (T)((u64)a << fc_shamt(n, W, #N, f, l));                                                         \
    }                                                                                                           \
    static inline T fc_shr_##N(T a, i64 n, const char *f, int l) {                                              \
        return (T)(a >> fc_shamt(n, W, #N, f, l));                                                              \
    }
FC_SHIFTS_S(i64, u64, int, 64)
FC_SHIFTS_S(int8_t, uint8_t, i8, 8)
FC_SHIFTS_S(int16_t, uint16_t, i16, 16)
FC_SHIFTS_S(int32_t, uint32_t, i32, 32)
FC_SHIFTS_U(uint8_t, byte, 8)
FC_SHIFTS_U(uint16_t, u16, 16)
FC_SHIFTS_U(uint32_t, u32, 32)
FC_SHIFTS_U(uint64_t, u64, 64)

/* x.to(T): panics unless the value fits. A signed source is passed as
 * i64 (the _s form), an unsigned one as u64 (the _u form). */
#define FC_TO(T, N, FITS_S, FITS_U)                                                                             \
    static inline T fc_to_##N##_s(i64 v, const char *f, int l) {                                                \
        if (!(FITS_S)) fc_panic(f, l, "%lld doesn't fit in a " #N, (long long)v);                               \
        return (T)v;                                                                                            \
    }                                                                                                           \
    static inline T fc_to_##N##_u(u64 v, const char *f, int l) {                                                \
        if (!(FITS_U)) fc_panic(f, l, "%llu doesn't fit in a " #N, (unsigned long long)v);                      \
        return (T)v;                                                                                            \
    }
FC_TO(i64, int, true, v <= (u64)INT64_MAX)
FC_TO(int8_t, i8, v >= INT8_MIN && v <= INT8_MAX, v <= (u64)INT8_MAX)
FC_TO(int16_t, i16, v >= INT16_MIN && v <= INT16_MAX, v <= (u64)INT16_MAX)
FC_TO(int32_t, i32, v >= INT32_MIN && v <= INT32_MAX, v <= (u64)INT32_MAX)
FC_TO(uint8_t, byte, v >= 0 && v <= UINT8_MAX, v <= UINT8_MAX)
FC_TO(uint16_t, u16, v >= 0 && v <= UINT16_MAX, v <= UINT16_MAX)
FC_TO(uint32_t, u32, v >= 0 && v <= UINT32_MAX, v <= UINT32_MAX)
FC_TO(uint64_t, u64, v >= 0, true)

/* Float ordering panics on NaN: it is the one place a NaN silently
 * becomes a wrong answer. == stays IEEE. */
static inline void fc_nan_check(f64 a, f64 b, const char *f, int l) {
    if (isnan(a) || isnan(b)) fc_panic(f, l, "ordering comparison with NaN");
}
/* -1, 0 or 1, for ordering tuples; NaN panics as it does for `<`. */
static inline int fc_fcmp(f64 a, f64 b, const char *f, int l) {
    if (a < b) return -1;
    if (a > b) return 1;
    fc_nan_check(a, b, f, l);
    return 0;
}
/* An ordered comparison that holds can't involve NaN, so only a false
 * result needs the check. */
static inline bool fc_flt(f64 a, f64 b, const char *f, int l) { if (a < b) return true; fc_nan_check(a, b, f, l); return false; }
static inline bool fc_fle(f64 a, f64 b, const char *f, int l) { if (a <= b) return true; fc_nan_check(a, b, f, l); return false; }
static inline bool fc_fgt(f64 a, f64 b, const char *f, int l) { if (a > b) return true; fc_nan_check(a, b, f, l); return false; }
static inline bool fc_fge(f64 a, f64 b, const char *f, int l) { if (a >= b) return true; fc_nan_check(a, b, f, l); return false; }

static inline i64 fc_to_int(f64 x, const char *f, int l) {
    if (isnan(x) || x >= 9223372036854775808.0 || x < -9223372036854775808.0)
        fc_panic(f, l, "float %g does not fit in int", x);
    return (i64)x;
}

/* ---------------------------------------------------------------- strings */

FcStr *fc_str_new(const char *bytes, usize len);
void   fc_str_free(FcStr *s);
bool   fc_str_eq(const FcStr *a, const FcStr *b);
int    fc_str_cmp(const FcStr *a, const FcStr *b);
/* A `match` on many string literals (crates/emit_c/src/keyed.rs): a slot of
 * the compiler's open-addressing table of them, `region` -1 when empty. */
typedef struct { const char *ptr; usize len; i64 region; } FcStrKey;
/* The region of `s` in `slots` (`mask + 1` of them, every key within `probes`
 * of its hash's slot, none longer than `longest`), or -1. */
i64 fc_str_key_find(const FcStr *s, const FcStrKey *slots, usize mask, usize probes, usize longest);
/* The index of the last of `n` ascending interval starts at or below `x`;
 * `starts[0]` is the type's least value. */
usize fc_key_bounds_i64(i64 x, const i64 *starts, usize n);
usize fc_key_bounds_u64(u64 x, const u64 *starts, usize n);
i64    fc_str_count(const FcStr *s); /* characters (UTF-8 code points) */
static inline i64 fc_str_byte_count(const FcStr *s) {
    return (i64)s->len;
}
/* The string methods of ADR 0010 (str.c). A method that takes the source
 * location can panic; one that returns bool fills *out when it is true. */
FcStr *fc_str_slice(const FcStr *s, i64 a, i64 b, const char *f, int l);
/* Compiler-internal read-only view. It must not escape its source lifetime or
 * be mutated. Only verified literal classifiers may receive its address. */
FcStrX fc_str_slice_view(const FcStr *s, i64 a, i64 b, const char *f, int l);
FcStr *fc_str_slice_from(const FcStr *s, i64 a, const char *f, int l);
void   fc_str_push(FcStr **slot, const FcStr *x); /* in place when *slot is unshared and has room */
FcStr *fc_str_repeat(const FcStr *s, i64 k, const char *f, int l);
FcStr *fc_str_join(const FcArr *parts, const FcStr *sep);
FcStr *fc_str_replace(const FcStr *s, const FcStr *old, const FcStr *new, const char *f, int l);
FcStr *fc_str_lower(const FcStr *s);
FcStr *fc_str_upper(const FcStr *s);
FcStr *fc_str_ascii_lower(const FcStr *s);
FcStr *fc_str_ascii_upper(const FcStr *s);
FcStr *fc_str_trim(const FcStr *s);
FcStr *fc_str_trim_start(const FcStr *s);
FcStr *fc_str_trim_end(const FcStr *s);
bool   fc_str_find_from(const FcStr *s, const FcStr *x, i64 at, i64 *out, const char *f, int l);
bool   fc_str_find_last(const FcStr *s, const FcStr *x, i64 *out);
bool   fc_str_contains(const FcStr *s, const FcStr *x);
bool   fc_str_starts_with(const FcStr *s, const FcStr *p);
bool   fc_str_ends_with(const FcStr *s, const FcStr *p);
bool   fc_str_strip_prefix(const FcStr *s, const FcStr *p, FcStr **out);
bool   fc_str_strip_suffix(const FcStr *s, const FcStr *p, FcStr **out);
bool   fc_str_split_once(const FcStr *s, const FcStr *sep, FcStr **a, FcStr **b, const char *f, int l);
/* The pieces of s one at a time: each call puts the next one in *piece,
 * releasing the one before, and returns false at the end. *at starts at 0. */
bool   fc_str_next_split(const FcStr *s, const FcStr *sep, usize *at, FcStr **piece, const char *f, int l);
bool   fc_str_next_lines(const FcStr *s, usize *at, FcStr **piece);
bool   fc_str_next_words(const FcStr *s, usize *at, FcStr **piece);
bool   fc_str_next_chars(const FcStr *s, usize *at, FcStr **piece);
FcArr *fc_str_split(const FcStr *s, const FcStr *sep, const char *f, int l);
FcArr *fc_str_lines(const FcStr *s);
FcArr *fc_str_words(const FcStr *s);
FcArr *fc_str_chars(const FcStr *s);
FcArr *fc_str_bytes(const FcStr *s);

/* C interop (ADR 0042). A handle owns one C resource: a pointer or an
 * integer such as a file descriptor. close calls the C destructor once,
 * when the last reference goes. */
typedef struct FcHandle {
    FcObj h;
    const char *name; /* the fastc type's name, for printing */
    void (*close)(struct FcHandle *);
    union { void *p; i64 i; } v;
} FcHandle;
FcHandle *fc_handle_new(const char *name, void (*close)(FcHandle *));
void fc_handle_free(FcHandle *h);
static inline FcHandle *fc_handle_retain(FcHandle *h) {
    FC_OWN_COUNT(retain_calls);
    fc_rc_retain(&h->h);
    return h;
}
static inline void fc_handle_release(FcHandle *h) {
    if (!h) { FC_OWN_COUNT(null_release_calls); return; }
    FC_OWN_COUNT(release_calls);
    if (fc_rc_release(&h->h)) fc_handle_free(h);
}

/* A string borrowed for a C call: NUL-terminated,
 * and copied only when s isn't. A NUL inside s panics, since C would stop
 * reading there. Pair every fc_cstr_borrow with fc_cstr_done after the
 * call. fc_cstr_bytes copies a string C returned; NULL panics. */
const char *fc_cstr_borrow(const FcStr *s, const char *f, int l);
void fc_cstr_done(const FcStr *s, const char *p);
FcArr *fc_cstr_bytes(const char *p, const char *f, int l);
bool   fc_str_to_float(const FcStr *s, f64 *out);
/* The offset of the first byte that doesn't start a valid UTF-8
 * character, or -1 if all of p is valid. */
i64    fc_utf8_invalid_at(const unsigned char *p, usize n);
static inline uint8_t fc_str_byte_at(const FcStr *s, i64 i, const char *f, int l) {
    if (__builtin_expect(i < 0 || (u64)i >= s->len, 0))
        fc_panic(f, l, "byte index %lld is out of range for a string of %zu bytes", (long long)i, s->len);
    return (uint8_t)s->ptr[i];
}
/* The offset of the first byte from `at` that a JSON string must escape
 * (`"`, a backslash or a control character below 0x20), or the length
 * when there is none. 16 bytes at a time with SSE2 or NEON. */
i64    fc_str_json_plain_end(const FcStr *s, i64 at, const char *f, int l);
/* Whether bytes `start..end` of `s` are exactly `key`; false for a range
 * outside `s`. std.json's decoders compare each member's key in place. */
static inline bool fc_str_json_key_is(const FcStr *s, i64 start, i64 end, const FcStr *key) {
    if (start < 0 || end < start || (u64)end > s->len) return false;
    usize n = (usize)(end - start);
    return n == key->len && (n == 0 || memcmp(s->ptr + start, key->ptr, n) == 0);
}
/* A whole decimal int, optionally signed; false if it isn't one or doesn't fit. */
static inline bool fc_str_to_int(const FcStr *s, i64 *out) {
    usize i = 0;
    bool neg = false;
    if (i < s->len && (s->ptr[i] == '-' || s->ptr[i] == '+')) neg = s->ptr[i++] == '-';
    if (i == s->len) return false;
    i64 v = 0;
    /* 18 digits can't overflow, so they need no check per digit. */
    if (s->len - i <= 18) {
        for (; i < s->len; i++) {
            unsigned d = (unsigned char)s->ptr[i] - '0';
            if (d > 9) return false;
            v = v * 10 + (i64)d;
        }
        *out = neg ? -v : v;
        return true;
    }
    for (; i < s->len; i++) {
        char c = s->ptr[i];
        if (c < '0' || c > '9') return false;
        /* Accumulate negatively so INT64_MIN fits. */
        if (__builtin_mul_overflow(v, 10, &v) || __builtin_sub_overflow(v, c - '0', &v)) return false;
    }
    if (!neg && __builtin_sub_overflow((i64)0, v, &v)) return false;
    *out = v;
    return true;
}

static inline FcStr *fc_str_retain(FcStr *s) {
    FC_OWN_COUNT(retain_calls);
    if (s->h.rc >= 0) fc_rc_retain(&s->h);
    return s;
}
static inline void fc_str_release(FcStr *s) {
    if (!s) { FC_OWN_COUNT(null_release_calls); return; }
    FC_OWN_COUNT(release_calls);
    if (s->h.rc >= 0 && fc_rc_release(&s->h)) fc_str_free(s);
}

/* ---------------------------------------------------------------- arrays */

FcArr *fc_arr_new(const FcType *et, usize cap);
void   fc_arr_free(FcArr *a);
void   fc_arr_unique_slow(FcArr **slot);
#ifdef FC_DEBUG
/* Debug builds register each array a loop reads without a snapshot (ADR
 * 0067, O2) for the loop's duration. Freeing a registered array, or
 * changing one in place, means an ownership fact was wrong: it panics
 * there, before the array is reused or read. */
typedef struct FcBorrow { const FcArr *a; struct FcBorrow *outer; } FcBorrow;
void fc_borrow_begin(FcBorrow *b, const FcArr *a);
void fc_borrow_end(FcBorrow *b);
bool fc_borrowed(const FcArr *a);
__attribute__((noreturn, cold)) void fc_borrow_violated(const FcArr *a, const char *what);
#define FC_BORROWED(a) fc_borrowed(a)
#define FC_BORROW_CHECK(a, what) do { if (fc_borrowed(a)) fc_borrow_violated(a, what); } while (0)
#else
#define FC_BORROWED(a) false
#define FC_BORROW_CHECK(a, what) ((void)0)
#endif
static inline void fc_arr_unique(FcArr **slot) {       /* copy-on-write */
    if ((*slot)->h.rc != 1 || fc_arr_is_slice(*slot)) fc_arr_unique_slow(slot);
    else FC_BORROW_CHECK(*slot, "changed in place");
}
__attribute__((noreturn, cold)) void fc_bounds_panic(const FcArr *a, i64 index, const char *f, int l);
/* Resolves a (possibly from-end) index to a checked position. */
static inline usize fc_idx(const FcArr *a, i64 index, bool from_end, const char *f, int l) {
    i64 i = from_end ? (i64)a->len + index : index;
    if (__builtin_expect(i < 0 || (u64)i >= a->len, 0)) fc_bounds_panic(a, index, f, l);
    return (usize)i;
}
void   fc_arr_push(FcArr **slot, const void *owned_elem);

/* Owned blocks (ADR 0067 O6): `len` elements at `ptr`, zeroed, with no
 * header and no count. The checker proves each is freed exactly once. */
typedef struct { void *ptr; usize len; } FcBlock;
FcBlock fc_block_alloc(usize elem_size, i64 n, const char *f, int l);
void    fc_block_free(FcBlock b, usize elem_size, const char *f, int l);
FcArr  *fc_block_to_array(const FcType *et, FcBlock b);
/* Internal scheduler context: the scratch buffers have one owner. A
 * zero-initialized state is empty; exchange moves ownership in both
 * directions without changing the decoder's hot path. Never copy a live
 * state, and dispose only a detached, empty stack. */
typedef struct FcScratchFrame FcScratchFrame;
typedef struct {
    char *base;
    usize used, cap;
    FcScratchFrame *frames;
    usize depth, room;
} FcScratchState;
void fc_scratch_exchange(FcScratchState *state);
void fc_scratch_dispose(FcScratchState *state);

/* The JSON decoder's scratch stack (ADR 0080, L3). */
usize  fc_scratch_mark(void);                                  /* opens an array */
void   fc_scratch_push(const FcType *et, const void *elem);     /* moves the element in */
FcArr *fc_scratch_take(const FcType *et, usize mark);          /* closes it: exact size */
usize  fc_scratch_depth(void);                                 /* the arrays open */
void   fc_scratch_unwind(usize depth);                         /* closes and releases those above depth */
_Noreturn void fc_block_bounds_panic(FcBlock b, i64 index, const char *f, int l);
static inline usize fc_block_idx(FcBlock b, i64 index, bool from_end, const char *f, int l) {
    i64 i = from_end ? (i64)b.len + index : index;
    if (__builtin_expect(i < 0 || (u64)i >= b.len, 0)) fc_block_bounds_panic(b, index, f, l);
    return (usize)i;
}

/* Byte order (ADR 0069): `n` bytes of a `[byte]` or `Block[byte]` from
 * `at`, or a panic naming the first byte out of range; values loaded and
 * stored in a chosen order, whatever the host's. */
_Noreturn void fc_bytes_panic(usize count, i64 at, const char *f, int l);
static inline uint8_t *fc_bytes_at(const FcArr *a, i64 at, i64 n, const char *f, int l) {
    if (__builtin_expect(at < 0 || (u64)at > a->len || (u64)n > a->len - (u64)at, 0)) fc_bytes_panic(a->len, at, f, l);
    return (uint8_t *)a->data + at;
}
static inline uint8_t *fc_block_bytes_at(FcBlock b, i64 at, i64 n, const char *f, int l) {
    if (__builtin_expect(at < 0 || (u64)at > b.len || (u64)n > b.len - (u64)at, 0)) fc_bytes_panic(b.len, at, f, l);
    return (uint8_t *)b.ptr + at;
}
uint8_t *fc_arr_push_bytes(FcArr **slot, usize n); /* n zero bytes appended */
#if __BYTE_ORDER__ == __ORDER_LITTLE_ENDIAN__
#define FC_ORDER_LE(bits, v) (v)
#define FC_ORDER_BE(bits, v) __builtin_bswap##bits(v)
#else
#define FC_ORDER_LE(bits, v) __builtin_bswap##bits(v)
#define FC_ORDER_BE(bits, v) (v)
#endif
#define FC_BYTE_ORDER(order, bits) \
    static inline uint##bits##_t fc_load_##order##bits(const uint8_t *p) { \
        uint##bits##_t v; memcpy(&v, p, sizeof v); return FC_ORDER_##order(bits, v); } \
    static inline void fc_store_##order##bits(uint8_t *p, uint##bits##_t v) { \
        v = FC_ORDER_##order(bits, v); memcpy(p, &v, sizeof v); }
FC_BYTE_ORDER(LE, 16) FC_BYTE_ORDER(LE, 32) FC_BYTE_ORDER(LE, 64)
FC_BYTE_ORDER(BE, 16) FC_BYTE_ORDER(BE, 32) FC_BYTE_ORDER(BE, 64)
static inline u64 fc_f64_bits(double d) { u64 u; memcpy(&u, &d, sizeof u); return u; }
static inline double fc_f64_from_bits(u64 u) { double d; memcpy(&d, &u, sizeof d); return d; }
bool   fc_periodic_dot(i64 n, i64 p, i64 q, i64 *total);
bool   fc_pair_distance(const FcArr *a, i64 n, i64 lo, i64 hi, i64 *total);
void   fc_arr_reserve_range(FcArr **slot, i64 start, i64 end, bool inclusive);
void   fc_arr_append_false(FcArr **slot, i64 start, i64 end, bool inclusive);
/* Push with an inline fast path when the array is unshared and has room. */
/* The value is computed first, before the array is read, so an operand that
 * reads the same array (`xs.push(xs.sum())`) sees it as it was. */
#define FC_ARR_PUSH(slot, T, v) do { \
    T fc_t_ = (v); \
    FcArr *fc_a_ = *(slot); \
    if (fc_a_->h.rc == 1 && fc_a_->len < fc_a_->cap && !FC_BORROWED(fc_a_)) { ((T *)fc_a_->data)[fc_a_->len] = fc_t_; fc_a_->len++; } \
    else fc_arr_push((slot), &fc_t_); \
} while (0)
void   fc_arr_pop(FcArr **slot, void *out, const char *f, int l);
/* Keeps the first n elements, releasing the rest; panics when n < 0. */
void   fc_arr_truncate(FcArr **slot, i64 n, const char *f, int l);
bool   fc_arr_eq(const FcArr *a, const FcArr *b);
FcArr *fc_arr_take(const FcArr *a, i64 n, const char *f, int l); /* the first n, or all if fewer */
FcArr *fc_arr_flatten(const FcArr *a, const FcType *et, const char *f, int l); /* [[T]]'s elements as one [T] of `et` */
/* a[lo..hi] (ADR 0049): a view sharing a's elements from 64 bytes, a copy
 * below. Panics unless 0 <= lo <= hi <= count. */
FcArr *fc_arr_slice(FcArr *a, i64 lo, i64 hi, const char *f, int l);
FcArr *fc_arr_slice_from(FcArr *a, i64 lo, const char *f, int l); /* a[lo..] */
/* Adds xs's elements to *slot, in place when it is unshared and owns its
 * elements. */
void   fc_arr_append(FcArr **slot, const FcArr *xs);
FcArr *fc_arr_repeat(const FcArr *a, i64 n, const char *f, int l); /* a's elements n times over */
i64    fc_arr_sum_int(const FcArr *a, const char *f, int l);
f64    fc_arr_sum_float(const FcArr *a);
/* `xs.sort_by(key)`: a sorted copy of a, ordered by keys[i] for a's
 * element i and stable among equal keys. */
typedef int (*FcKeyCmp)(const void *keys, usize a, usize b, const char *f, int l);
FcArr *fc_arr_sort_by(const FcArr *a, const FcArr *keys, FcKeyCmp cmp, const char *f, int l);
/* `xs.sort()` and `xs.sort(lo..hi)` (ADR 0110): checks lo..hi against the
 * count once (whole = the whole array), makes *slot unshared and gives
 * where element lo starts, with *n the count to sort; NULL when fewer than
 * two elements are in range, as nothing then moves. */
void *fc_arr_sort_span(FcArr **slot, i64 lo, i64 hi, bool whole, usize *n, const char *f, int l);
/* An in-place introsort of n elements of C type T, `LESS(x, y)` being the
 * language's `<` for them (f and l in scope, for a NaN's panic):
 * quicksort with a median-of-three pivot, heapsort past 2*log2(n) levels,
 * insertion sort for 16 or fewer. Not stable; O(n log n) always, and
 * recursion only into the smaller side, so at most log2(n) deep. Elements
 * are moved, never copied or dropped: the array owns the same values. */
#define FC_SORT_SWAP(T, x, y) do { T fc_t_ = (x); (x) = (y); (y) = fc_t_; } while (0)
#define FC_SORT_DEFINE(name, T, LESS) \
static void name##_ins(T *a, usize n, const char *f, int l) { \
    (void)f; (void)l; \
    for (usize i = 1; i < n; i++) { \
        T x = a[i]; usize j = i; \
        while (j > 0 && LESS(x, a[j - 1])) { a[j] = a[j - 1]; j--; } \
        a[j] = x; \
    } \
} \
static void name##_sift(T *a, usize i, usize n, const char *f, int l) { \
    (void)f; (void)l; \
    for (;;) { \
        usize c = 2 * i + 1; \
        if (c >= n) return; \
        if (c + 1 < n && LESS(a[c], a[c + 1])) c++; \
        if (!LESS(a[i], a[c])) return; \
        FC_SORT_SWAP(T, a[i], a[c]); i = c; \
    } \
} \
static void name##_intro(T *a, usize n, int depth, const char *f, int l) { \
    while (n > 16) { \
        if (depth-- == 0) { \
            for (usize i = n / 2; i-- > 0;) name##_sift(a, i, n, f, l); \
            for (usize e = n - 1; e > 0; e--) { FC_SORT_SWAP(T, a[0], a[e]); name##_sift(a, 0, e, f, l); } \
            return; \
        } \
        usize m = n / 2; \
        if (LESS(a[m], a[0])) FC_SORT_SWAP(T, a[m], a[0]); \
        if (LESS(a[n - 1], a[m])) { FC_SORT_SWAP(T, a[n - 1], a[m]); if (LESS(a[m], a[0])) FC_SORT_SWAP(T, a[m], a[0]); } \
        T p = a[m]; \
        usize i = 0, j = n - 1; \
        for (;;) { /* Hoare: a[0] <= p <= a[n-1] stop both scans */ \
            while (LESS(a[i], p)) i++; \
            while (LESS(p, a[j])) j--; \
            if (i >= j) break; \
            FC_SORT_SWAP(T, a[i], a[j]); i++; j--; \
        } \
        usize left = j + 1; /* [0, left) <= p <= [left, n), both non-empty */ \
        if (left < n - left) { name##_intro(a, left, depth, f, l); a += left; n -= left; } \
        else { name##_intro(a + left, n - left, depth, f, l); n = left; } \
    } \
    name##_ins(a, n, f, l); \
} \
static __attribute__((unused)) void name(T *a, usize n, const char *f, int l) { \
    int depth = 0; \
    for (usize k = n; k > 1; k >>= 1) depth += 2; \
    name##_intro(a, n, depth, f, l); \
}

static inline FcArr *fc_arr_retain(FcArr *a) {
    FC_OWN_COUNT(retain_calls);
    fc_rc_retain(&a->h);
    return a;
}
static inline void fc_arr_release(FcArr *a) {
    if (!a) { FC_OWN_COUNT(null_release_calls); return; }
    FC_OWN_COUNT(release_calls);
    if (fc_rc_release(&a->h)) fc_arr_free(a);
}

/* ---------------------------------------------------------------- maps */

/* Entries in insertion order plus an open-addressing index (map.c).
 * 64 bytes on 64-bit targets (ADR 0098): a map holds at most 2^32 - 2
 * entries, so the counts are 4 bytes; the key's and value's own sizes
 * are voff and esize less their padding to 8 bytes, kept in pads. */
typedef struct {
    FcObj h;
    const FcType *kt, *vt;
    char *entries;
    uint32_t *index;     /* 1 << ibits slots: entry position + 1, or 0 */
    uint32_t len;        /* live entries */
    uint32_t used, cap;  /* entries written (live or dead), and room */
    uint32_t esize, voff;/* an entry's size, and where its value starts */
    uint8_t kdrop, vdrop;/* whether keys and values hold references */
    uint8_t ibits;       /* log2 of the index's slots; 0: no index */
    uint8_t pads;        /* the key's padding to 8 bytes, and the value's << 4 */
} FcMap;
_Static_assert(sizeof(FcMap) <= 8 + 5 * sizeof(void *) + 24, "FcMap grew");
_Static_assert(sizeof(void *) != 8 || sizeof(FcMap) == 64, "FcMap is 64 bytes on 64-bit targets");

FcMap *fc_map_new(const FcType *kt, const FcType *vt);
void   fc_map_free(FcMap *m);
void   fc_map_unique_slow(FcMap **slot);
static inline void fc_map_unique(FcMap **slot) {
    if ((*slot)->h.rc != 1) fc_map_unique_slow(slot);
}
static inline FcMap *fc_map_retain(FcMap *m) {
    FC_OWN_COUNT(retain_calls);
    if (m->h.rc >= 0) fc_rc_retain(&m->h);
    return m;
}
static inline void fc_map_release(FcMap *m) {
    if (!m) { FC_OWN_COUNT(null_release_calls); return; }
    FC_OWN_COUNT(release_calls);
    if (m->h.rc >= 0 && fc_rc_release(&m->h)) fc_map_free(m);
}
/* `{}` (ADR 0098): one immortal empty map per map type, a static the
 * compiler emits. Only its descriptors are set: an empty map's
 * operations read nothing else, and the first change copies it into a
 * map of its own (fc_map_unique). */
#define FC_MAP_EMPTY(k, v) { .h = { -1 }, .kt = (k), .vt = (v) }

/* Moves (ADR 0067, O3): a local's count goes to its destination and the
 * local is cleared, so its release at the end of its scope does nothing.
 * Debug builds flag each moved local and check the flag on every read. */
/* One step of Neumaier compensated summation: fc_arr_sum_float and a fused
 * float sum (ADR 0067, RI1) share it, so both give the same bits. */
static inline void fc_sum_float_step(f64 *s, f64 *c, f64 x) {
    f64 t = *s + x;
    if (fabs(*s) >= fabs(x)) *c += (*s - t) + x;
    else *c += (x - t) + *s;
    *s = t;
}
/* Its result. Once the sum is infinite or NaN, the correction is NaN and
 * says nothing: the sum alone is the answer, as adding in order gives. */
static inline f64 fc_sum_float_end(f64 s, f64 c) { return isfinite(s) ? s + c : s; }
static inline FcStr *fc_str_moved(FcStr **v) { FcStr *p = *v; *v = NULL; return p; }
static inline FcArr *fc_arr_moved(FcArr **v) { FcArr *p = *v; *v = NULL; return p; }
static inline FcMap *fc_map_moved(FcMap **v) { FcMap *p = *v; *v = NULL; return p; }
#ifdef FC_DEBUG
__attribute__((noreturn, cold)) void fc_moved_violated(const char *name);
#define FC_LIVE(var, moved, name) (*((moved) ? (fc_moved_violated(name), &(var)) : &(var)))
#define FC_MOVE(take, var, moved, name) ((moved) ? (fc_moved_violated(name), take(&(var))) : ((moved) = true, take(&(var))))
#else
#define FC_LIVE(var, moved, name) (var)
#define FC_MOVE(take, var, moved, name) take(&(var))
#endif
/* Keys are borrowed: the map retains its own copy when it inserts one. */
const void *fc_map_find(const FcMap *m, const void *key); /* the value, or NULL */
const void *fc_map_get_or_panic(const FcMap *m, const void *key, const char *f, int l);
void  *fc_map_at(FcMap **slot, const void *key, const char *f, int l); /* m[k] as a place */
void   fc_map_set(FcMap **slot, const void *key, const void *owned_value, const char *f, int l);
/* Owns the key as well as the value (ADR 0067, O3): a new key is stored
 * as it is; for a key already present the map keeps its own and releases
 * the one handed over. */
void   fc_map_set_owned_key(FcMap **slot, const void *owned_key, const void *owned_value, const char *f, int l);
/* Only for maps whose value descriptor is int. */
void   fc_map_accumulate_int(FcMap **slot, const void *key, i64 fallback, i64 delta, const char *f, int l);
bool   fc_map_get(const FcMap *m, const void *key, void *out);       /* out: an owned copy */
bool   fc_map_contains(const FcMap *m, const void *key);
bool   fc_map_remove(FcMap **slot, const void *key, void *out);      /* out: the owned value */
/* Walks live entries from *i; returns one (key at +8, value at +voff) or NULL. */
const char *fc_map_next(const FcMap *m, usize *i);
FcArr *fc_map_keys(const FcMap *m);
FcArr *fc_map_values(const FcMap *m);
FcArr *fc_map_pairs(const FcMap *m, const FcType *pair);
bool   fc_map_eq(const FcMap *a, const FcMap *b);

/* Generic operations on a value stored at `slot`. */
void  fc_val_retain(const FcType *t, const void *slot);
void  fc_val_release(const FcType *t, const void *slot);
/* `.copy()` (ADR 0067 O5): writes into dst a value equal to src that
 * shares no storage with it, allocated from al. */
void  fc_val_copy(const FcType *t, void *dst, const void *src, FcAlloc al);
/* The same, from the current allocator. */
void  fc_val_copy_here(const FcType *t, void *dst, const void *src);
FcMap *fc_map_copy(const FcMap *m);
bool  fc_val_eq(const FcType *t, const void *a, const void *b);
bool  fc_type_drops(const FcType *t);
usize fc_type_size(const FcType *t);
/* The fields a record or sum value holds: a record's own, or those of the
 * sum's current variant (named in *name). */
const FcField *fc_fields_of(const FcType *t, const void *slot, usize *n, const char **name);
/* Which variant the sum at `slot` holds. */
static inline uint32_t fc_sum_tag(const FcType *t, const void *slot) {
    uint32_t tag;
    if (t->niche) {
        void *p;
        memcpy(&p, slot, sizeof p);
        tag = p != NULL;
    } else {
        memcpy(&tag, slot, sizeof tag);
    }
    if (__builtin_expect(tag >= t->nvariants, 0))
        fc_panic(FC_LOC, "invalid variant tag (runtime bug)");
    return tag;
}
/* A present value of a `T?` stored as T's pointer alone: never NULL, which
 * would read as none. Debug builds check it. */
static inline void *fc_some_ptr(void *p, const char *f, int l) {
#ifdef FC_DEBUG
    if (!p) fc_panic(f, l, "a present optional holds NULL (this is a compiler bug)");
#else
    (void)f, (void)l;
#endif
    return p;
}
/* A call through a function value (ADR 0008) reaching a tag the lowering
 * never makes: the default of a dispatch switch naming every function, and
 * of an entry's match on its own function. Debug builds say where; release
 * builds trap, which keeps one compare and branch before the jump table. */
#define FC_FN_TAG_INVALID(...) FC_FN_TAG_INVALID_(__VA_ARGS__) /* expands FC_LOC */
#ifdef FC_DEBUG
#define FC_FN_TAG_INVALID_(f, l, tag) \
    fc_panic(f, l, "invalid function value tag %u in %s (this is a compiler bug)", (unsigned)(tag), __func__)
#else
#define FC_FN_TAG_INVALID_(f, l, tag) __builtin_trap()
#endif
/* Debug builds: a function value holding its entry holds the entry of its
 * tag's function, never another's and never NULL. `entries` is the
 * dispatch's table of them, by tag. */
static inline void fc_fn_entry_check(uint32_t tag, void (*call)(void), void (*const *entries)(void),
                                     uint32_t n, const char *fn, const char *f, int l) {
    if (tag >= n)
        fc_panic(f, l, "invalid function value tag %u in %s (this is a compiler bug)", (unsigned)tag, fn);
    if (call == NULL)
        fc_panic(f, l, "function value with tag %u has no entry in %s (this is a compiler bug)", (unsigned)tag, fn);
    if (call != entries[tag])
        fc_panic(f, l, "function value entry does not match its tag %u in %s (this is a compiler bug)", (unsigned)tag, fn);
}
/* The entry of a function type's zero value, which is never called. */
#define FC_FN_ZERO_CALLED(f, l) \
    fc_panic(f, l, "the zero value of a function type was called in %s (this is a compiler bug)", __func__)

/* ---------------------------------------------------------------- formatting */

typedef struct {
    char align;   /* 0, '<', '>', '^', or '0': zeros after any sign (numbers) */
    int width;    /* -1 = none */
    int prec;     /* -1 = none */
} FcSpec;

/* A growable byte buffer for building strings: `FcBuf b = {0};`. Short
 * text stays in `small`, so building one allocates only the result. An
 * FcBuf is never copied: ptr may point into it. A `fixed` one writes into
 * memory its owner gave it and never grows: text past `cap` is dropped
 * and `cut` set (std.log's buffer, ADR 0063). A heap buffer's block is
 * laid out as a string's, so fc_buf_finish makes it the string without
 * copying (fmt.c). */
typedef struct {
    char *ptr;
    usize len, cap;
    bool fixed, cut;
    char small[48];
} FcBuf;

/* Appends n bytes. Text that fits in the room left is copied inline (with
 * a constant n, a few moves); growing, a fixed buffer filling up and size
 * overflow go to fc_buf_add_slow. len <= cap always holds, so the
 * subtraction can't wrap. */
void   fc_buf_add_slow(FcBuf *b, const char *s, usize n);
static inline void fc_buf_add(FcBuf *b, const char *s, usize n) {
    if (b->ptr && n <= b->cap - b->len) {
        memcpy(b->ptr + b->len, s, n);
        b->len += n;
        return;
    }
    fc_buf_add_slow(b, s, n);
}
void   fc_buf_int(FcBuf *b, i64 v); /* `{v}` for an int, without a spec */
/* Exact decimals (ADR 0086, dec.c): units of 10^-scale. `fc_dec` is how a
 * decimal of 19 to 38 digits is stored: 8-byte alignment is what every
 * container gives. */
typedef fc_i128 fc_dec __attribute__((aligned(8)));
typedef enum { FC_HALF_EVEN, FC_HALF_UP, FC_HALF_DOWN, FC_UP, FC_DOWN, FC_CEILING, FC_FLOOR } FcRounding;
#define FC_DEC(hi, lo) ((fc_i128)(((unsigned __int128)(hi) << 64) | (lo)))
enum { FC_DEC_TEXT = 48 }; /* 39 digits, a sign and a point fit */
usize  fc_dec_text(char *out, fc_i128 x, int scale);
fc_i128 fc_dec_round(fc_i128 x, int drop, int mode);
bool   fc_dec_div(fc_i128 a, fc_i128 b, int e, int mode, fc_i128 *out);
fc_i128 fc_dec_quotient(fc_i128 a, fc_i128 b, int e, int mode, const char *f, int l);
bool   fc_dec_fit(fc_i128 x, int from, int digits, int scale, fc_i128 *out);
fc_i128 fc_dec_fitted(fc_i128 x, int from, int digits, int scale, const char *f, int l);
bool   fc_dec_read(const FcStr *s, int digits, int scale, fc_i128 *out);
double fc_dec_to_float(fc_i128 x, int scale);
fc_i128 fc_dec_sum(const FcArr *a, int digits, int scale, const char *f, int l);
/* Appends val (of type t), laid out by spec (NULL for none). */
void   fc_fmt(FcBuf *b, const FcType *t, const void *val, const FcSpec *spec);
void   fc_fmt_repr(FcBuf *b, const FcType *t, const void *val); /* strings quoted */
FcStr *fc_buf_finish(FcBuf *b);  /* consumes b */
void   fc_buf_drop(FcBuf *b);

/* ---------------------------------------------------------------- output */

/* `print` and `eprint` (ADR 0081, out.c): fd 1 or 2. stdout is buffered
 * by where it leads; fc_out_sync writes its pending lines, and is called
 * before every call into C. */
extern usize fc_out_pending;
void   fc_out_init(void);   /* at the start of main */
void   fc_out_flush(void);
void   fc_out_flush_signal(void); /* from a fault handler: write(2) only */
static inline void fc_out_sync(void) { if (fc_out_pending) fc_out_flush(); }
void   fc_out_line(FcBuf *b, int fd);   /* b and a newline; consumes b */
void   fc_out_int_line(i64 v, int fd);  /* `print(n)` for an int */
void   fc_out_text_line(const char *p, usize n, int fd); /* n bytes and a newline */
usize  fc_fmt_u64(char out[20], u64 v); /* decimal digits, no NUL */
usize  fc_fmt_i64(char out[21], i64 v);

/* ---------------------------------------------------------------- errors */

/* The error-return trace: where an error was returned, then each `?` that
 * passed it up. Written only when something fails, so the success path
 * costs nothing. */
#define FC_TRACE_MAX 32
typedef struct { const char *file; int line; } FcFrame;
extern _Thread_local FcFrame fc_trace[FC_TRACE_MAX];
extern _Thread_local usize fc_trace_len; /* may exceed FC_TRACE_MAX: frames past it are counted, not kept */
static inline void fc_trace_push(const char *file, int line) {
    if (fc_trace_len < FC_TRACE_MAX) fc_trace[fc_trace_len] = (FcFrame){ file, line };
    fc_trace_len++;
}
static inline void fc_trace_start(const char *file, int line) {
    fc_trace_len = 0;
    fc_trace_push(file, line);
}
/* An error reached the end of `main`: print it and the trace, exit 1. */
_Noreturn void fc_trace_fail(const FcType *t, const void *err);

/* ---------------------------------------------------------------- secrets */

/* Recursively marks all non-immortal heap allocations owned by val (of type t)
 * so resizing, copying, region exit, and freeing securely zeroize them. */
void fc_secret_mark(const void *val, const FcType *t);
bool fc_secret_str_is_tracked(const FcStr *s);
void fc_secret_track_str(const FcStr *s);
bool fc_secret_arr_is_tracked(const FcArr *a);
void fc_secret_track_arr(const FcArr *a);

#endif
