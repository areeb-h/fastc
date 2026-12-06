/*
 * fastc/rt.h — the runtime that compiled fastc programs link against.
 *
 * Values:
 *   int    -> int64_t          float -> double        bool -> bool
 *   str    -> FcStr *          [T]   -> FcArr *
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

#include <math.h>
#include <stdio.h>
#include <string.h>

/* ---------------------------------------------------------------- types */

typedef enum { FC_T_INT, FC_T_FLOAT, FC_T_BOOL, FC_T_STR, FC_T_ARR, FC_T_REC, FC_T_SUM } FcKind;

typedef struct FcField FcField;
typedef struct FcVariant FcVariant;

/* Describes a value's layout to the generic operations below. Generated
 * code builds these with designated initializers. */
typedef struct FcType {
    FcKind kind;
    const struct FcType *elem; /* FC_T_ARR: element type */
    const char *name;          /* FC_T_REC and FC_T_SUM: */
    usize size;
    usize nfields;             /* FC_T_REC */
    const FcField *fields;
    usize nvariants;           /* FC_T_SUM: indexed by the tag */
    const FcVariant *variants;
    bool drop;                 /* has reference-counted parts */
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

typedef struct { i64 rc; } FcObj; /* rc < 0: immortal */

typedef struct {
    FcObj h;
    usize len;
    const char *ptr; /* heap strings: bytes follow this header, NUL-terminated */
} FcStr;

typedef struct {
    FcObj h;
    const FcType *et;
    usize len, cap;
    void *data;
} FcArr;

/* ---------------------------------------------------------------- lifecycle */

extern FcAlloc fc_rt_al;

void fc_rt_init(bool debug); /* debug: all memory goes through a leak tracker */
int  fc_rt_finish(int code); /* debug: any leak exits 70 */

/* ---------------------------------------------------------------- checked math */

static inline i64 fc_add(i64 a, i64 b, const char *f, int l) {
    i64 r;
    if (__builtin_add_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld + %lld", (long long)a, (long long)b);
    return r;
}
static inline i64 fc_sub(i64 a, i64 b, const char *f, int l) {
    i64 r;
    if (__builtin_sub_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld - %lld", (long long)a, (long long)b);
    return r;
}
static inline i64 fc_mul(i64 a, i64 b, const char *f, int l) {
    i64 r;
    if (__builtin_mul_overflow(a, b, &r)) fc_panic(f, l, "integer overflow: %lld * %lld", (long long)a, (long long)b);
    return r;
}
static inline i64 fc_neg(i64 a, const char *f, int l) {
    if (a == INT64_MIN) fc_panic(f, l, "integer overflow: -(%lld)", (long long)a);
    return -a;
}
/* Euclidean division and remainder: the remainder is never negative. */
static inline i64 fc_idiv(i64 a, i64 b, const char *f, int l) {
    if (b == 0) fc_panic(f, l, "integer division by zero");
    if (a == INT64_MIN && b == -1) fc_panic(f, l, "integer overflow: %lld // -1", (long long)a);
    i64 q = a / b, r = a % b;
    if (r < 0) q = b > 0 ? q - 1 : q + 1;
    return q;
}
static inline i64 fc_mod(i64 a, i64 b, const char *f, int l) {
    if (b == 0) fc_panic(f, l, "integer remainder by zero");
    if (b == -1) return 0;
    i64 r = a % b;
    if (r < 0) r += b > 0 ? b : -b;
    return r;
}
static inline i64 fc_iabs(i64 a, const char *f, int l) {
    if (a == INT64_MIN) fc_panic(f, l, "integer overflow: abs(%lld)", (long long)a);
    return a < 0 ? -a : a;
}

/* Float ordering panics on NaN: it is the one place a NaN silently
 * becomes a wrong answer. == stays IEEE. */
static inline void fc_nan_check(f64 a, f64 b, const char *f, int l) {
    if (isnan(a) || isnan(b)) fc_panic(f, l, "ordering comparison with NaN");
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
i64    fc_str_count(const FcStr *s); /* characters (UTF-8 code points) */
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
    if (s->h.rc > 0) s->h.rc++;
    return s;
}
static inline void fc_str_release(FcStr *s) {
    if (s && s->h.rc > 0 && --s->h.rc == 0) fc_str_free(s);
}

/* ---------------------------------------------------------------- arrays */

FcArr *fc_arr_new(const FcType *et, usize cap);
void   fc_arr_free(FcArr *a);
void   fc_arr_unique_slow(FcArr **slot);
static inline void fc_arr_unique(FcArr **slot) {       /* copy-on-write */
    if ((*slot)->h.rc != 1) fc_arr_unique_slow(slot);
}
__attribute__((noreturn, cold)) void fc_bounds_panic(const FcArr *a, i64 index, const char *f, int l);
/* Resolves a (possibly from-end) index to a checked position. */
static inline usize fc_idx(const FcArr *a, i64 index, bool from_end, const char *f, int l) {
    i64 i = from_end ? (i64)a->len + index : index;
    if (__builtin_expect(i < 0 || (u64)i >= a->len, 0)) fc_bounds_panic(a, index, f, l);
    return (usize)i;
}
void   fc_arr_push(FcArr **slot, const void *owned_elem);
/* Push with an inline fast path when the array is unshared and has room. */
#define FC_ARR_PUSH(slot, T, v) do { \
    FcArr *fc_a_ = *(slot); \
    if (fc_a_->h.rc == 1 && fc_a_->len < fc_a_->cap) ((T *)fc_a_->data)[fc_a_->len++] = (v); \
    else { T fc_t_ = (v); fc_arr_push((slot), &fc_t_); } \
} while (0)
void   fc_arr_pop(FcArr **slot, void *out, const char *f, int l);
bool   fc_arr_eq(const FcArr *a, const FcArr *b);
i64    fc_arr_sum_int(const FcArr *a, const char *f, int l);
f64    fc_arr_sum_float(const FcArr *a);

static inline FcArr *fc_arr_retain(FcArr *a) {
    a->h.rc++;
    return a;
}
static inline void fc_arr_release(FcArr *a) {
    if (a && --a->h.rc == 0) fc_arr_free(a);
}

/* Generic operations on a value stored at `slot`. */
void  fc_val_retain(const FcType *t, const void *slot);
void  fc_val_release(const FcType *t, const void *slot);
bool  fc_val_eq(const FcType *t, const void *a, const void *b);
bool  fc_type_drops(const FcType *t);
usize fc_type_size(const FcType *t);
/* The fields a record or sum value holds: a record's own, or those of the
 * sum's current variant (named in *name). */
const FcField *fc_fields_of(const FcType *t, const void *slot, usize *n, const char **name);

/* ---------------------------------------------------------------- formatting */

typedef struct {
    char align;   /* 0, '<', '>', '^' */
    int width;    /* -1 = none */
    int prec;     /* -1 = none */
} FcSpec;

/* A growable byte buffer for building strings: `FcBuf b = {0};`. */
typedef struct {
    char *ptr;
    usize len, cap;
} FcBuf;

void   fc_buf_add(FcBuf *b, const char *s, usize n);
/* Appends val (of type t), laid out by spec (NULL for none). */
void   fc_fmt(FcBuf *b, const FcType *t, const void *val, const FcSpec *spec);
FcStr *fc_buf_finish(FcBuf *b);  /* consumes b */
void   fc_buf_print(FcBuf *b);   /* writes b + newline to stdout, consumes b */
void   fc_buf_drop(FcBuf *b);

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

#endif
