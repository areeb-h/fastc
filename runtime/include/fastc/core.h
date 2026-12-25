/*
 * fastc/core.h — base types and the single panic path.
 *
 * Every failure in a fastc program, in generated code or inside the runtime,
 * goes through fc_panic: "panic at FILE:LINE: message" on stderr, exit 101.
 */
#ifndef FASTC_CORE_H
#define FASTC_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef int64_t  i64;
__extension__ typedef __int128 fc_i128;
typedef uint64_t u64;
typedef size_t   usize;
typedef double   f64;

#define FC_LOC __FILE__, __LINE__

_Noreturn void fc_panic(const char *file, int line, const char *fmt, ...)
    __attribute__((format(printf, 3, 4), cold));

/* Writes a panic as std.log's `panic` event while a request runs (ADR
 * 0063 section 9), instead of the plain line; set and cleared by std.log. */
extern void (*fc_panic_hook)(const char *file, int line, const char *message);

/* A point the checker proved unreachable: the default of a switch over an
 * error set's tags, or the end of a function whose every path returns.
 * Debug builds say where; release builds trap rather than leave the C
 * compiler free to assume the point is never reached. */
#define FC_UNREACHABLE(...) FC_UNREACHABLE_(__VA_ARGS__) /* expands FC_LOC */
#ifdef FC_DEBUG
#define FC_UNREACHABLE_(f, l, what) \
    fc_panic(f, l, "reached %s in %s (this is a compiler bug)", what, __func__)
#else
#define FC_UNREACHABLE_(f, l, what) __builtin_trap()
#endif

/* a * b for sizes; panics instead of wrapping. */
static inline usize fc_mul_size(usize a, usize b) {
    usize r;
    if (__builtin_mul_overflow(a, b, &r)) fc_panic(FC_LOC, "size overflow: %zu * %zu", a, b);
    return r;
}

#endif
